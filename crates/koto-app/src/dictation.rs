use std::collections::VecDeque;
use std::time::{Duration, Instant};

use koto_asr::TranscriptSnapshot;
use rune::OverlayHandle;

use crate::theme::ThemeTokens;
use crate::ui::pill::PillOverlayState;
use crate::ui::transcript::{TranscriptOverlayState, placement_for};
use rune::OverlayInput;

const FINALIZE_SLOW_NOTICE_AFTER: Duration = Duration::from_millis(2500);
const MAX_HISTORY_ENTRIES: usize = 30;

/// Parameters passed when revealing the Live Active Transcript overlay.
#[derive(Debug, Clone, Copy)]
pub struct ShowTranscriptArgs {
    pub theme: ThemeTokens,
    pub locked: bool,
    pub pos: Option<[i32; 2]>,
    pub size: [u32; 2],
    pub is_listening: bool,
    pub reset_words: bool,
    pub phase: f32,
}

/// Completed dictation entry stored for History display and quick re-copying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictationEntry {
    pub text: String,
    pub duration_secs: u64,
    pub model_label: String,
}

/// Outcome produced when polling pending dictation sessions for finalization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinalizeReady {
    Wait,
    Delayed,
    Empty,
    Ready(DictationEntry),
}

#[derive(Debug, Clone)]
struct ActiveDictation {
    session_id: u64,
    requires_worker_ack: bool,
    started_at: Instant,
    chunks: Vec<String>,
    model_label: String,
}

#[derive(Debug, Clone)]
struct PendingDictation {
    session_id: u64,
    requires_worker_ack: bool,
    started_at: Instant,
    stop_requested_at: Instant,
    chunks: Vec<String>,
    model_label: String,
    slow_notice_sent: bool,
}

/// Tracks active dictation timing, incremental ASR collection, pill overlay sync, and history.
#[derive(Default)]
pub struct DictationSession {
    active: Option<ActiveDictation>,
    pending: VecDeque<PendingDictation>,
    last_collected_id: u64,
    pub copy_in_flight: bool,
    pub recent_entries: Vec<DictationEntry>,
    pub last_status_notice: Option<String>,
    pub pill_overlay: Option<OverlayHandle<PillOverlayState>>,
    pub transcript_overlay: Option<OverlayHandle<TranscriptOverlayState>>,
    pub transcript_linger_until: Option<Instant>,
    pub transcript_visible: bool,
    pub displayed_session_id: Option<u64>,
    pub last_session_chunks: Vec<String>,
}

impl DictationSession {
    pub fn attach_pill(&mut self, handle: OverlayHandle<PillOverlayState>) {
        self.pill_overlay = Some(handle);
    }

    pub fn attach_transcript(&mut self, handle: OverlayHandle<TranscriptOverlayState>) {
        self.transcript_overlay = Some(handle);
    }

    pub fn sync_pill_theme(&self, theme: ThemeTokens) {
        if let Some(pill) = &self.pill_overlay {
            pill.update(move |p, _| p.theme = theme);
        }
        if let Some(tr) = &self.transcript_overlay {
            tr.update(move |s, _| s.theme = theme);
        }
    }

    pub fn sync_transcript_locked(&self, locked: bool) {
        if let Some(tr) = &self.transcript_overlay {
            tr.set_input(if locked {
                OverlayInput::None
            } else {
                OverlayInput::Regions
            });
            tr.update(move |s, _| {
                s.locked = locked;
                if locked {
                    s.hovered = false;
                    s.grip_hovered = false;
                    s.resize_active = false;
                    s.resize_origin = None;
                }
            });
        }
    }

    pub fn sync_transcript_placement(&self, pos: Option<[i32; 2]>, size: [u32; 2]) {
        if let Some(tr) = &self.transcript_overlay {
            tr.set_placement(Some(placement_for(pos, size)));
            tr.resize((size[0] as f32, size[1] as f32));
            tr.update(move |s, _| {
                s.size = size;
                s.last_pos = pos;
            });
        }
    }

    pub fn show_transcript(&mut self, args: ShowTranscriptArgs) {
        self.transcript_linger_until = None;
        self.transcript_visible = true;
        if let Some(tr) = &self.transcript_overlay {
            tr.set_input(if args.locked {
                OverlayInput::None
            } else {
                OverlayInput::Regions
            });
            if args.reset_words {
                tr.set_placement(Some(placement_for(args.pos, args.size)));
                tr.resize((args.size[0] as f32, args.size[1] as f32));
            }
            tr.update(move |s, _| {
                s.theme = args.theme;
                s.locked = args.locked;
                s.size = args.size;
                s.last_pos = args.pos;
                s.is_listening = args.is_listening;
                s.phase = args.phase;
                if args.reset_words {
                    s.reset_words();
                }
            });
            tr.fade_in(Duration::from_millis(140));
        }
    }

    pub fn schedule_transcript_linger(&mut self, linger_secs: u32) {
        if !self.transcript_visible {
            return;
        }
        if let Some(tr) = &self.transcript_overlay {
            tr.update(|s, _| s.is_listening = false);
        }
        if linger_secs == 0 {
            self.hide_transcript();
        } else {
            self.transcript_linger_until =
                Some(Instant::now() + Duration::from_secs(u64::from(linger_secs)));
        }
    }

    pub fn hide_transcript(&mut self) {
        self.transcript_linger_until = None;
        self.transcript_visible = false;
        if let Some(tr) = &self.transcript_overlay {
            tr.update(|s, _| {
                s.is_listening = false;
                s.hovered = false;
                s.grip_hovered = false;
                s.resize_active = false;
                s.resize_origin = None;
            });
            tr.fade_out(Duration::from_millis(220));
        }
    }

    pub fn sync_transcript_live(
        &self,
        committed_text: String,
        interim_text: String,
        is_listening: bool,
        phase: f32,
    ) {
        if !self.transcript_visible {
            return;
        }
        if let Some(tr) = &self.transcript_overlay {
            tr.update_if(move |s, _| {
                s.is_listening = is_listening;
                s.sync_text(&committed_text, &interim_text, phase);
                true
            });
        }
    }

    /// Returns `(committed_text, interim_text)` for the currently displayed session only.
    pub fn current_transcript_parts(
        &self,
        interim: &str,
        interim_session_id: u64,
    ) -> (String, String) {
        let committed_parts: Vec<&str> = if let Some(active) = &self.active {
            active.chunks.iter().map(String::as_str).collect()
        } else if let Some(pending) = self
            .pending
            .iter()
            .find(|p| Some(p.session_id) == self.displayed_session_id)
        {
            pending.chunks.iter().map(String::as_str).collect()
        } else {
            self.last_session_chunks
                .iter()
                .map(String::as_str)
                .collect()
        };
        let committed = committed_parts.join(" ");
        let trimmed = interim.trim();
        let draft = if !trimmed.is_empty()
            && self
                .displayed_session_id
                .is_some_and(|sid| sid == interim_session_id)
        {
            trimmed.to_string()
        } else {
            String::new()
        };
        (committed, draft)
    }

    pub fn show_pill(
        &self,
        theme: ThemeTokens,
        auto_paste: bool,
        wave: (f32, f32, f32, f32),
        peak: f32,
    ) {
        if let Some(pill) = &self.pill_overlay {
            let (energy, aggression, centroid, phase) = wave;
            pill.update(move |p, _| {
                p.theme = theme;
                p.auto_paste = auto_paste;
                p.elapsed_secs = 0;
                p.energy = energy;
                p.aggression = aggression;
                p.centroid = centroid;
                p.phase = phase;
                p.reset_wave(phase);
                p.push_wave_sample(phase, peak);
                p.reset_hover();
            });
            pill.fade_in(Duration::from_millis(110));
        }
    }

    pub fn hide_pill(&self) {
        if let Some(pill) = &self.pill_overlay {
            pill.update(|p, _| p.reset_hover());
            pill.fade_out(Duration::from_millis(110));
        }
    }

    pub fn sync_pill_live(&self, auto_paste: bool, wave: (f32, f32, f32, f32), peak: f32) {
        if let Some(pill) = &self.pill_overlay {
            let elapsed_secs = self.elapsed_secs();
            let (energy, aggression, centroid, phase) = wave;
            pill.update_if(move |p, _| {
                p.auto_paste = auto_paste;
                p.elapsed_secs = elapsed_secs;
                p.energy = energy;
                p.aggression = aggression;
                p.centroid = centroid;
                p.phase = phase;
                p.push_wave_sample(phase, peak);
                true
            });
        }
    }
    /// Collects newly committed utterances incrementally so ring eviction never drops long sessions.
    pub fn observe(&mut self, snap: &TranscriptSnapshot) {
        for rec in &snap.committed {
            if rec.id <= self.last_collected_id {
                continue;
            }
            self.last_collected_id = rec.id;
            let trimmed = rec.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(pending) = self
                .pending
                .iter_mut()
                .find(|p| p.session_id == rec.session_id)
            {
                pending.chunks.push(trimmed.to_string());
                pending.model_label.clone_from(&rec.model_label);
            } else if let Some(active) = self
                .active
                .as_mut()
                .filter(|a| a.session_id == rec.session_id)
            {
                active.chunks.push(trimmed.to_string());
                active.model_label.clone_from(&rec.model_label);
            }
        }
    }

    /// Marks the start of a new dictation session, preserving any earlier pending finalizations.
    pub fn begin(&mut self, session_id: u64, requires_worker_ack: bool, snap: &TranscriptSnapshot) {
        self.observe(snap);
        self.last_status_notice = None;
        self.displayed_session_id = Some(session_id);
        self.last_session_chunks.clear();
        self.active = Some(ActiveDictation {
            session_id,
            requires_worker_ack,
            started_at: Instant::now(),
            chunks: Vec::new(),
            model_label: String::new(),
        });
    }

    /// Cancels the active dictation session without disturbing earlier finalizing sessions.
    pub fn cancel(&mut self) {
        self.active = None;
        self.last_status_notice = None;
    }

    /// Moves the active dictation session onto the finalization queue and returns its ID.
    pub fn request_finalize(&mut self, snap: &TranscriptSnapshot) -> Option<u64> {
        self.observe(snap);
        let active = self.active.take()?;
        let session_id = active.session_id;
        self.pending.push_back(PendingDictation {
            session_id: active.session_id,
            requires_worker_ack: active.requires_worker_ack,
            started_at: active.started_at,
            stop_requested_at: Instant::now(),
            chunks: active.chunks,
            model_label: active.model_label,
            slow_notice_sent: false,
        });
        Some(session_id)
    }

    /// Returns `true` while any stopped session is waiting for worker finalization.
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Elapsed active seconds for the pill timer (`0` when inactive).
    pub fn elapsed_secs(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(0, |active| active.started_at.elapsed().as_secs())
    }

    /// Checks whether the oldest pending dictation finished flushing and collects its text.
    pub fn poll_finalize(&mut self, snap: &TranscriptSnapshot) -> FinalizeReady {
        self.observe(snap);
        while let Some(front) = self.pending.front() {
            let acked = !front.requires_worker_ack || snap.flush_ack_seq >= front.session_id;
            if !acked {
                if !front.slow_notice_sent
                    && front.stop_requested_at.elapsed() >= FINALIZE_SLOW_NOTICE_AFTER
                    && let Some(front_mut) = self.pending.front_mut()
                {
                    front_mut.slow_notice_sent = true;
                    return FinalizeReady::Delayed;
                }
                return FinalizeReady::Wait;
            }

            let Some(done) = self.pending.pop_front() else {
                break;
            };
            let duration_secs = done
                .stop_requested_at
                .saturating_duration_since(done.started_at)
                .as_secs();
            let text = done.chunks.join(" ");
            if text.is_empty() {
                if self.displayed_session_id == Some(done.session_id) {
                    self.last_session_chunks.clear();
                }
                if self.pending.is_empty()
                    && self.last_status_notice.as_deref() == Some("Still transcribing speech…")
                {
                    self.last_status_notice = None;
                }
                continue;
            }

            let entry = DictationEntry {
                text,
                duration_secs,
                model_label: done.model_label,
            };
            self.recent_entries.insert(0, entry.clone());
            if self.recent_entries.len() > MAX_HISTORY_ENTRIES {
                self.recent_entries.truncate(MAX_HISTORY_ENTRIES);
            }
            if self.displayed_session_id == Some(done.session_id) {
                self.last_session_chunks = vec![entry.text.clone()];
            }
            return FinalizeReady::Ready(entry);
        }
        FinalizeReady::Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koto_asr::UtteranceRecord;

    fn make_rec(id: u64, session_id: u64, text: &str) -> UtteranceRecord {
        UtteranceRecord {
            id,
            session_id,
            text: text.into(),
            model_label: "ultra".into(),
            duration_ms: 800,
            created_epoch_ms: id,
        }
    }

    #[test]
    fn finalize_waits_for_worker_ack_seq_and_collects_matching_session() {
        let mut session = DictationSession::default();
        let initial = TranscriptSnapshot {
            committed: vec![make_rec(1, 0, "old")],
            ..TranscriptSnapshot::default()
        };

        session.begin(1, true, &initial);

        let mut after_stop = initial.clone();
        after_stop.is_speaking = false;
        assert_eq!(session.request_finalize(&after_stop), Some(1));
        assert_eq!(session.poll_finalize(&after_stop), FinalizeReady::Wait);

        after_stop.committed.push(make_rec(2, 1, "Hello world."));
        after_stop.committed.push(make_rec(3, 1, "Testing paste."));
        after_stop.flush_ack_seq = 1;

        match session.poll_finalize(&after_stop) {
            FinalizeReady::Ready(entry) => {
                assert_eq!(entry.text, "Hello world. Testing paste.");
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        assert_eq!(session.recent_entries.len(), 1);
    }

    #[test]
    fn overlapping_sessions_preserve_both_and_long_sessions_survive_eviction() {
        let mut session = DictationSession::default();
        let mut snap = TranscriptSnapshot::default();

        session.begin(1, true, &snap);
        for id in 1..=70u64 {
            snap.committed.push(make_rec(id, 1, &format!("u{id}")));
            if snap.committed.len() > 64 {
                snap.committed.remove(0);
            }
            session.observe(&snap);
        }

        assert_eq!(session.request_finalize(&snap), Some(1));
        session.begin(2, true, &snap);
        snap.committed.push(make_rec(71, 2, "Second session."));
        assert_eq!(session.request_finalize(&snap), Some(2));

        // Still waiting for session 1's worker ack.
        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Wait);

        // Acknowledge session 1; its 70 incrementally collected utterances stay intact.
        snap.flush_ack_seq = 1;
        match session.poll_finalize(&snap) {
            FinalizeReady::Ready(entry) => {
                assert!(entry.text.starts_with("u1 u2 "));
                assert!(entry.text.ends_with(" u69 u70"));
            }
            other => panic!("expected Ready for session 1, got {other:?}"),
        }

        // Session 2 waits cleanly until ack seq reaches 2.
        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Wait);
        snap.flush_ack_seq = 2;
        match session.poll_finalize(&snap) {
            FinalizeReady::Ready(entry) => assert_eq!(entry.text, "Second session."),
            other => panic!("expected Ready for session 2, got {other:?}"),
        }
    }

    #[test]
    fn slow_finalize_emits_delayed_once_without_discarding_pending_session() {
        let mut session = DictationSession::default();
        let mut snap = TranscriptSnapshot::default();
        session.begin(1, true, &snap);
        assert_eq!(session.request_finalize(&snap), Some(1));
        if let Some(front) = session.pending.front_mut() {
            front.stop_requested_at =
                Instant::now() - FINALIZE_SLOW_NOTICE_AFTER - Duration::from_millis(50);
        }

        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Delayed);
        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Wait);
        assert!(session.has_pending());

        snap.committed.push(make_rec(1, 1, "Slow final text."));
        snap.flush_ack_seq = 1;
        match session.poll_finalize(&snap) {
            FinalizeReady::Ready(entry) => assert_eq!(entry.text, "Slow final text."),
            other => panic!("expected recoverable Ready after Delayed, got {other:?}"),
        }
    }

    #[test]
    fn cancel_suppresses_finalization_and_history() {
        let mut session = DictationSession::default();
        let mut snap = TranscriptSnapshot::default();
        session.begin(1, true, &snap);
        session.cancel();
        assert_eq!(session.request_finalize(&snap), None);
        snap.committed.push(make_rec(1, 1, "should discard"));
        snap.flush_ack_seq = 1;
        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Empty);
        assert!(session.recent_entries.is_empty());
    }

    #[test]
    fn overlapping_sessions_do_not_bleed_interim_or_retained_text() {
        let mut session = DictationSession::default();
        let mut snap = TranscriptSnapshot::default();

        // Session 1 has committed + interim speech and stops before worker flushes.
        session.begin(1, true, &snap);
        snap.committed.push(make_rec(1, 1, "older speech"));
        snap.interim_text = "stale draft".into();
        snap.interim_session_id = 1;
        assert_eq!(session.request_finalize(&snap), Some(1));

        // Session 2 starts immediately: session 1's draft must not appear in session 2.
        session.begin(2, true, &snap);
        assert_eq!(
            session.current_transcript_parts(&snap.interim_text, snap.interim_session_id),
            (String::new(), String::new())
        );

        // Session 1 finalizes while session 2 is active; session 2's cache must stay clean.
        snap.flush_ack_seq = 1;
        assert!(matches!(
            session.poll_finalize(&snap),
            FinalizeReady::Ready(_)
        ));
        assert!(session.last_session_chunks.is_empty());

        // Session 2 finishes silently; linger must remain empty rather than showing session 1.
        assert_eq!(session.request_finalize(&snap), Some(2));
        snap.flush_ack_seq = 2;
        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Empty);
        assert_eq!(
            session.current_transcript_parts("", 0),
            (String::new(), String::new())
        );
    }
}

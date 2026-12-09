use std::time::{Duration, Instant};

use koto_asr::TranscriptSnapshot;
use rune::OverlayHandle;

use crate::theme::ThemeTokens;
use crate::ui::pill::PillOverlayState;

const FINALIZE_TIMEOUT: Duration = Duration::from_millis(2500);
const MAX_HISTORY_ENTRIES: usize = 30;

/// Completed dictation entry stored for History display and quick re-copying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictationEntry {
    pub text: String,
    pub duration_secs: u64,
    pub model_label: String,
}

/// Outcome produced when an active dictation session finishes flushing ASR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinalizeReady {
    Wait,
    Empty,
    Ready(DictationEntry),
}

/// Tracks active dictation timing, ASR utterance anchors, pill overlay sync, and history.
#[derive(Default)]
pub struct DictationSession {
    pub started_at: Option<Instant>,
    pub anchor_utterance_id: u64,
    pub cancelled: bool,
    pub pending_finalize: bool,
    pub finalize_deadline: Option<Instant>,
    pub recent_entries: Vec<DictationEntry>,
    pub last_status_notice: Option<String>,
    pub pill_overlay: Option<OverlayHandle<PillOverlayState>>,
}

impl DictationSession {
    pub fn attach_pill(&mut self, handle: OverlayHandle<PillOverlayState>) {
        self.pill_overlay = Some(handle);
    }

    pub fn sync_pill_theme(&self, theme: ThemeTokens) {
        if let Some(pill) = &self.pill_overlay {
            pill.update(move |p, _| p.theme = theme);
        }
    }

    pub fn show_pill(&self, theme: ThemeTokens, wave: (f32, f32, f32, f32), bands: [f32; 4]) {
        if let Some(pill) = &self.pill_overlay {
            let (energy, aggression, centroid, phase) = wave;
            pill.update(move |p, _| {
                p.theme = theme;
                p.elapsed_secs = 0;
                p.energy = energy;
                p.aggression = aggression;
                p.centroid = centroid;
                p.phase = phase;
                p.bands = bands;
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

    pub fn sync_pill_live(&self, wave: (f32, f32, f32, f32), bands: [f32; 4]) {
        if let Some(pill) = &self.pill_overlay {
            let elapsed_secs = self.elapsed_secs();
            let (energy, aggression, centroid, phase) = wave;
            pill.update_if(move |p, _| {
                p.elapsed_secs = elapsed_secs;
                p.energy = energy;
                p.aggression = aggression;
                p.centroid = centroid;
                p.phase = phase;
                p.bands = bands;
                true
            });
        }
    }
    /// Marks the start of a new dictation session, anchoring to future committed utterances.
    pub fn begin(&mut self, snap: &TranscriptSnapshot) {
        let next_id = snap
            .committed
            .last()
            .map_or(1, |rec| rec.id.saturating_add(1));
        self.started_at = Some(Instant::now());
        self.anchor_utterance_id = next_id;
        self.cancelled = false;
        self.pending_finalize = false;
        self.finalize_deadline = None;
    }

    /// Cancels an active dictation session so nothing will be pasted when audio stops.
    pub fn cancel(&mut self) {
        self.started_at = None;
        self.cancelled = true;
        self.pending_finalize = false;
        self.finalize_deadline = None;
    }

    /// Requests finalization once the worker flushes any remaining open speech segment.
    pub fn request_finalize(&mut self) {
        if self.cancelled || self.started_at.is_none() {
            self.started_at = None;
            self.pending_finalize = false;
            self.finalize_deadline = None;
            return;
        }
        self.pending_finalize = true;
        self.finalize_deadline = Some(Instant::now() + FINALIZE_TIMEOUT);
    }

    /// Elapsed active seconds for the pill timer (`0` when inactive).
    pub fn elapsed_secs(&self) -> u64 {
        self.started_at
            .map_or(0, |started| started.elapsed().as_secs())
    }

    /// Checks whether the worker finished flushing the ended session and collects its text.
    pub fn poll_finalize(&mut self, snap: &TranscriptSnapshot) -> FinalizeReady {
        if !self.pending_finalize {
            return FinalizeReady::Empty;
        }
        let timed_out = self
            .finalize_deadline
            .is_some_and(|deadline| Instant::now() >= deadline);
        if snap.is_speaking && !timed_out {
            return FinalizeReady::Wait;
        }

        let duration_secs = self.elapsed_secs();
        self.pending_finalize = false;
        self.finalize_deadline = None;
        self.started_at = None;

        if self.cancelled {
            self.cancelled = false;
            return FinalizeReady::Empty;
        }

        let mut parts = Vec::new();
        let mut model_label = String::new();
        for rec in &snap.committed {
            if rec.id >= self.anchor_utterance_id {
                let trimmed = rec.text.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed);
                    model_label.clone_from(&rec.model_label);
                }
            }
        }

        let text = parts.join(" ");
        if text.is_empty() {
            return FinalizeReady::Empty;
        }

        let entry = DictationEntry {
            text,
            duration_secs,
            model_label,
        };
        self.recent_entries.insert(0, entry.clone());
        if self.recent_entries.len() > MAX_HISTORY_ENTRIES {
            self.recent_entries.truncate(MAX_HISTORY_ENTRIES);
        }
        FinalizeReady::Ready(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koto_asr::UtteranceRecord;

    #[test]
    fn finalize_collects_only_utterances_from_current_session() {
        let mut session = DictationSession::default();
        let initial = TranscriptSnapshot {
            committed: vec![UtteranceRecord {
                id: 1,
                text: "old".into(),
                model_label: "ultra".into(),
                duration_ms: 500,
                created_epoch_ms: 0,
            }],
            ..TranscriptSnapshot::default()
        };

        session.begin(&initial);
        assert_eq!(session.anchor_utterance_id, 2);

        let mut after_stop = initial.clone();
        after_stop.is_speaking = true;
        session.request_finalize();
        assert_eq!(session.poll_finalize(&after_stop), FinalizeReady::Wait);

        after_stop.is_speaking = false;
        after_stop.committed.push(UtteranceRecord {
            id: 2,
            text: "Hello world.".into(),
            model_label: "ultra".into(),
            duration_ms: 1200,
            created_epoch_ms: 1,
        });
        after_stop.committed.push(UtteranceRecord {
            id: 3,
            text: "Testing paste.".into(),
            model_label: "ultra".into(),
            duration_ms: 900,
            created_epoch_ms: 2,
        });

        let res = session.poll_finalize(&after_stop);
        match res {
            FinalizeReady::Ready(entry) => {
                assert_eq!(entry.text, "Hello world. Testing paste.");
            }
            other => panic!("expected Ready, got {other:?}"),
        }
        assert_eq!(session.recent_entries.len(), 1);
    }

    #[test]
    fn cancel_suppresses_finalization_and_history() {
        let mut session = DictationSession::default();
        let mut snap = TranscriptSnapshot::default();
        session.begin(&snap);
        session.cancel();
        session.request_finalize();
        snap.committed.push(UtteranceRecord {
            id: 1,
            text: "should discard".into(),
            model_label: "ultra".into(),
            duration_ms: 700,
            created_epoch_ms: 1,
        });
        assert_eq!(session.poll_finalize(&snap), FinalizeReady::Empty);
        assert!(session.recent_entries.is_empty());
    }
}

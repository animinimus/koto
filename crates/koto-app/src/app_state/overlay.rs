use std::time::Instant;

use rune::OverlayHandle;

use crate::app_state::KotoState;
use crate::dictation::ShowTranscriptArgs;
use crate::settings_store::{
    DEFAULT_TRANSCRIPT_SIZE, MAX_TRANSCRIPT_LINGER_SECS, clamp_transcript_size,
};
use crate::ui::transcript::TranscriptOverlayState;

impl KotoState {
    pub fn attach_transcript_overlay(&mut self, handle: OverlayHandle<TranscriptOverlayState>) {
        self.dictation.attach_transcript(handle);
    }

    pub(super) fn sync_transcript_preferences(&self) {
        self.dictation
            .sync_transcript_locked(self.app_settings.transcript_locked);
        self.dictation.sync_transcript_placement(
            self.app_settings.transcript_pos,
            self.app_settings.transcript_size,
        );
    }

    pub(super) fn on_listening_changed_transcript(&mut self, listening: bool) {
        if listening {
            if self.app_settings.show_transcript {
                let phase = self.field.mini_wave_params().3;
                self.dictation.show_transcript(ShowTranscriptArgs {
                    theme: self.theme,
                    locked: self.app_settings.transcript_locked,
                    pos: self.app_settings.transcript_pos,
                    size: self.app_settings.transcript_size,
                    is_listening: true,
                    reset_words: true,
                    phase,
                });
            }
        } else if self.dictation.transcript_visible {
            self.dictation
                .schedule_transcript_linger(self.app_settings.transcript_linger_secs);
        }
    }

    pub(super) fn step_transcript_overlay(&mut self) {
        self.poll_transcript_linger();
        if self.dictation.transcript_visible {
            let (committed, interim) = self.dictation.current_transcript_parts(
                &self.asr_snap.interim_text,
                self.asr_snap.interim_session_id,
            );
            let phase = self.field.mini_wave_params().3;
            self.dictation.sync_transcript_live(
                committed,
                interim,
                self.shared.is_listening,
                phase,
            );
        }
    }

    /// Enables or disables the floating dictation pill overlay and updates visibility immediately.
    pub fn set_show_pill(&mut self, show: bool) {
        if self.app_settings.show_pill == show {
            return;
        }
        self.app_settings.show_pill = show;
        if self.shared.is_listening {
            if show {
                self.dictation.show_pill(
                    self.theme,
                    self.effective_auto_paste(),
                    self.field.mini_wave_params(),
                    self.scaled_wave_peak(),
                );
            } else {
                self.dictation.hide_pill();
            }
        }
        self.save_app_settings();
    }

    /// Enables or disables the tall frosted Live Active Transcript overlay.
    pub fn set_show_transcript(&mut self, show: bool) {
        if self.app_settings.show_transcript == show {
            return;
        }
        self.app_settings.show_transcript = show;
        if show {
            if self.shared.is_listening {
                let phase = self.field.mini_wave_params().3;
                self.dictation.show_transcript(ShowTranscriptArgs {
                    theme: self.theme,
                    locked: self.app_settings.transcript_locked,
                    pos: self.app_settings.transcript_pos,
                    size: self.app_settings.transcript_size,
                    is_listening: true,
                    reset_words: false,
                    phase,
                });
            }
        } else {
            self.dictation.hide_transcript();
        }
        self.save_app_settings();
    }

    /// Toggles click-through lock vs interactive drag/resize/scroll on the transcript overlay.
    /// Does not show or hide the overlay on its own — it only controls interactivity when visible.
    pub fn set_transcript_locked(&mut self, locked: bool) {
        if self.app_settings.transcript_locked == locked {
            return;
        }
        self.app_settings.transcript_locked = locked;
        self.dictation.sync_transcript_locked(locked);
        self.save_app_settings();
    }

    /// Adjusts how long the transcript stays visible after dictation stops (`0s..=15s`).
    pub fn adjust_transcript_linger(&mut self, delta: i32) {
        let next = (self.app_settings.transcript_linger_secs as i32 + delta)
            .clamp(0, MAX_TRANSCRIPT_LINGER_SECS as i32) as u32;
        if self.app_settings.transcript_linger_secs == next {
            return;
        }
        self.app_settings.transcript_linger_secs = next;
        self.save_app_settings();
    }

    /// Resets the Live Active Transcript window back to its default right-edge position and size.
    pub fn reset_transcript_position(&mut self) {
        self.app_settings.transcript_pos = None;
        self.app_settings.transcript_size = DEFAULT_TRANSCRIPT_SIZE;
        self.dictation
            .sync_transcript_placement(None, DEFAULT_TRANSCRIPT_SIZE);
        self.save_app_settings();
    }

    /// Persists a user-dragged overlay origin reported by Rune's `on_screen_layout`.
    pub fn on_transcript_moved(&mut self, pos: [i32; 2]) {
        if self.app_settings.transcript_locked {
            return;
        }
        if self.app_settings.transcript_pos == Some(pos) {
            return;
        }
        self.app_settings.transcript_pos = Some(pos);
        self.save_app_settings();
    }

    /// Applies live resize updates anchored to the live top-left corner and persists on commit.
    pub fn on_transcript_resized(&mut self, pos: Option<[i32; 2]>, size: [u32; 2], commit: bool) {
        let clamped = clamp_transcript_size(size);
        self.app_settings.transcript_size = clamped;
        if let Some(p) = pos {
            self.app_settings.transcript_pos = Some(p);
        }
        if let Some(tr) = &self.dictation.transcript_overlay {
            // Update both placement and size together so Rune's `OverlayPlacement::Rect` never
            // snaps back to stale bounds or waits for the next dictation to apply the new size.
            tr.set_placement(Some(crate::ui::transcript::placement_for(
                self.app_settings.transcript_pos,
                clamped,
            )));
            tr.resize((clamped[0] as f32, clamped[1] as f32));
        }
        if commit {
            self.save_app_settings();
        }
    }

    /// Checks whether the post-dictation linger timer elapsed and hides the overlay smoothly.
    pub(super) fn poll_transcript_linger(&mut self) {
        if let Some(deadline) = self.dictation.transcript_linger_until
            && Instant::now() >= deadline
            && !self.shared.is_listening
        {
            self.dictation.hide_transcript();
        }
    }
}

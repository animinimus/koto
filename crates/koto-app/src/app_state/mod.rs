mod asr;
mod overlay;
mod safety;
mod tray;

use std::sync::Arc;

use koto_asr::{AsrController, AsrSettings, DownloadStatus, ModelId, TranscriptSnapshot};
use koto_audio::{AudioEngine, AudioSnapshot, InputDeviceInfo, MicStatus};
use rune::{OverlayHandle, TextEdit, Tx};

use crate::chimes::ChimeBank;
use crate::dictation::{DictationSession, FinalizeReady};
use crate::dither::shader::FieldShaderUniforms;
use crate::dither::{AcousticFieldState, AudioTelemetry, DitherConfig, SharedVisualState};
use crate::settings_store::{AppSettings, DictationMode};
use crate::theme::ThemeTokens;
use crate::tray::TrayController;
use crate::ui::pill::PillOverlayState;

/// Active floating modal panel inside Koto's main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePanel {
    None,
    History,
    Settings,
}

/// Active section in the floating Settings panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Audio,
    Transcription,
    Overlay,
    Safety,
}

/// Root application state for Koto's Rune shell.
pub struct KotoState {
    pub theme: ThemeTokens,
    pub app_settings: AppSettings,
    pub persist_settings: bool,
    pub chimes: Option<ChimeBank>,
    pub audio: Option<AudioEngine>,
    pub audio_snap: AudioSnapshot,
    pub asr: Option<AsrController>,
    pub asr_settings: AsrSettings,
    pub asr_snap: TranscriptSnapshot,
    pub asr_download: DownloadStatus,
    pub asr_delete_error: Option<(ModelId, String)>,
    pub input_devices: Vec<InputDeviceInfo>,
    pub mic_dropdown_open: bool,
    pub active_panel: ActivePanel,
    pub settings_tab: SettingsTab,
    pub shared: SharedVisualState,
    pub field: AcousticFieldState,
    pub uniforms: FieldShaderUniforms,
    pub last_poll_t: Option<f64>,
    pub last_envelope: f32,
    pub dragging_canvas: bool,
    pub window_visible: bool,
    pub space_ptt_held: bool,
    pub window_focused: bool,
    pub dictation: DictationSession,
    pub detected_protected_process: Option<String>,
    pub safe_mode_session_override: bool,
    pub safe_mode_override_confirm_open: bool,
    pub safe_process_input: TextEdit,
    pub safe_process_error: Option<String>,
    pub safe_running_picker_open: bool,
    pub safe_picker_suppressed: bool,
    pub running_processes: Vec<String>,
    pub last_process_scan_t: Option<f64>,
    pub live_process_scan: bool,
    pub tray: Option<Arc<TrayController>>,
}

impl KotoState {
    pub fn new() -> Self {
        let theme = ThemeTokens::dark();
        let shared = SharedVisualState::default();
        let field = AcousticFieldState::new();
        let initial = field.pack_uniforms(&shared.config, theme.dark);
        Self {
            theme,
            app_settings: AppSettings::default(),
            persist_settings: false,
            chimes: None,
            audio: None,
            audio_snap: AudioSnapshot::default(),
            asr: None,
            asr_settings: AsrSettings::default(),
            asr_snap: TranscriptSnapshot::default(),
            asr_download: DownloadStatus::Idle,
            asr_delete_error: None,
            input_devices: Vec::new(),
            mic_dropdown_open: false,
            active_panel: ActivePanel::None,
            settings_tab: SettingsTab::General,
            shared,
            field,
            uniforms: FieldShaderUniforms::new(initial),
            last_poll_t: None,
            last_envelope: 0.0,
            dragging_canvas: false,
            window_visible: false,
            space_ptt_held: false,
            window_focused: false,
            dictation: DictationSession::default(),
            detected_protected_process: None,
            safe_mode_session_override: false,
            safe_mode_override_confirm_open: false,
            safe_process_input: TextEdit::default(),
            safe_process_error: None,
            safe_running_picker_open: false,
            safe_picker_suppressed: false,
            running_processes: Vec::new(),
            last_process_scan_t: None,
            live_process_scan: false,
            tray: None,
        }
    }

    pub fn attach_pill_overlay(&mut self, handle: OverlayHandle<PillOverlayState>) {
        self.dictation.attach_pill(handle);
    }

    /// Loads saved app preferences and initializes chime audio playback (windowed launch).
    pub fn init_preferences(&mut self) {
        self.app_settings = AppSettings::load();
        self.persist_settings = true;
        self.live_process_scan = true;
        self.refresh_detected_protected_process();
        self.theme = if self.app_settings.dark_mode {
            ThemeTokens::dark()
        } else {
            ThemeTokens::light()
        };
        if self.chimes.is_none() {
            self.chimes = Some(ChimeBank::open());
        }
        self.dictation.sync_pill_theme(self.theme);
        self.sync_transcript_preferences();
        self.sync_uniforms();
        self.sync_tray();
    }

    fn save_app_settings(&self) {
        if self.persist_settings {
            self.app_settings.save();
        }
    }

    /// Starts live microphone capture (called on windowed launch, skipped headlessly).
    pub fn start_audio(&mut self, listening: bool) {
        if self.audio.is_none() {
            let engine = AudioEngine::new(listening);
            engine.set_monitoring(self.window_visible);
            self.input_devices = engine.list_input_devices();
            self.audio_snap = engine.snapshot();
            self.audio = Some(engine);
            self.shared.is_listening = listening;
        }
    }

    /// Tracks whether the main window is visible on screen so ambient mic monitoring only runs while open.
    pub fn set_window_visible(&mut self, visible: bool) {
        if self.window_visible == visible {
            return;
        }
        self.window_visible = visible;
        if let Some(audio) = &self.audio {
            audio.set_monitoring(visible);
        }
    }

    pub fn sync_uniforms(&self) {
        let packed = self
            .field
            .pack_uniforms(&self.shared.config, self.theme.dark);
        self.uniforms.push(&packed);
    }

    /// Sets listening state, updating audio capture, visual pulse, pill overlay, and chimes.
    pub fn set_listening(&mut self, listening: bool) {
        if !listening {
            self.space_ptt_held = false;
        }
        if self.shared.is_listening == listening {
            return;
        }
        self.shared.is_listening = listening;
        if let Some(audio) = &self.audio {
            audio.set_listening(listening);
        }
        if listening {
            let sid = self.asr.as_ref().map_or(0, |a| a.begin_session());
            self.dictation
                .begin(sid, self.asr.is_some(), &self.asr_snap);
            if self.app_settings.show_pill {
                self.dictation.show_pill(
                    self.theme,
                    self.effective_auto_paste(),
                    self.field.mini_wave_params(),
                    self.scaled_wave_peak(),
                );
            }
        } else {
            if let Some(sid) = self.dictation.request_finalize(&self.asr_snap)
                && let Some(asr) = &self.asr
            {
                asr.finish_session(sid);
            }
            self.dictation.hide_pill();
        }
        self.on_listening_changed_transcript(listening);
        if let Some(chimes) = &self.chimes {
            if listening && self.app_settings.start_chime {
                chimes.play_start();
            } else if !listening && self.app_settings.stop_chime {
                chimes.play_stop();
            }
        }
        self.field.trigger_pulse(0.70);
        self.sync_uniforms();
        self.sync_tray();
    }

    /// Cancels active dictation without copying or pasting any partial speech.
    pub fn cancel_dictation(&mut self) {
        self.dictation.cancel();
        self.dictation.hide_transcript();
        if let Some(audio) = &self.audio {
            audio.cancel_and_discard();
        }
        if let Some(asr) = &self.asr {
            asr.clear_transcript();
        }
        self.set_listening(false);
    }

    /// Checks whether a stopped dictation finished flushing and copies/pastes its final text.
    pub fn poll_dictation_finalize(&mut self, tx: &mut Tx) {
        if self.dictation.copy_in_flight || crate::paste::is_paste_in_flight() {
            return;
        }
        match self.dictation.poll_finalize(&self.asr_snap) {
            FinalizeReady::Ready(entry) => {
                self.dictation.copy_in_flight = true;
                tx.copy_then(entry.text, |s: &mut KotoState, res, _| {
                    s.dictation.copy_in_flight = false;
                    if s.live_process_scan {
                        s.refresh_detected_protected_process();
                    }
                    let auto_paste = s.effective_auto_paste();
                    let blocked = s.blocked_process_for_paste().map(str::to_string);
                    crate::paste::finish_copied_delivery(
                        res,
                        s.window_focused,
                        auto_paste,
                        blocked.as_deref(),
                        &mut s.dictation.last_status_notice,
                    );
                });
            }
            FinalizeReady::Delayed => {
                self.dictation.last_status_notice = Some("Still transcribing speech…".to_string());
            }
            FinalizeReady::Wait | FinalizeReady::Empty => {}
        }
    }

    pub fn toggle_listening(&mut self) {
        self.set_listening(!self.shared.is_listening);
    }

    /// Handles a Space key press according to the active dictation mode.
    pub fn handle_space_key_down(&mut self) {
        match self.app_settings.dictation_mode {
            DictationMode::Toggle => self.toggle_listening(),
            DictationMode::PushToTalk => {
                self.space_ptt_held = true;
                self.set_listening(true);
            }
        }
    }

    /// Stops Space-triggered push-to-talk if focus leaves the window before key-up arrives.
    pub fn release_space_push_to_talk_on_blur(&mut self) {
        if self.space_ptt_held && self.app_settings.dictation_mode == DictationMode::PushToTalk {
            self.set_listening(false);
        }
    }

    pub fn set_dictation_mode(&mut self, mode: DictationMode) {
        if self.app_settings.dictation_mode == mode {
            return;
        }
        self.app_settings.dictation_mode = mode;
        if mode == DictationMode::PushToTalk {
            self.set_listening(false);
        }
        self.save_app_settings();
    }

    pub fn toggle_start_chime(&mut self) {
        self.app_settings.start_chime = !self.app_settings.start_chime;
        if self.app_settings.start_chime
            && let Some(chimes) = &self.chimes
        {
            chimes.play_start();
        }
        self.save_app_settings();
    }

    pub fn toggle_stop_chime(&mut self) {
        self.app_settings.stop_chime = !self.app_settings.stop_chime;
        if self.app_settings.stop_chime
            && let Some(chimes) = &self.chimes
        {
            chimes.play_stop();
        }
        self.save_app_settings();
    }

    pub fn toggle_history(&mut self) {
        if self.active_panel == ActivePanel::History {
            self.close_panel();
        } else {
            let was_closed = self.active_panel == ActivePanel::None;
            self.active_panel = ActivePanel::History;
            self.mic_dropdown_open = false;
            if was_closed {
                self.field.trigger_emerge_pulse();
                self.sync_uniforms();
            }
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.active_panel == ActivePanel::Settings {
            self.close_panel();
        } else {
            let was_closed = self.active_panel == ActivePanel::None;
            self.active_panel = ActivePanel::Settings;
            self.refresh_input_devices();
            if self.settings_tab == SettingsTab::Safety && self.live_process_scan {
                self.refresh_detected_protected_process();
            }
            if was_closed {
                self.field.trigger_emerge_pulse();
                self.sync_uniforms();
            }
        }
    }

    pub fn select_settings_tab(&mut self, tab: SettingsTab) {
        self.settings_tab = tab;
        self.mic_dropdown_open = false;
        self.safe_mode_override_confirm_open = false;
        self.safe_running_picker_open = false;
        self.safe_process_error = None;
        if tab == SettingsTab::Safety && self.live_process_scan {
            self.refresh_detected_protected_process();
        }
    }

    pub fn close_panel(&mut self) {
        if self.active_panel != ActivePanel::None {
            self.active_panel = ActivePanel::None;
            self.mic_dropdown_open = false;
            self.safe_mode_override_confirm_open = false;
            self.safe_running_picker_open = false;
            self.safe_process_error = None;
            self.field.trigger_reclaim_pulse();
            self.sync_uniforms();
        }
    }

    pub fn refresh_input_devices(&mut self) {
        if let Some(audio) = &self.audio {
            self.input_devices = audio.list_input_devices();
        }
    }

    pub fn toggle_mic_dropdown(&mut self) {
        self.mic_dropdown_open = !self.mic_dropdown_open;
        if self.mic_dropdown_open {
            self.refresh_input_devices();
        }
    }

    pub fn select_input_device(&mut self, device_id: Option<String>) {
        self.mic_dropdown_open = false;
        self.audio_snap.selected_device_id = device_id.clone();
        if let Some(audio) = &self.audio {
            audio.select_input_device(device_id);
            self.input_devices = audio.list_input_devices();
        }
    }

    pub fn update_dither_config(&mut self, f: impl FnOnce(&mut DitherConfig)) {
        f(&mut self.shared.config);
        self.sync_uniforms();
    }

    pub fn set_dark_mode(&mut self, dark: bool) {
        self.app_settings.dark_mode = dark;
        self.theme = if dark {
            ThemeTokens::dark()
        } else {
            ThemeTokens::light()
        };
        self.dictation.sync_pill_theme(self.theme);
        self.sync_transcript_preferences();
        self.sync_uniforms();
        self.save_app_settings();
    }

    pub(super) fn scaled_wave_peak(&self) -> f32 {
        let sens = self.shared.config.sensitivity.clamp(0.5, 2.0);
        let t = &self.audio_snap.telemetry;
        // Keep close-mic speech vivid and responsive while preserving headroom for loud bursts.
        (t.rms.max(t.envelope * 0.45) * sens * 1.15).clamp(0.0, 1.0)
    }

    /// Advances physics using live microphone telemetry and pushes updated shader uniforms.
    pub fn step_frame(&mut self, t: f64) {
        let dt = match self.last_poll_t {
            Some(prev) => (t - prev).clamp(0.001, 0.15) as f32,
            None => 1.0 / 60.0,
        };
        self.last_poll_t = Some(t);

        let (telemetry, mic_unavailable) = if let Some(audio) = &self.audio {
            let snap = audio.snapshot();
            let telemetry = snap.telemetry;
            let unavailable = matches!(snap.status, MicStatus::Unavailable(_));
            self.audio_snap = snap;
            (telemetry, unavailable)
        } else {
            (AudioTelemetry::default(), false)
        };

        if let Some(asr) = &self.asr {
            self.asr_snap = asr.transcript_snapshot();
            self.dictation.observe(&self.asr_snap);
            self.asr_download = asr.download_status();
            self.asr_settings = asr.settings();
        }

        self.shared.mic_unavailable = mic_unavailable;
        self.last_envelope = telemetry.envelope;

        self.field.step(dt, telemetry, &self.shared.config);
        self.maybe_poll_protected_processes(t);
        if self.shared.is_listening && self.app_settings.show_pill {
            self.dictation.sync_pill_live(
                self.effective_auto_paste(),
                self.field.mini_wave_params(),
                self.scaled_wave_peak(),
            );
        }
        self.step_transcript_overlay();
        self.sync_uniforms();
    }

    /// Frame cadence matching `koto-gpui`: ~60 FPS when active/loading/downloading, ~16 FPS calm idle breathing.
    pub fn next_frame_delay_ms(&self) -> u64 {
        if self.shared.is_listening
            || self.dictation.has_pending()
            || self.dictation.transcript_visible
            || crate::paste::is_paste_in_flight()
            || self.last_envelope > 0.015
            || self.dragging_canvas
            || self.field.is_animating()
            || self.is_asr_busy()
        {
            16
        } else if !self.window_visible {
            250
        } else {
            62
        }
    }
}

impl Default for KotoState {
    fn default() -> Self {
        Self::new()
    }
}

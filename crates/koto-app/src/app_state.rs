use koto_asr::{
    AsrController, AsrSettings, DownloadStatus, EngineLoadState, ExecutionMode, ModelId,
    TranscriptSnapshot,
};
use koto_audio::{AudioEngine, AudioSnapshot, InputDeviceInfo, MicStatus};
use rune::{OverlayHandle, Tx, Waker};

use crate::chimes::ChimeBank;
use crate::dictation::{DictationSession, FinalizeReady};
use crate::dither::shader::FieldShaderUniforms;
use crate::dither::{AcousticFieldState, AudioTelemetry, DitherConfig, SharedVisualState};
use crate::settings_store::{AppSettings, DictationMode};
use crate::theme::ThemeTokens;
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
    pub space_ptt_held: bool,
    pub dictation: DictationSession,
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
            space_ptt_held: false,
            dictation: DictationSession::default(),
        }
    }

    pub fn attach_pill_overlay(&mut self, handle: OverlayHandle<PillOverlayState>) {
        self.dictation.attach_pill(handle);
    }

    /// Loads saved app preferences and initializes chime audio playback (windowed launch).
    pub fn init_preferences(&mut self) {
        self.app_settings = AppSettings::load();
        self.persist_settings = true;
        self.theme = if self.app_settings.dark_mode {
            ThemeTokens::dark()
        } else {
            ThemeTokens::light()
        };
        if self.chimes.is_none() {
            self.chimes = Some(ChimeBank::open());
        }
        self.dictation.sync_pill_theme(self.theme);
        self.sync_uniforms();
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
            self.input_devices = engine.list_input_devices();
            self.audio_snap = engine.snapshot();
            self.audio = Some(engine);
            self.shared.is_listening = listening;
        }
    }

    /// Starts the local ONNX speech recognition controller (skipped headlessly).
    pub fn start_asr(&mut self, waker: Waker) {
        if self.asr.is_none()
            && let Some(audio) = &self.audio
        {
            let controller = AsrController::start(audio.clone());
            controller.set_notify_callback(move || waker());
            self.asr_settings = controller.settings();
            self.asr_snap = controller.transcript_snapshot();
            self.asr_download = controller.download_status();
            self.asr = Some(controller);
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
            self.dictation.show_pill(
                self.theme,
                self.field.mini_wave_params(),
                self.scaled_telemetry_bands(),
            );
        } else {
            if let Some(sid) = self.dictation.request_finalize(&self.asr_snap)
                && let Some(asr) = &self.asr
            {
                asr.finish_session(sid);
            }
            self.dictation.hide_pill();
        }
        if let Some(chimes) = &self.chimes {
            if listening && self.app_settings.start_chime {
                chimes.play_start();
            } else if !listening && self.app_settings.stop_chime {
                chimes.play_stop();
            }
        }
        self.field.trigger_pulse(0.70);
        self.sync_uniforms();
    }

    /// Cancels active dictation without copying or pasting any partial speech.
    pub fn cancel_dictation(&mut self) {
        self.dictation.cancel();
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
        match self.dictation.poll_finalize(&self.asr_snap) {
            FinalizeReady::Ready(entry) => {
                tx.copy_then(entry.text, |s: &mut KotoState, res, _| {
                    if res.is_ok() {
                        let protected = crate::paste::has_active_protected_process();
                        if !protected && !crate::paste::is_current_process_foreground() {
                            s.dictation.last_status_notice = None;
                            crate::paste::trigger_paste_shortcut();
                        } else {
                            s.dictation.last_status_notice =
                                Some(crate::paste::clipboard_only_notice(protected).to_string());
                        }
                    }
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
            if was_closed {
                self.field.trigger_emerge_pulse();
                self.sync_uniforms();
            }
        }
    }

    pub fn close_panel(&mut self) {
        if self.active_panel != ActivePanel::None {
            self.active_panel = ActivePanel::None;
            self.mic_dropdown_open = false;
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
        self.sync_uniforms();
        self.save_app_settings();
    }

    pub fn select_asr_model(&mut self, model_id: ModelId) {
        self.asr_delete_error = None;
        self.asr_settings.active_model = model_id;
        if let Some(asr) = &self.asr {
            asr.select_model(model_id);
        }
    }

    pub fn set_asr_execution_mode(&mut self, mode: ExecutionMode) {
        self.asr_settings.execution_mode = mode;
        if let Some(asr) = &self.asr {
            asr.set_execution_mode(mode);
        }
    }

    pub fn set_asr_live_preview(&mut self, enabled: bool) {
        self.asr_settings.live_preview = enabled;
        if let Some(asr) = &self.asr {
            asr.set_live_preview(enabled);
        }
    }

    pub fn set_custom_model_dir(&mut self, dir: Option<String>) {
        let cleaned = dir
            .map(|s| s.trim().trim_matches('"').to_string())
            .filter(|s| !s.is_empty());
        if cleaned.is_some() {
            self.asr_settings.active_model = ModelId::CustomLocal;
        }
        self.asr_settings.custom_model_dir = cleaned.clone();
        if let Some(asr) = &self.asr {
            asr.set_custom_model_dir(cleaned);
        }
    }

    pub fn clear_custom_model_dir(&mut self) {
        let was_custom = self.asr_settings.active_model == ModelId::CustomLocal;
        self.set_custom_model_dir(None);
        if was_custom {
            self.select_asr_model(ModelId::ParakeetRealtime120m);
        }
    }

    pub fn download_asr_model(&mut self, model_id: ModelId) {
        self.asr_delete_error = None;
        if let Some(asr) = &self.asr {
            asr.download_model(model_id);
            self.asr_download = asr.download_status();
        }
    }

    pub fn cancel_asr_download(&mut self) {
        if let Some(asr) = &self.asr {
            asr.cancel_download();
            self.asr_download = asr.download_status();
        }
    }

    pub fn delete_asr_model(&mut self, model_id: ModelId) {
        self.asr_delete_error = None;
        if let Some(asr) = &self.asr
            && let Err(err) = asr.delete_installed_model(model_id)
        {
            self.asr_delete_error = Some((model_id, err));
        }
    }

    pub fn is_asr_busy(&self) -> bool {
        matches!(self.asr_download, DownloadStatus::Running { .. })
            || matches!(self.asr_snap.engine_state, EngineLoadState::Loading(_))
            || self.asr_snap.is_speaking
            || !self.asr_snap.interim_text.is_empty()
    }

    fn scaled_telemetry_bands(&self) -> [f32; 4] {
        let sens = self.shared.config.sensitivity;
        let b = self.audio_snap.telemetry.bands;
        [
            (b[0] * sens).clamp(0.0, 1.0),
            (b[1] * sens).clamp(0.0, 1.0),
            (b[2] * sens).clamp(0.0, 1.0),
            (b[3] * sens).clamp(0.0, 1.0),
        ]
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
        if self.shared.is_listening {
            self.dictation
                .sync_pill_live(self.field.mini_wave_params(), self.scaled_telemetry_bands());
        }
        self.sync_uniforms();
    }

    /// Frame cadence matching `koto-gpui`: ~60 FPS when active/loading/downloading, ~16 FPS calm idle breathing.
    pub fn next_frame_delay_ms(&self) -> u64 {
        if self.shared.is_listening
            || self.dictation.has_pending()
            || self.last_envelope > 0.015
            || self.dragging_canvas
            || self.field.is_animating()
            || self.is_asr_busy()
        {
            16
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

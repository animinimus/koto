use koto_audio::{AudioEngine, AudioSnapshot, InputDeviceInfo, MicStatus};
use rune::{Tx, WindowHandle};

use crate::dither::shader::FieldShaderUniforms;
use crate::dither::{AcousticFieldState, AudioTelemetry, DitherConfig, SharedVisualState};
use crate::theme::ThemeTokens;
use crate::ui::{history, settings};

/// Active section in the Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Audio,
    Models,
    OverlaySafety,
}

/// Optional secondary window requested on startup by a `--scene` preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneWindow {
    Settings,
    History,
}

/// Root application state shared across Koto's main, Settings, and History windows.
pub struct KotoState {
    pub theme: ThemeTokens,
    pub audio: Option<AudioEngine>,
    pub audio_snap: AudioSnapshot,
    pub input_devices: Vec<InputDeviceInfo>,
    pub mic_dropdown_open: bool,
    pub settings_tab: SettingsTab,
    pub settings_window: Option<WindowHandle>,
    pub history_window: Option<WindowHandle>,
    pub settings_focused: bool,
    pub history_focused: bool,
    pub pending_scene_window: Option<SceneWindow>,
    pub shared: SharedVisualState,
    pub field: AcousticFieldState,
    pub uniforms: FieldShaderUniforms,
    pub last_poll_t: Option<f64>,
    pub last_envelope: f32,
    pub dragging_canvas: bool,
}

impl KotoState {
    pub fn new() -> Self {
        let theme = ThemeTokens::dark();
        let shared = SharedVisualState::default();
        let field = AcousticFieldState::new();
        let initial = field.pack_uniforms(&shared.config, theme.dark);
        Self {
            theme,
            audio: None,
            audio_snap: AudioSnapshot::default(),
            input_devices: Vec::new(),
            mic_dropdown_open: false,
            settings_tab: SettingsTab::Audio,
            settings_window: None,
            history_window: None,
            settings_focused: false,
            history_focused: false,
            pending_scene_window: None,
            shared,
            field,
            uniforms: FieldShaderUniforms::new(initial),
            last_poll_t: None,
            last_envelope: 0.0,
            dragging_canvas: false,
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

    pub fn sync_uniforms(&self) {
        let packed = self
            .field
            .pack_uniforms(&self.shared.config, self.theme.dark);
        self.uniforms.push(&packed);
    }

    pub fn is_settings_open(&self) -> bool {
        self.settings_window
            .as_ref()
            .is_some_and(|h| !h.is_closed())
    }

    pub fn is_history_open(&self) -> bool {
        self.history_window
            .as_ref()
            .is_some_and(|h| !h.is_closed())
    }

    pub fn toggle_listening(&mut self) {
        self.shared.is_listening = !self.shared.is_listening;
        if let Some(audio) = &self.audio {
            audio.set_listening(self.shared.is_listening);
        }
        self.field.trigger_pulse(0.70);
        self.sync_uniforms();
    }

    pub fn open_history(&mut self, tx: &mut Tx) {
        if let Some(handle) = &self.history_window
            && !handle.is_closed()
        {
            tx.focus_window(history::HISTORY_WINDOW_KEY);
            return;
        }
        let handle = tx.open_shared_window(history::window_spec(self.theme.dark));
        self.history_window = Some(handle);
        self.history_focused = true;
        self.field.trigger_emerge_pulse();
        self.sync_uniforms();
    }

    pub fn toggle_history(&mut self, tx: &mut Tx) {
        if let Some(handle) = self.history_window.take()
            && !handle.is_closed()
        {
            handle.close();
            self.history_focused = false;
            self.field.trigger_reclaim_pulse();
            self.sync_uniforms();
            return;
        }
        self.open_history(tx);
    }

    pub fn on_history_closed(&mut self) {
        let was_open = self.history_window.take().is_some();
        self.history_focused = false;
        if was_open {
            self.field.trigger_reclaim_pulse();
            self.sync_uniforms();
        }
    }

    pub fn open_settings(&mut self, tx: &mut Tx) {
        if let Some(handle) = &self.settings_window
            && !handle.is_closed()
        {
            tx.focus_window(settings::SETTINGS_WINDOW_KEY);
            return;
        }
        self.refresh_input_devices();
        let handle = tx.open_shared_window(settings::window_spec(self.theme.dark));
        self.settings_window = Some(handle);
        self.settings_focused = true;
        self.field.trigger_emerge_pulse();
        self.sync_uniforms();
    }

    pub fn toggle_settings(&mut self, tx: &mut Tx) {
        if let Some(handle) = self.settings_window.take()
            && !handle.is_closed()
        {
            handle.close();
            self.settings_focused = false;
            self.mic_dropdown_open = false;
            self.field.trigger_reclaim_pulse();
            self.sync_uniforms();
            return;
        }
        self.open_settings(tx);
    }

    pub fn on_settings_closed(&mut self) {
        let was_open = self.settings_window.take().is_some();
        self.settings_focused = false;
        self.mic_dropdown_open = false;
        if was_open {
            self.field.trigger_reclaim_pulse();
            self.sync_uniforms();
        }
    }

    pub fn open_pending_scene_window(&mut self, tx: &mut Tx) {
        match self.pending_scene_window.take() {
            Some(SceneWindow::Settings) => self.open_settings(tx),
            Some(SceneWindow::History) => self.open_history(tx),
            None => {}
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

        self.shared.mic_unavailable = mic_unavailable;
        self.last_envelope = telemetry.envelope;

        self.field.step(dt, telemetry, &self.shared.config);
        self.sync_uniforms();
    }

    /// Frame cadence matching `koto-gpui`: ~60 FPS when active, ~16 FPS calm idle breathing.
    pub fn next_frame_delay_ms(&self) -> u64 {
        if self.last_envelope > 0.015 || self.dragging_canvas || self.field.is_animating() {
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

use koto_audio::{AudioEngine, AudioSnapshot, InputDeviceInfo, MicStatus};

use crate::dither::shader::FieldShaderUniforms;
use crate::dither::{AcousticFieldState, AudioTelemetry, DitherConfig, SharedVisualState};
use crate::theme::ThemeTokens;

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
    Audio,
    Models,
    OverlaySafety,
}

/// Root application state for Koto's Rune shell.
pub struct KotoState {
    pub theme: ThemeTokens,
    pub audio: Option<AudioEngine>,
    pub audio_snap: AudioSnapshot,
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
            active_panel: ActivePanel::None,
            settings_tab: SettingsTab::Audio,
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

    pub fn toggle_listening(&mut self) {
        self.shared.is_listening = !self.shared.is_listening;
        if let Some(audio) = &self.audio {
            audio.set_listening(self.shared.is_listening);
        }
        self.field.trigger_pulse(0.70);
        self.sync_uniforms();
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

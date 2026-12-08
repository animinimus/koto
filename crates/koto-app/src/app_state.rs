use crate::dither::shader::FieldShaderUniforms;
use crate::dither::{AcousticFieldState, AudioTelemetry, SharedVisualState};
use crate::theme::ThemeTokens;

/// Active modal/panel overlay on the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePanel {
    None,
    History,
    Settings,
}

/// Root application state for Koto's Rune shell.
pub struct KotoState {
    pub theme: ThemeTokens,
    pub shared: SharedVisualState,
    pub field: AcousticFieldState,
    pub uniforms: FieldShaderUniforms,
    pub active_panel: ActivePanel,
    pub last_poll_t: Option<f64>,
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
            shared,
            field,
            uniforms: FieldShaderUniforms::new(initial),
            active_panel: ActivePanel::None,
            last_poll_t: None,
            dragging_canvas: false,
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
        self.field.trigger_pulse(0.70);
        self.sync_uniforms();
    }

    pub fn toggle_history(&mut self) {
        if self.active_panel == ActivePanel::History {
            self.close_panel();
        } else {
            let was_closed = self.active_panel == ActivePanel::None;
            self.active_panel = ActivePanel::History;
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
            if was_closed {
                self.field.trigger_emerge_pulse();
                self.sync_uniforms();
            }
        }
    }

    pub fn close_panel(&mut self) {
        if self.active_panel != ActivePanel::None {
            self.active_panel = ActivePanel::None;
            self.field.trigger_reclaim_pulse();
            self.sync_uniforms();
        }
    }

    pub fn step_frame(&mut self, t: f64) {
        let dt = match self.last_poll_t {
            Some(prev) => (t - prev).clamp(0.001, 0.15) as f32,
            None => 1.0 / 60.0,
        };
        self.last_poll_t = Some(t);
        self.field
            .step(dt, AudioTelemetry::default(), &self.shared.config);
        self.sync_uniforms();
    }

    /// Frame cadence matching `koto-gpui`: ~60 FPS when active, ~16 FPS calm idle breathing.
    pub fn next_frame_delay_ms(&self) -> u64 {
        if self.dragging_canvas || self.field.is_animating() {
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

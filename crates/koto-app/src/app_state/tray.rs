use std::sync::Arc;

use crate::app_state::KotoState;
use crate::tray::TrayController;

impl KotoState {
    pub fn attach_tray(&mut self, tray: Arc<TrayController>) {
        self.tray = Some(tray);
        self.sync_tray();
    }

    pub fn sync_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.sync(
                self.shared.is_listening,
                &self.app_settings.hotkey_display(),
            );
        }
    }

    pub fn set_close_to_tray(&mut self, enabled: bool) {
        if self.app_settings.close_to_tray == enabled {
            return;
        }
        self.app_settings.close_to_tray = enabled;
        self.save_app_settings();
    }

    pub fn set_start_in_tray(&mut self, enabled: bool) {
        if self.app_settings.start_in_tray == enabled {
            return;
        }
        self.app_settings.start_in_tray = enabled;
        self.save_app_settings();
    }
}

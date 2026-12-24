use crate::app_state::{ActivePanel, KotoState, SettingsTab};
use crate::paste::{find_active_protected_process, list_running_processes};
use crate::settings_store::{
    default_protected_processes, normalize_process_name, process_names_match,
};

const PROCESS_SCAN_INTERVAL_SECS: f64 = 2.0;

impl KotoState {
    /// Scans running OS processes against the user's Safe Mode process list.
    pub fn refresh_detected_protected_process(&mut self) {
        self.detected_protected_process =
            find_active_protected_process(&self.app_settings.protected_processes);
    }

    /// Refreshes the full list of currently running process executables for the picker dropdown.
    pub fn refresh_running_processes(&mut self) {
        self.running_processes = list_running_processes();
    }

    /// Opens the inline running-processes picker on input focus and refreshes live process names.
    pub fn open_running_process_picker(&mut self) {
        if !self.safe_running_picker_open {
            self.safe_running_picker_open = true;
            if self.live_process_scan {
                self.refresh_running_processes();
            }
        }
    }

    /// Periodically refreshes running process detection while the Safety tab is visible.
    pub fn maybe_poll_protected_processes(&mut self, t: f64) {
        if !self.live_process_scan {
            return;
        }
        let viewing_safety = self.active_panel == ActivePanel::Settings
            && (self.settings_tab == SettingsTab::Safety || self.safe_mode_override_confirm_open);
        if !viewing_safety {
            return;
        }
        let due = match self.last_process_scan_t {
            Some(prev) => (t - prev) >= PROCESS_SCAN_INTERVAL_SECS,
            None => true,
        };
        if due {
            self.last_process_scan_t = Some(t);
            self.refresh_detected_protected_process();
            if self.safe_running_picker_open {
                self.refresh_running_processes();
            }
        }
    }

    /// Returns `true` when a listed process is currently blocking auto-paste.
    pub fn is_auto_paste_blocked_by_process(&self) -> bool {
        self.detected_protected_process.is_some() && !self.safe_mode_session_override
    }

    /// Returns `true` when dictation output will auto-paste into external apps.
    pub fn effective_auto_paste(&self) -> bool {
        self.safe_mode_session_override
            || (self.app_settings.auto_paste && !self.is_auto_paste_blocked_by_process())
    }

    /// Returns the running process name blocking auto-paste, if auto-paste is otherwise enabled.
    pub fn blocked_process_for_paste(&self) -> Option<&str> {
        if self.app_settings.auto_paste && !self.safe_mode_session_override {
            self.detected_protected_process.as_deref()
        } else {
            None
        }
    }

    /// Turns Auto-Paste on, prompting for confirmation if a protected process is currently active.
    pub fn request_auto_paste_on(&mut self) {
        if self.live_process_scan {
            self.refresh_detected_protected_process();
        }
        if self.detected_protected_process.is_some() && !self.safe_mode_session_override {
            self.safe_running_picker_open = false;
            self.safe_mode_override_confirm_open = true;
            return;
        }
        if self.safe_mode_session_override {
            self.safe_mode_override_confirm_open = false;
            return;
        }
        self.app_settings.auto_paste = true;
        self.safe_mode_override_confirm_open = false;
        self.save_app_settings();
    }

    /// Turns Auto-Paste off and clears any active session override.
    pub fn set_auto_paste_off(&mut self) {
        self.app_settings.auto_paste = false;
        self.safe_mode_session_override = false;
        self.safe_mode_override_confirm_open = false;
        self.save_app_settings();
    }

    /// Confirms enabling Auto-Paste for this session only without altering saved preferences.
    pub fn confirm_safe_mode_override(&mut self) {
        self.safe_mode_session_override = true;
        self.safe_mode_override_confirm_open = false;
    }

    /// Dismisses the session override warning without changing Auto-Paste state.
    pub fn cancel_safe_mode_override_confirm(&mut self) {
        self.safe_mode_override_confirm_open = false;
    }

    /// Adds the normalized process name from `safe_process_input` into `protected_processes`.
    pub fn add_protected_process(&mut self) {
        let raw = self.safe_process_input.text.clone();
        if self.add_protected_process_name(&raw) {
            self.safe_process_input.clear();
        }
    }

    /// Toggles a process picked from the Running Processes dropdown (adds if absent, removes if present).
    pub fn pick_running_process(&mut self, proc_name: String) {
        if let Some(existing_idx) =
            self.app_settings
                .protected_processes
                .iter()
                .position(|existing| {
                    process_names_match(&proc_name, existing)
                        || process_names_match(existing, &proc_name)
                })
        {
            self.remove_protected_process(existing_idx);
        } else {
            self.add_protected_process_name(&proc_name);
        }
    }

    fn add_protected_process_name(&mut self, raw: &str) -> bool {
        let Some(name) = normalize_process_name(raw) else {
            self.safe_process_error =
                Some("Enter a process name like PathOfExileSteam.exe".to_string());
            return false;
        };
        if self
            .app_settings
            .protected_processes
            .iter()
            .any(|existing| {
                process_names_match(&name, existing) || process_names_match(existing, &name)
            })
        {
            self.safe_process_error = Some(format!("{name} is already in the list."));
            return false;
        }
        self.app_settings.protected_processes.push(name);
        self.safe_process_error = None;
        self.save_app_settings();
        if self.live_process_scan {
            self.refresh_detected_protected_process();
        }
        true
    }

    /// Removes the process entry at `index` from the persisted Safe Mode list.
    pub fn remove_protected_process(&mut self, index: usize) {
        if index < self.app_settings.protected_processes.len() {
            self.app_settings.protected_processes.remove(index);
            self.safe_process_error = None;
            self.save_app_settings();
            if self.live_process_scan {
                self.refresh_detected_protected_process();
            }
        }
    }

    /// Restores the default mainstream protected-process list.
    pub fn reset_protected_processes_to_default(&mut self) {
        self.app_settings.protected_processes = default_protected_processes();
        self.safe_process_error = None;
        self.save_app_settings();
        if self.live_process_scan {
            self.refresh_detected_protected_process();
        }
    }

    /// Returns `true` when the active list matches the built-in default process list.
    pub fn has_default_protected_processes(&self) -> bool {
        self.app_settings.protected_processes == default_protected_processes()
    }
}

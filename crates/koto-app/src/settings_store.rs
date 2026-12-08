use std::fs;
use std::path::PathBuf;

use koto_asr::koto_data_dir;
use serde::{Deserialize, Serialize};

/// Dictation trigger behavior for the global shortcut and Space key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DictationMode {
    #[default]
    Toggle,
    PushToTalk,
}

/// Persisted UI, audio-chime, and general preferences for Koto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub dark_mode: bool,
    pub start_chime: bool,
    pub stop_chime: bool,
    pub dictation_mode: DictationMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            start_chime: true,
            stop_chime: true,
            dictation_mode: DictationMode::Toggle,
        }
    }
}

impl AppSettings {
    pub fn file_path() -> PathBuf {
        koto_data_dir().join("app_settings.json")
    }

    pub fn load() -> Self {
        let Ok(raw) = fs::read_to_string(Self::file_path()) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Self::file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(body) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, body);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_settings_roundtrip_json() {
        let cfg = AppSettings {
            dark_mode: false,
            start_chime: false,
            stop_chime: true,
            dictation_mode: DictationMode::PushToTalk,
        };
        let raw = serde_json::to_string(&cfg).unwrap();
        let parsed: AppSettings = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed, cfg);
    }
}

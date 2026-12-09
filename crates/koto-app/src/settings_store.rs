use std::fs;
use std::path::PathBuf;

use koto_asr::koto_data_dir;
use rune::{KeyPlatform, Shortcut};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "ctrl+alt+space";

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
    pub hotkey: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            start_chime: true,
            stop_chime: true,
            dictation_mode: DictationMode::Toggle,
            hotkey: DEFAULT_HOTKEY.to_string(),
        }
    }
}

impl AppSettings {
    /// Returns a validated Rune accelerator string, falling back to [`DEFAULT_HOTKEY`].
    pub fn validated_hotkey(&self) -> String {
        let trimmed = self.hotkey.trim();
        if !trimmed.is_empty()
            && let Ok(shortcut) = trimmed.parse::<Shortcut>()
            && shortcut.require_modifier().is_ok()
        {
            trimmed.to_string()
        } else {
            DEFAULT_HOTKEY.to_string()
        }
    }

    /// Human-readable shortcut label shown in Settings and dock hints.
    pub fn hotkey_display(&self) -> String {
        let valid = self.validated_hotkey();
        format_hotkey_display(&valid)
    }

    /// Concise idle status prompt matching the active shortcut and dictation mode.
    pub fn hotkey_hint(&self) -> String {
        let key = self.hotkey_display();
        match self.dictation_mode {
            DictationMode::Toggle => format!("{key} to listen"),
            DictationMode::PushToTalk => format!("Hold {key} to talk"),
        }
    }
    pub fn file_path() -> PathBuf {
        koto_data_dir().join("app_settings.json")
    }

    pub fn load() -> Self {
        let Ok(raw) = fs::read_to_string(Self::file_path()) else {
            return Self::default();
        };
        let mut loaded: Self = serde_json::from_str(&raw).unwrap_or_default();
        loaded.hotkey = loaded.validated_hotkey();
        loaded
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

fn format_hotkey_display(raw: &str) -> String {
    format_hotkey_display_for(raw, KeyPlatform::current())
}

fn format_hotkey_display_for(raw: &str, platform: KeyPlatform) -> String {
    let canonical = Shortcut::parse_on(raw.trim(), platform)
        .map(|s| s.to_string())
        .unwrap_or_else(|_| raw.trim().to_string());
    let is_macos = platform == KeyPlatform::Mac;
    let parts: Vec<String> = canonical
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "alt" | "option" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "meta" | "super" | "cmd" | "win" => {
                if is_macos {
                    "Cmd".to_string()
                } else {
                    "Win".to_string()
                }
            }
            "space" => "Space".to_string(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(first) => {
                        let mut out = first.to_uppercase().to_string();
                        out.push_str(chars.as_str());
                        out
                    }
                    None => String::new(),
                }
            }
        })
        .collect();
    if parts.is_empty() {
        "Ctrl + Alt + Space".to_string()
    } else {
        parts.join(" + ")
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
            hotkey: "ctrl+alt+space".to_string(),
        };
        let raw = serde_json::to_string(&cfg).unwrap();
        let parsed: AppSettings = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.hotkey_display(), "Ctrl + Alt + Space");
        assert_eq!(parsed.hotkey_hint(), "Hold Ctrl + Alt + Space to talk");
    }

    #[test]
    fn validated_hotkey_keeps_valid_and_falls_back_on_invalid() {
        let custom = AppSettings {
            hotkey: " ctrl+shift+k ".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(custom.validated_hotkey(), "ctrl+shift+k");

        let broken = AppSettings {
            hotkey: "not+a+shortcut+key".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(broken.validated_hotkey(), DEFAULT_HOTKEY);

        let bare = AppSettings {
            hotkey: "space".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(bare.validated_hotkey(), DEFAULT_HOTKEY);
    }

    #[test]
    fn hotkey_display_formats_mod_and_super_per_platform() {
        assert_eq!(
            format_hotkey_display_for("mod+k", KeyPlatform::Windows),
            "Ctrl + K"
        );
        assert_eq!(
            format_hotkey_display_for("mod+k", KeyPlatform::Mac),
            "Cmd + K"
        );
        assert_eq!(
            format_hotkey_display_for("win+k", KeyPlatform::Windows),
            "Win + K"
        );
        assert_eq!(
            format_hotkey_display_for("win+k", KeyPlatform::Mac),
            "Cmd + K"
        );
    }
}

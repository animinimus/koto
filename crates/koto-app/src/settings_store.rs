use std::fs;
use std::path::PathBuf;

use koto_asr::koto_data_dir;
use rune::{KeyPlatform, Shortcut};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "ctrl+alt+space";

/// Mainstream anti-cheat and protected game processes enabled by default for Safe Mode.
pub const DEFAULT_PROTECTED_PROCESSES: &[&str] = &[
    "vgc.exe",
    "vgk.exe",
    "valorant-win64-shipping.exe",
    "League of Legends.exe",
    "EasyAntiCheat.exe",
    "EasyAntiCheat_EOS.exe",
    "start_protected_game.exe",
    "BEService.exe",
    "BEService_x64.exe",
    "BEDaisy.exe",
    "cod.exe",
    "EAAntiCheat.GameService.exe",
    "EAAntiCheat.GameServiceLauncher.exe",
    "FACEITClient.exe",
    "FACEITService.exe",
    "SGuard64.exe",
    "GameGuard.des",
    "GameMon.des",
    "GameMon64.des",
    "PnkBstrA.exe",
    "PnkBstrB.exe",
];

fn default_auto_paste() -> bool {
    true
}

fn default_close_to_tray() -> bool {
    true
}

fn default_show_pill() -> bool {
    true
}

fn default_show_transcript() -> bool {
    true
}

fn default_transcript_locked() -> bool {
    true
}

pub const DEFAULT_TRANSCRIPT_LINGER_SECS: u32 = 3;
pub const MAX_TRANSCRIPT_LINGER_SECS: u32 = 15;
pub const DEFAULT_TRANSCRIPT_SIZE: [u32; 2] = [280, 400];
pub const MIN_TRANSCRIPT_SIZE: [u32; 2] = [200, 180];
pub const MAX_TRANSCRIPT_SIZE: [u32; 2] = [640, 860];

fn default_transcript_linger_secs() -> u32 {
    DEFAULT_TRANSCRIPT_LINGER_SECS
}

fn default_transcript_size() -> [u32; 2] {
    DEFAULT_TRANSCRIPT_SIZE
}

pub fn clamp_transcript_size(size: [u32; 2]) -> [u32; 2] {
    [
        size[0].clamp(MIN_TRANSCRIPT_SIZE[0], MAX_TRANSCRIPT_SIZE[0]),
        size[1].clamp(MIN_TRANSCRIPT_SIZE[1], MAX_TRANSCRIPT_SIZE[1]),
    ]
}

pub fn default_protected_processes() -> Vec<String> {
    DEFAULT_PROTECTED_PROCESSES
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// Normalizes a user-entered process name or path down to its trimmed executable basename.
pub fn normalize_process_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'').trim();
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    if base.is_empty() {
        None
    } else {
        Some(base.to_string())
    }
}

/// Returns `true` when a running executable name/path matches a configured process entry.
pub fn process_names_match(running: &str, configured: &str) -> bool {
    process_names_match_inner(running, configured, cfg!(target_os = "windows"))
}

fn process_names_match_inner(running: &str, configured: &str, append_exe_fallback: bool) -> bool {
    let Some(running_base) = normalize_process_name(running) else {
        return false;
    };
    let Some(cfg_base) = normalize_process_name(configured) else {
        return false;
    };
    if running_base.eq_ignore_ascii_case(&cfg_base) {
        return true;
    }
    if append_exe_fallback && !cfg_base.contains('.') {
        let with_exe = format!("{cfg_base}.exe");
        return running_base.eq_ignore_ascii_case(&with_exe);
    }
    false
}

/// Deduplicates and normalizes process entries in place while preserving user order.
pub fn sanitize_process_list(list: &mut Vec<String>) {
    let mut cleaned: Vec<String> = Vec::with_capacity(list.len());
    for raw in list.drain(..) {
        let Some(name) = normalize_process_name(&raw) else {
            continue;
        };
        if !cleaned
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name))
        {
            cleaned.push(name);
        }
    }
    *list = cleaned;
}

/// Dictation trigger behavior for the global shortcut and Space key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DictationMode {
    #[default]
    Toggle,
    PushToTalk,
}

/// Persisted UI, audio-chime, Safe Mode, and general preferences for Koto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub dark_mode: bool,
    pub start_chime: bool,
    pub stop_chime: bool,
    pub dictation_mode: DictationMode,
    pub hotkey: String,
    #[serde(default = "default_auto_paste")]
    pub auto_paste: bool,
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub start_in_tray: bool,
    #[serde(default = "default_show_pill")]
    pub show_pill: bool,
    #[serde(default = "default_show_transcript")]
    pub show_transcript: bool,
    #[serde(default = "default_transcript_locked")]
    pub transcript_locked: bool,
    #[serde(default = "default_transcript_linger_secs")]
    pub transcript_linger_secs: u32,
    #[serde(default)]
    pub transcript_pos: Option<[i32; 2]>,
    #[serde(default = "default_transcript_size")]
    pub transcript_size: [u32; 2],
    #[serde(default = "default_protected_processes")]
    pub protected_processes: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            start_chime: true,
            stop_chime: true,
            dictation_mode: DictationMode::Toggle,
            hotkey: DEFAULT_HOTKEY.to_string(),
            auto_paste: default_auto_paste(),
            close_to_tray: default_close_to_tray(),
            start_in_tray: false,
            show_pill: default_show_pill(),
            show_transcript: default_show_transcript(),
            transcript_locked: default_transcript_locked(),
            transcript_linger_secs: default_transcript_linger_secs(),
            transcript_pos: None,
            transcript_size: default_transcript_size(),
            protected_processes: default_protected_processes(),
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
        loaded.transcript_linger_secs = loaded
            .transcript_linger_secs
            .min(MAX_TRANSCRIPT_LINGER_SECS);
        loaded.transcript_size = clamp_transcript_size(loaded.transcript_size);
        sanitize_process_list(&mut loaded.protected_processes);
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
            auto_paste: false,
            close_to_tray: false,
            start_in_tray: true,
            show_pill: false,
            show_transcript: false,
            transcript_locked: false,
            transcript_linger_secs: 5,
            transcript_pos: Some([1440, 220]),
            transcript_size: [300, 460],
            protected_processes: vec!["PathOfExileSteam.exe".to_string()],
        };
        let raw = serde_json::to_string(&cfg).unwrap();
        let parsed: AppSettings = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed, cfg);
        assert_eq!(parsed.hotkey_display(), "Ctrl + Alt + Space");
        assert_eq!(parsed.hotkey_hint(), "Hold Ctrl + Alt + Space to talk");
    }

    #[test]
    fn legacy_settings_json_keeps_default_safe_mode_and_empty_list_stays_empty() {
        let legacy = r#"{"dark_mode":true,"start_chime":true,"stop_chime":true,"dictation_mode":"toggle","hotkey":"ctrl+alt+space"}"#;
        let parsed: AppSettings = serde_json::from_str(legacy).unwrap();
        assert!(parsed.auto_paste);
        assert!(parsed.close_to_tray);
        assert!(!parsed.start_in_tray);
        assert!(parsed.show_pill);
        assert!(parsed.show_transcript);
        assert!(parsed.transcript_locked);
        assert_eq!(
            parsed.transcript_linger_secs,
            DEFAULT_TRANSCRIPT_LINGER_SECS
        );
        assert_eq!(parsed.transcript_pos, None);
        assert_eq!(parsed.transcript_size, DEFAULT_TRANSCRIPT_SIZE);
        assert_eq!(parsed.protected_processes, default_protected_processes());

        let cleared = r#"{"protected_processes":[]}"#;
        let parsed_cleared: AppSettings = serde_json::from_str(cleared).unwrap();
        assert!(parsed_cleared.protected_processes.is_empty());
    }

    #[test]
    fn process_name_normalization_and_matching() {
        assert_eq!(
            normalize_process_name(
                r#"  "C:\Program Files\Grinding Gear Games\PathOfExileSteam.exe"  "#
            ),
            Some("PathOfExileSteam.exe".to_string())
        );
        assert_eq!(normalize_process_name("   "), None);

        assert!(process_names_match_inner(
            r"C:\Program Files\Riot Vanguard\vgc.exe",
            "VGC.EXE",
            true
        ));
        assert!(process_names_match_inner("chrome.exe", "chrome", true));
        assert!(!process_names_match_inner("notepad.exe", "chrome", true));

        let mut raw = vec![
            " vgc.exe ".into(),
            "VGC.EXE".into(),
            "".into(),
            r"C:\Games\PathOfExileSteam.exe".into(),
        ];
        sanitize_process_list(&mut raw);
        assert_eq!(raw, vec!["vgc.exe", "PathOfExileSteam.exe"]);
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

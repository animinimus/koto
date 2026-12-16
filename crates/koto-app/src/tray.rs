use std::sync::{Arc, Mutex};

use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::app_state::{ActivePanel, KotoState};

#[derive(Debug, Clone, PartialEq, Eq)]
struct TraySnapshot {
    listening: bool,
    hotkey_display: String,
}

struct TrayInner {
    tray: Option<Tray>,
    last: TraySnapshot,
    icon_listening: Option<bool>,
}

/// Manages Koto's native system tray / menu bar icon, tooltip, and context menu.
pub struct TrayController {
    inner: Mutex<TrayInner>,
}

impl TrayController {
    /// Registers the native system tray icon and dispatches menu/click events back into `KotoState`.
    /// Returns `None` if the platform system tray could not be created.
    pub fn spawn(app: AppHandle<KotoState>, initial_hotkey: String) -> Option<Arc<Self>> {
        let initial = TraySnapshot {
            listening: false,
            hotkey_display: initial_hotkey,
        };
        let controller = Arc::new(Self {
            inner: Mutex::new(TrayInner {
                tray: None,
                last: initial.clone(),
                icon_listening: Some(false),
            }),
        });

        let spec = TraySpec::new("dev.koto.app", "Koto", build_tray_icon(false))
            .tooltip(tray_tooltip(false, &initial.hotkey_display))
            .menu(build_tray_menu(false));

        let cb_app = app.clone();
        let cb_controller = Arc::clone(&controller);
        match Tray::new(spec, move |event| match event {
            TrayEvent::Activate { token } => {
                if let Some(token) = token {
                    cb_app.activate(token);
                } else {
                    cb_app.open();
                }
            }
            TrayEvent::MenuOpened => {
                let Ok(guard) = cb_controller.inner.lock() else {
                    return;
                };
                if let Some(tray) = guard.tray.as_ref() {
                    tray.set_menu(build_tray_menu(guard.last.listening));
                }
            }
            TrayEvent::Menu(id) => match id.as_str() {
                "open" => cb_app.open(),
                "listen" => cb_app.update(|s, _| s.toggle_listening()),
                "settings" => {
                    cb_app.update(|s, _| s.active_panel = ActivePanel::Settings);
                    cb_app.open();
                }
                "quit" => cb_app.quit(),
                _ => {}
            },
            _ => {}
        }) {
            Ok(tray) => {
                if let Ok(mut guard) = controller.inner.lock() {
                    guard.tray = Some(tray);
                }
                Some(controller)
            }
            Err(err) => {
                eprintln!("koto: system tray unavailable: {err}");
                None
            }
        }
    }

    #[cfg(test)]
    pub fn dummy_for_test() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(TrayInner {
                tray: None,
                last: TraySnapshot {
                    listening: false,
                    hotkey_display: String::new(),
                },
                icon_listening: Some(false),
            }),
        })
    }

    /// Updates the tray icon, tooltip, and menu whenever listening state or shortcut changes.
    pub fn sync(&self, listening: bool, hotkey_display: &str) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let TrayInner {
            tray,
            last,
            icon_listening,
        } = &mut *guard;
        let state_changed = last.listening != listening || last.hotkey_display != hotkey_display;
        let icon_needs_sync = *icon_listening != Some(listening);
        if !state_changed && !icon_needs_sync {
            return;
        }
        let prev_listening = last.listening;
        last.listening = listening;
        last.hotkey_display.clear();
        last.hotkey_display.push_str(hotkey_display);

        let Some(tray) = tray.as_ref() else {
            return;
        };
        if icon_needs_sync {
            match tray.set_icon(build_tray_icon(listening)) {
                Ok(()) => *icon_listening = Some(listening),
                Err(err) => {
                    *icon_listening = None;
                    eprintln!("koto: failed to update tray icon: {err}");
                }
            }
        }
        if prev_listening != listening {
            tray.set_menu(build_tray_menu(listening));
        }
        if state_changed {
            tray.set_tooltip(tray_tooltip(listening, hotkey_display));
        }
    }

    /// Explicitly tears down the native tray handle after releasing `inner` to avoid callback deadlocks.
    pub fn shutdown(&self) {
        let tray = self
            .inner
            .lock()
            .ok()
            .and_then(|mut guard| guard.tray.take());
        drop(tray);
    }
}

pub fn tray_tooltip(listening: bool, hotkey_display: &str) -> String {
    if listening {
        "Koto — Listening…".to_string()
    } else if hotkey_display.trim().is_empty() {
        "Koto — Ready".to_string()
    } else {
        format!("Koto — Ready ({hotkey_display})")
    }
}

pub fn build_tray_menu(listening: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open Koto"),
        TrayItem::action(
            "listen",
            if listening {
                "Stop Dictation"
            } else {
                "Start Dictation"
            },
        ),
        TrayItem::action("settings", "Settings…"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit Koto"),
    ]
}

/// Renders an antialiased Chladni ring-and-dot tray glyph across standard and HiDPI sizes.
pub fn build_tray_icon(listening: bool) -> TrayIcon {
    let icon_16 = render_glyph(16, listening);
    let icon_22 = render_glyph(22, listening);
    let icon_32 = render_glyph(32, listening);
    let icon_44 = render_glyph(44, listening);

    TrayIcon::rgba(22, 22, icon_22)
        .with_rgba(44, 44, icon_44)
        .with_rgba(16, 16, icon_16)
        .with_rgba(32, 32, icon_32)
        .template(!listening)
}

fn render_glyph(size: u32, listening: bool) -> Vec<u8> {
    let center = (size as f32 - 1.0) * 0.5;
    let scale = size as f32 / 44.0;
    let ring_r = 13.0 * scale;
    let ring_half_w = (1.6 * scale).max(0.85);
    let dot_r = (4.6 * scale).max(1.8);

    let (ring_rgb, dot_rgb) = if listening {
        ([232u8, 101, 82], [232u8, 101, 82])
    } else if cfg!(target_os = "macos") {
        ([242u8, 242, 246], [242u8, 242, 246])
    } else {
        ([243u8, 243, 244], [159u8, 180, 217])
    };

    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let ring_a = (ring_half_w - (dist - ring_r).abs()).clamp(0.0, 1.0);
            let dot_a = (dot_r - dist).clamp(0.0, 1.0);
            let alpha = ring_a.max(dot_a);
            if alpha <= 0.0 {
                continue;
            }
            let rgb = if dot_a >= ring_a { dot_rgb } else { ring_rgb };
            let idx = ((y * size + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[
                rgb[0],
                rgb[1],
                rgb[2],
                (alpha * 255.0).round() as u8,
            ]);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_tooltip_and_menu_reflect_listening_state() {
        assert_eq!(
            tray_tooltip(false, "Ctrl + Alt + Space"),
            "Koto — Ready (Ctrl + Alt + Space)"
        );
        assert_eq!(
            tray_tooltip(true, "Ctrl + Alt + Space"),
            "Koto — Listening…"
        );

        let idle_menu = build_tray_menu(false);
        assert_eq!(idle_menu.len(), 5);
        let live_menu = build_tray_menu(true);
        assert_eq!(live_menu.len(), 5);
    }

    #[test]
    fn tray_glyph_generates_exact_rgba_buffers() {
        let idle = render_glyph(22, false);
        assert_eq!(idle.len(), 22 * 22 * 4);
        assert!(idle.as_chunks::<4>().0.iter().any(|px| px[3] > 0));

        let live = render_glyph(44, true);
        assert_eq!(live.len(), 44 * 44 * 4);
        assert!(
            live.as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] == 232 && px[3] > 0)
        );
    }
}

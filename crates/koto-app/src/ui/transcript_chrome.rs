use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use rune::{
    Color, Cursor, El, LineCap, LiveRev, MaterialParams, Shape, SystemMaterial, canvas,
    canvas_with_live, el,
};

use crate::theme::{ThemeTokens, srgb_hex};
use crate::ui::transcript::TranscriptOverlayState;

/// Reads the live OS pointer coordinates on Windows (immune to overlay origin drift).
#[cfg(all(target_os = "windows", not(test)))]
pub fn cursor_screen_pos() -> Option<[i32; 2]> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `pt` is a valid writable stack `POINT`.
    if unsafe { GetCursorPos(&mut pt) } != 0 {
        Some([pt.x, pt.y])
    } else {
        None
    }
}

/// Reads the live physical top-left origin of Koto's own transcript overlay window on Windows.
/// Prevents snapping back to a stale placement after `.window_drag()` moves the HWND across monitors.
#[cfg(all(target_os = "windows", not(test)))]
pub fn transcript_window_origin() -> Option<[i32; 2]> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, GetWindowThreadProcessId,
    };
    let title: Vec<u16> = "koto-live-transcript\0".encode_utf16().collect();
    // SAFETY: `title` is null-terminated UTF-16; `pid` and `rect` are valid stack outputs.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() {
            return None;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) != 0 {
            Some([rect.left, rect.top])
        } else {
            None
        }
    }
}

#[cfg(not(all(target_os = "windows", not(test))))]
pub fn cursor_screen_pos() -> Option<[i32; 2]> {
    None
}

#[cfg(not(all(target_os = "windows", not(test))))]
pub fn transcript_window_origin() -> Option<[i32; 2]> {
    None
}

pub fn glass_params(t: &ThemeTokens) -> (Color, MaterialParams) {
    let tint_rgb = if t.dark {
        srgb_hex(0x0C0D10, 1.0)
    } else {
        srgb_hex(0xF7F8FC, 1.0)
    };
    let params = MaterialParams::new()
        .tint(tint_rgb)
        .tint_opacity(if t.dark { 0.56 } else { 0.62 })
        .luminosity_opacity(if t.dark { 0.68 } else { 0.78 })
        .saturation(1.35);
    (tint_rgb, params)
}

/// Native behind-window blur card chrome shared by locked and unlocked states.
pub fn card_material(t: &ThemeTokens) -> (Color, SystemMaterial, MaterialParams) {
    let (tint_rgb, params) = glass_params(t);
    let fill = tint_rgb.alpha(if t.dark { 0.56 } else { 0.62 });
    (fill, SystemMaterial::Popover, params)
}

/// Slim right-side scrollbar thumb rendered via `canvas_with_live` only when content overflows.
pub fn scrollbar_overlay(
    t: &ThemeTokens,
    scroll_rev: &LiveRev,
    scroll_metrics: Arc<Mutex<(f32, f32, f32)>>,
    scale_bits: Arc<AtomicU32>,
    bright: bool,
) -> El {
    let track_color = if t.dark {
        Color::WHITE.alpha(0.07)
    } else {
        srgb_hex(0x12151D, 0.08)
    };
    let thumb_color = if t.dark {
        Color::WHITE.alpha(if bright { 0.44 } else { 0.26 })
    } else {
        srgb_hex(0x12151D, if bright { 0.40 } else { 0.24 })
    };

    canvas_with_live(scroll_rev, move |size, scale, shape| {
        scale_bits.store(scale.to_bits(), Ordering::Relaxed);
        let (offset_y, max_y, viewport_h) =
            scroll_metrics.lock().map(|m| *m).unwrap_or((0.0, 0.0, 0.0));
        if max_y <= 1.0 || viewport_h <= 1.0 {
            return shape;
        }
        let h = size[1];
        if h <= 8.0 {
            return shape;
        }
        let total = viewport_h + max_y;
        let thumb_h = ((viewport_h / total) * h).clamp(24.0, h);
        let travel = (h - thumb_h).max(0.0);
        let frac = (offset_y / max_y).clamp(0.0, 1.0);
        let thumb_y = frac * travel;
        let bar_w = 3.5;
        let x = (size[0] - bar_w) * 0.5;

        shape
            .rounded_rect([x, 0.0, bar_w, h], 2.0, track_color)
            .rounded_rect([x, thumb_y, bar_w, thumb_h], 2.0, thumb_color)
    })
    .key("transcript-scrollbar")
    .w(8.0)
    .pin(None, Some(22.0), Some(5.0), Some(24.0))
}

/// Generous `32×32` corner resize hit zone mounted as a sibling outside `.window_drag()`.
pub fn resize_corner_grip(t: &ThemeTokens, visible: bool) -> El {
    let tick_color = if t.dark {
        Color::WHITE.alpha(0.72)
    } else {
        srgb_hex(0x141418, 0.56)
    };

    let mut shape = Shape::with_capacity(2).view_box(32.0, 32.0);
    if visible {
        // Two crisp diagonal ticks following the 20pt rounded bottom-right corner arc.
        shape = shape
            .line([15.0, 26.0], [26.0, 15.0], 1.5, LineCap::Round, tick_color)
            .line([20.0, 26.0], [26.0, 20.0], 1.5, LineCap::Round, tick_color);
    }

    el().key("transcript-resize-grip")
        .hit()
        .no_window_drag()
        .cursor(Cursor::ResizeNwse)
        .size(32.0, 32.0)
        .pin(None, None, Some(0.0), Some(0.0))
        .on_hover_change(|s: &mut TranscriptOverlayState, over, _| s.grip_hovered = over)
        .on_drag(|s: &mut TranscriptOverlayState, d, _| s.handle_resize_drag(d))
        .child(canvas(shape).w(32.0).h(32.0))
}

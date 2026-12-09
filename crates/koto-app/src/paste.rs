//! Platform helpers for checking foreground focus and pasting dictated text at the cursor.

/// Returns `true` when Koto's own process owns the current OS foreground window.
pub fn is_current_process_foreground() -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };

        // SAFETY: Win32 window/process queries with valid stack output pointer.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            pid != 0 && pid == GetCurrentProcessId()
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Sends a system paste shortcut (`Ctrl+V` on Windows, `Cmd+V` on macOS) to the active app.
pub fn trigger_paste_shortcut() {
    #[cfg(target_os = "windows")]
    {
        use std::mem::size_of;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL,
            VK_LMENU, VK_MENU, VK_RMENU, VK_V,
        };

        let key_event = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        // Release Alt in case a Ctrl+Alt+Space push-to-talk chord just ended, then send Ctrl+V.
        let inputs = [
            key_event(VK_MENU, true),
            key_event(VK_LMENU, true),
            key_event(VK_RMENU, true),
            key_event(VK_CONTROL, false),
            key_event(VK_V, false),
            key_event(VK_V, true),
            key_event(VK_CONTROL, true),
        ];

        // SAFETY: `inputs` points to a contiguous initialized slice of `INPUT` structs.
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("osascript")
            .args([
                "-e",
                r#"tell application "System Events" to keystroke "v" using command down"#,
            ])
            .spawn();
    }
}

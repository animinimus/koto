//! Platform helpers for foreground checks, anti-cheat detection, and cursor pasting.

use std::sync::atomic::{AtomicBool, Ordering};

static PASTE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Returns `true` while an asynchronous paste shortcut delivery is still running.
pub fn is_paste_in_flight() -> bool {
    PASTE_IN_FLIGHT.load(Ordering::Acquire)
}

#[cfg(any(target_os = "windows", test))]
const PROTECTED_PROCESS_NAMES: &[&str] = &[
    "vgk.exe",
    "vgc.exe",
    "riotclientservices.exe",
    "valorant-win64-shipping.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "bedaisy.exe",
    "faceitclient.exe",
    "faceitservice.exe",
    "sguard64.exe",
    "gameguard.des",
];

/// Returns `true` when `exe` matches a known anti-cheat or protected game executable.
#[cfg(any(target_os = "windows", test))]
pub fn is_protected_process_name(exe: &str) -> bool {
    let base = exe.rsplit(['\\', '/']).next().unwrap_or(exe).trim();
    let lower = base.to_ascii_lowercase();
    PROTECTED_PROCESS_NAMES.iter().any(|&name| lower == name)
}

/// Returns `true` when any protected game or anti-cheat process is currently running.
pub fn has_active_protected_process() -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::mem::{size_of, zeroed};
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };

        // SAFETY: Snapshot handle is checked against INVALID_HANDLE_VALUE and always closed.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                // Fail closed so a snapshot error falls back to Clipboard-Only.
                return true;
            }
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) == 0 {
                CloseHandle(snap);
                return true;
            }
            let mut found = false;
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if is_protected_process_name(&exe) {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
            CloseHandle(snap);
            found
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Status notice shown when Koto copies dictation cleanly without synthetic paste.
pub fn clipboard_only_notice(protected_active: bool) -> &'static str {
    if protected_active {
        "Clipboard Only — protected game or anti-cheat active"
    } else {
        "Copied dictation to clipboard"
    }
}

/// Completes clipboard delivery by pasting to external apps or recording a Clipboard-Only notice.
pub fn finish_copied_delivery(
    res: Result<(), impl std::fmt::Display>,
    window_focused: bool,
    status_notice: &mut Option<String>,
) {
    if let Err(err) = res {
        *status_notice = Some(format!("Transcript not pasted: {err}"));
        return;
    }
    let protected = has_active_protected_process();
    let koto_active = window_focused || is_current_process_foreground();
    if !protected && !koto_active {
        *status_notice = None;
        trigger_paste_shortcut();
    } else {
        *status_notice = Some(clipboard_only_notice(protected).to_string());
    }
}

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
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            SendInput, VK_CONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RMENU, VK_RSHIFT,
            VK_RWIN, VK_SHIFT, VK_V,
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

        let mut inputs = Vec::with_capacity(12);
        // SAFETY: Querying async key state requires no pointers and returns key-down bit 0x8000.
        unsafe {
            for &vk in &[
                VK_MENU, VK_LMENU, VK_RMENU, VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN,
            ] {
                if (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 {
                    inputs.push(key_event(vk, true));
                }
            }
        }
        inputs.push(key_event(VK_CONTROL, false));
        inputs.push(key_event(VK_V, false));
        inputs.push(key_event(VK_V, true));
        inputs.push(key_event(VK_CONTROL, true));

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
        PASTE_IN_FLIGHT.store(true, Ordering::Release);
        match std::process::Command::new("osascript")
            .args([
                "-e",
                r#"tell application "System Events" to keystroke "v" using command down"#,
            ])
            .spawn()
        {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                    PASTE_IN_FLIGHT.store(false, Ordering::Release);
                });
            }
            Err(_) => {
                PASTE_IN_FLIGHT.store(false, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{finish_copied_delivery, is_protected_process_name};

    #[test]
    fn recognizes_protected_process_names_case_insensitively() {
        assert!(is_protected_process_name("VGC.EXE"));
        assert!(is_protected_process_name(
            r"C:\Program Files\Riot Vanguard\vgk.exe"
        ));
        assert!(is_protected_process_name("EasyAntiCheat_EOS.exe"));
        assert!(!is_protected_process_name("notepad.exe"));
        assert!(!is_protected_process_name(""));
    }

    #[test]
    fn finish_copied_delivery_surfaces_errors_and_foreground_notices() {
        let mut notice = None;
        finish_copied_delivery(Err("Superseded"), false, &mut notice);
        assert_eq!(notice.as_deref(), Some("Transcript not pasted: Superseded"));

        finish_copied_delivery(Ok::<(), &str>(()), true, &mut notice);
        assert!(notice.is_some());
    }
}

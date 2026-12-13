//! Platform helpers for foreground checks, Safe Mode process detection, and cursor pasting.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::settings_store::{normalize_process_name, process_names_match};

static PASTE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Returns `true` while an asynchronous paste shortcut delivery is still running.
pub fn is_paste_in_flight() -> bool {
    PASTE_IN_FLIGHT.load(Ordering::Acquire)
}

/// Returns the running process basename if `exe` matches any entry in `protected_list`.
#[cfg(any(target_os = "windows", target_os = "macos", test))]
pub fn match_protected_process(exe: &str, protected_list: &[String]) -> Option<String> {
    let running_base = normalize_process_name(exe)?;
    protected_list
        .iter()
        .any(|configured| process_names_match(&running_base, configured))
        .then_some(running_base)
}

/// Kernel / pseudo-process names on Windows that do not represent user-launchable executables.
#[cfg(any(target_os = "windows", test))]
const IGNORED_SYSTEM_PROCESSES: &[&str] = &[
    "[system process]",
    "system",
    "registry",
    "memory compression",
    "secure system",
    "idle",
];

fn current_executable_basename() -> Option<String> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// Normalizes, filters, deduplicates, and sorts running process names for UI selection.
#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn dedupe_and_sort_running_processes<I, S>(names: I, own_exe: Option<&str>) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out: Vec<String> = Vec::new();
    for raw in names {
        let Some(base) = normalize_process_name(raw.as_ref()) else {
            continue;
        };
        #[cfg(any(target_os = "windows", test))]
        {
            let lower = base.to_ascii_lowercase();
            if IGNORED_SYSTEM_PROCESSES.contains(&lower.as_str()) {
                continue;
            }
        }
        if own_exe.is_some_and(|own| base.eq_ignore_ascii_case(own)) {
            continue;
        }
        if !out
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&base))
        {
            out.push(base);
        }
    }
    out.sort_by_key(|name| name.to_ascii_lowercase());
    out
}

/// Returns a sorted, deduplicated list of currently running process executable names.
pub fn list_running_processes() -> Vec<String> {
    let own_exe = current_executable_basename();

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
                return Vec::new();
            }
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) == 0 {
                CloseHandle(snap);
                return Vec::new();
            }
            let mut raw_names = Vec::new();
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                raw_names.push(String::from_utf16_lossy(&entry.szExeFile[..end]));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
            CloseHandle(snap);
            dedupe_and_sort_running_processes(raw_names, own_exe.as_deref())
        }
    }

    #[cfg(target_os = "macos")]
    {
        let Ok(output) = std::process::Command::new("ps")
            .args(["-axo", "comm="])
            .output()
        else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        dedupe_and_sort_running_processes(stdout.lines(), own_exe.as_deref())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = own_exe;
        Vec::new()
    }
}

/// Returns the name of an active process from `protected_list`, if any is currently running.
pub fn find_active_protected_process(protected_list: &[String]) -> Option<String> {
    if protected_list.is_empty() {
        return None;
    }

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
                // Fail closed when process enumeration is unavailable while protections are configured.
                return Some("a protected process".to_string());
            }
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) == 0 {
                CloseHandle(snap);
                return Some("a protected process".to_string());
            }
            let mut found = None;
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if let Some(matched) = match_protected_process(&exe, protected_list) {
                    found = Some(matched);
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

    #[cfg(target_os = "macos")]
    {
        let Ok(output) = std::process::Command::new("ps")
            .args(["-axo", "comm="])
            .output()
        else {
            // Fail closed when process enumeration is unavailable while protections are configured.
            return Some("a protected process".to_string());
        };
        if !output.status.success() {
            return Some("a protected process".to_string());
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if let Some(matched) = match_protected_process(line, protected_list) {
                return Some(matched);
            }
        }
        None
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

/// Status notice shown when Koto copies dictation cleanly without synthetic paste.
pub fn clipboard_only_notice(blocked_process: Option<&str>) -> String {
    match blocked_process {
        Some(proc_name) => format!("Clipboard Only — {proc_name} is running"),
        None => "Copied dictation to clipboard".to_string(),
    }
}

/// Completes clipboard delivery by pasting to external apps or recording a Clipboard-Only notice.
pub fn finish_copied_delivery(
    res: Result<(), impl std::fmt::Display>,
    window_focused: bool,
    auto_paste: bool,
    blocked_process: Option<&str>,
    status_notice: &mut Option<String>,
) {
    if let Err(err) = res {
        *status_notice = Some(format!("Transcript not pasted: {err}"));
        return;
    }
    let koto_active = window_focused || is_current_process_foreground();
    if auto_paste && blocked_process.is_none() && !koto_active {
        *status_notice = None;
        trigger_paste_shortcut();
    } else {
        *status_notice = Some(clipboard_only_notice(blocked_process));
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
    use super::{
        dedupe_and_sort_running_processes, finish_copied_delivery, match_protected_process,
    };
    use crate::settings_store::default_protected_processes;

    #[test]
    fn recognizes_protected_process_names_case_insensitively() {
        let list = default_protected_processes();
        assert_eq!(
            match_protected_process("VGC.EXE", &list).as_deref(),
            Some("VGC.EXE")
        );
        assert_eq!(
            match_protected_process(r"C:\Program Files\Riot Vanguard\vgk.exe", &list).as_deref(),
            Some("vgk.exe")
        );
        assert_eq!(
            match_protected_process("EasyAntiCheat_EOS.exe", &list).as_deref(),
            Some("EasyAntiCheat_EOS.exe")
        );
        assert_eq!(match_protected_process("notepad.exe", &list), None);
        assert_eq!(match_protected_process("", &list), None);
    }

    #[test]
    fn finish_copied_delivery_surfaces_errors_and_clipboard_notices() {
        let mut notice = None;
        finish_copied_delivery(Err("Superseded"), false, true, None, &mut notice);
        assert_eq!(notice.as_deref(), Some("Transcript not pasted: Superseded"));

        finish_copied_delivery(Ok::<(), &str>(()), true, true, None, &mut notice);
        assert_eq!(notice.as_deref(), Some("Copied dictation to clipboard"));

        finish_copied_delivery(
            Ok::<(), &str>(()),
            false,
            true,
            Some("PathOfExileSteam.exe"),
            &mut notice,
        );
        assert_eq!(
            notice.as_deref(),
            Some("Clipboard Only — PathOfExileSteam.exe is running")
        );

        finish_copied_delivery(Ok::<(), &str>(()), false, false, None, &mut notice);
        assert_eq!(notice.as_deref(), Some("Copied dictation to clipboard"));
    }

    #[test]
    fn running_process_list_dedupes_filters_and_sorts() {
        let items = vec![
            "System",
            "[System Process]",
            "chrome.exe",
            "CHROME.EXE",
            r"C:\Games\PathOfExileSteam.exe",
            "koto-app.exe",
            "Discord.exe",
        ];
        let out = dedupe_and_sort_running_processes(items, Some("koto-app.exe"));
        assert_eq!(
            out,
            vec!["chrome.exe", "Discord.exe", "PathOfExileSteam.exe"]
        );
    }
}

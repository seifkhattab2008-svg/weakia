use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some((&mut info as *mut TOKEN_ELEVATION).cast()), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        ok && info.TokenIsElevated != 0
    }
}

/// Returns false if the UAC prompt was declined or the launch failed.
pub fn relaunch_elevated() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe { ShellExecuteW(HWND::default(), w!("runas"), PCWSTR(path.as_ptr()), w!("--relaunched"), PCWSTR::null(), SW_SHOWNORMAL) };
    result.0 as isize > 32
}

pub fn autostart_set(on: bool) -> Result<(), String> {
    let code = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(Some(0)).collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("weakia"), REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32) }.0
    } else {
        let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("weakia")) }.0;
        // 2 = value not found, which already means "off".
        if code == 2 { 0 } else { code }
    };
    if code == 0 { Ok(()) } else { Err(format!("registry error {code}")) }
}

pub fn autostart_get() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("weakia"), RRF_RT_REG_SZ, None, None, None) }.0 == 0
}
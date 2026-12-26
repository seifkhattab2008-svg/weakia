use std::os::windows::ffi::OsStrExt;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};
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
    let args = HSTRING::from(format!("--relaunched {}", std::process::id()));
    let result = unsafe { ShellExecuteW(HWND::default(), w!("runas"), PCWSTR(path.as_ptr()), &args, PCWSTR::null(), SW_SHOWNORMAL) };
    result.0 as isize > 32
}

/// In the elevated copy: wait for the old process to exit, so that the
/// single-instance check does not mistake it for a running weakia.
pub fn wait_for_previous() {
    let mut args = std::env::args();
    if args.find(|a| a == "--relaunched").is_none() { return; }
    let Some(pid) = args.next().and_then(|p| p.parse::<u32>().ok()) else { return };
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(process, 30_000);
            let _ = CloseHandle(process);
        }
    }
}

/// True when an elevated weakia is running and this copy is not elevated. The
/// single-instance plugin is refused access to that mutex and would let this copy
/// start. The name is the one the plugin derives from the app identifier.
pub fn elevated_instance_running() -> bool {
    const MUTEX_ALL_ACCESS: SYNCHRONIZATION_ACCESS_RIGHTS = SYNCHRONIZATION_ACCESS_RIGHTS(0x001F_0001);
    match unsafe { OpenMutexW(MUTEX_ALL_ACCESS, false, w!("com.weakia.app-sim")) } {
        Ok(mutex) => {
            let _ = unsafe { CloseHandle(mutex) };
            false
        }
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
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
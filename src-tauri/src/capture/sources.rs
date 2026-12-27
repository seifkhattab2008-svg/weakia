//! Monitors and windows that can be captured.

use serde::Serialize;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Monitor { pub handle: HMONITOR, pub rect: RECT, primary: bool }

#[derive(Serialize)]
pub struct MonitorInfo { index: u32, width: i32, height: i32, primary: bool }

#[derive(Serialize)]
pub struct WindowInfo { pub exe: String, pub title: String, #[serde(skip)] pub handle: isize }

#[derive(Serialize)]
pub struct Sources { monitors: Vec<MonitorInfo>, windows: Vec<WindowInfo> }

unsafe extern "system" fn add_monitor(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(handle, &mut info).as_bool() {
        // MONITORINFOF_PRIMARY is 1.
        (*(data.0 as *mut Vec<Monitor>)).push(Monitor { handle, rect: info.rcMonitor, primary: info.dwFlags & 1 != 0 });
    }
    true.into()
}

/// The primary monitor first, then left to right.
fn monitors() -> Vec<Monitor> {
    let mut all: Vec<Monitor> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(HDC::default(), None, Some(add_monitor), LPARAM(&mut all as *mut _ as isize)) };
    all.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    all
}

/// Index 0 is the primary monitor.
pub fn monitor(index: u32) -> Result<Monitor, String> {
    monitors().into_iter().nth(index as usize).ok_or_else(|| "The chosen monitor is not connected.".into())
}

unsafe extern "system" fn add_window(window: HWND, data: LPARAM) -> BOOL {
    let mut pid = 0u32;
    GetWindowThreadProcessId(window, Some(&mut pid));
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
    let tool = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
    if pid != std::process::id() && IsWindowVisible(window).as_bool() && cloaked == 0 && !tool {
        let mut title = [0u16; 256];
        let len = GetWindowTextW(window, &mut title).max(0) as usize;
        if len > 0 {
            (*(data.0 as *mut Vec<WindowInfo>)).push(WindowInfo {
                exe: exe_name(pid), title: String::from_utf16_lossy(&title[..len]), handle: window.0 as isize,
            });
        }
    }
    true.into()
}

fn windows() -> Vec<WindowInfo> {
    let mut all: Vec<WindowInfo> = Vec::new();
    let _ = unsafe { EnumWindows(Some(add_window), LPARAM(&mut all as *mut _ as isize)) };
    all.retain(|w| !w.exe.is_empty());
    all
}

/// The same program and title. A changed title is accepted only if the program
/// has a single window, so that a different window is never recorded by mistake.
pub fn window(exe: &str, title: &str) -> Result<HWND, String> {
    let mut same: Vec<WindowInfo> = windows().into_iter().filter(|w| w.exe == exe).collect();
    let exact = same.iter().position(|w| w.title == title);
    let found = match exact {
        Some(i) => Some(same.swap_remove(i)),
        None if same.len() == 1 => same.pop(),
        None => None,
    };
    found.map(|w| HWND(w.handle as *mut _)).ok_or_else(|| "The chosen window was not found. Pick it again.".into())
}

pub fn exe_name(pid: u32) -> String {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::*;
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        if !found { return String::new(); }
        String::from_utf16_lossy(&path[..len as usize]).rsplit('\\').next().unwrap_or_default().to_string()
    }
}

/// The program in front, unless it is this app or the desktop.
pub fn foreground_exe() -> String {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() { return String::new(); }
    let name = exe_name(pid);
    if name.eq_ignore_ascii_case("explorer.exe") { String::new() } else { name }
}

/// The title of the window in front, unless it belongs to this app.
pub fn foreground_title() -> String {
    let mut pid = 0u32;
    let mut title = [0u16; 256];
    let len = unsafe {
        let window = GetForegroundWindow();
        GetWindowThreadProcessId(window, Some(&mut pid));
        GetWindowTextW(window, &mut title).max(0) as usize
    };
    if pid == std::process::id() || foreground_exe().is_empty() { return String::new(); }
    String::from_utf16_lossy(&title[..len])
}

#[tauri::command]
pub async fn capture_sources() -> Result<Sources, String> {
    let monitors = monitors().iter().enumerate().map(|(i, m)| MonitorInfo {
        index: i as u32, width: m.rect.right - m.rect.left, height: m.rect.bottom - m.rect.top, primary: m.primary,
    }).collect();
    Ok(Sources { monitors, windows: windows() })
}

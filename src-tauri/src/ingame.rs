//! The in-game panel: a borderless, transparent, topmost window over the game's
//! monitor. It works over windowed and borderless games. An exclusive
//! full-screen game would be minimised by any other window, so it is left alone.

use std::sync::atomic::{AtomicIsize, Ordering};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow, GetSystemMetrics, SM_CMONITORS, MB_ICONWARNING};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;

const LABEL: &str = "ingame";
/// The window that had focus before the panel opened.
static PREVIOUS: AtomicIsize = AtomicIsize::new(0);

pub fn toggle(app: &AppHandle) {
    if app.get_webview_window(LABEL).is_some() {
        close(app);
    } else if let Err(e) = open(app) {
        let _ = app.emit("weakia://error", e);
    }
}

fn open(app: &AppHandle) -> Result<(), String> {
    if unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) {
        let _ = unsafe { MessageBeep(MB_ICONWARNING) };
        return Err("The in-game panel needs the game in borderless or windowed mode.".into());
    }
    let previous = unsafe { GetForegroundWindow() };
    PREVIOUS.store(previous.0 as isize, Ordering::Relaxed);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(previous, MONITOR_DEFAULTTOPRIMARY), &mut info) };
    // A chosen monitor wins; -1 or an unplugged one keeps the game's monitor.
    let area = match usize::try_from(crate::settings::load().overlay.panel_monitor) {
        Ok(index) if index < unsafe { GetSystemMetrics(SM_CMONITORS) } as usize => crate::overlay::monitor_area(index).0,
        _ => info.rcMonitor,
    };

    // Created on demand and destroyed on close, so it costs nothing while hidden.
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("panel.html".into()))
        .title("weakia")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = window.set_position(PhysicalPosition::new(area.left, area.top));
    let _ = window.set_size(PhysicalSize::new((area.right - area.left) as u32, (area.bottom - area.top) as u32));
    window.show().and_then(|_| window.set_focus()).map_err(|e| e.to_string())
}

pub fn close(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let _ = window.destroy();
    let previous = HWND(PREVIOUS.swap(0, Ordering::Relaxed) as *mut _);
    if !previous.0.is_null() {
        let _ = unsafe { SetForegroundWindow(previous) };
    }
}

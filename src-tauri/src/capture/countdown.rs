//! A small number in the middle of the screen before a delayed screenshot.

use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};

const LABEL: &str = "countdown";

/// Waits `seconds`, showing them if asked. The window is gone before this returns.
pub fn wait(app: &AppHandle, seconds: u64, show: bool) {
    let total = Duration::from_secs(seconds.min(30));
    // Any window over an exclusive full-screen game would minimise it.
    let exclusive = unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN);
    let window = (show && !total.is_zero() && !exclusive).then(|| {
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("countdown.html".into()))
            .initialization_script(&format!("window.weakiaSeconds = {};", total.as_secs()))
            .title("weakia")
            .inner_size(160.0, 160.0)
            .center()
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .build()
    });
    if let Some(Ok(window)) = &window { let _ = window.set_ignore_cursor_events(true); }
    std::thread::sleep(total);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
        // Lets the screen repaint without the number.
        std::thread::sleep(Duration::from_millis(150));
    }
}

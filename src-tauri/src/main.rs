#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod admin;
mod commands;
mod hotkeys;
mod overlay;
mod sensors;
mod settings;

use commands::AppState;
use parking_lot::Mutex;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, BOOL, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE};

pub fn show_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn hide_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.hide();
    }
}

fn toggle_overlay(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut current = state.settings.lock();
    let mut next = current.clone();
    next.overlay.enabled = !next.overlay.enabled;
    if let Err(e) = commands::commit(&state, &mut current, next) {
        let _ = app.emit("weakia://error", e);
    }
}

pub fn on_hotkey(app: &AppHandle, id: i32) {
    match id {
        1 => toggle_overlay(app),
        2 => {
            let visible = app.get_webview_window("panel").and_then(|w| w.is_visible().ok()).unwrap_or(false);
            if visible { hide_panel(app) } else { show_panel(app) }
        }
        _ => {}
    }
}

/// Returns false when another instance already owns the mutex.
fn single_instance() -> bool {
    let relaunched = std::env::args().any(|a| a == "--relaunched");
    for _ in 0..50 {
        unsafe {
            let Ok(handle) = CreateMutexW(None, BOOL(1), w!("Local\\weakia-single-instance")) else { return true };
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true; // the handle stays open for the life of the process
            }
            let _ = CloseHandle(handle);
        }
        if !relaunched {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), w!("weakia")) {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    false
}

fn main() {
    if !single_instance() {
        return;
    }
    let config = settings::load();
    if config.general.always_admin && !admin::is_elevated() && admin::relaunch_elevated() {
        return;
    }

    let app = tauri::Builder::default()
        .setup(move |app| {
            let hub = sensors::SensorHub::start(config.overlay.interval_ms);
            let overlay = overlay::OverlayHandle::start(hub.clone(), config.overlay.clone());
            app.manage(AppState { hub: hub.clone(), overlay, settings: Mutex::new(config.clone()) });

            let show = MenuItem::with_id(app, "show", "Show panel", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "Toggle overlay", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &toggle, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(Image::from_bytes(include_bytes!("../icons/icon.png"))?)
                .tooltip("weakia")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_panel(app),
                    "toggle" => toggle_overlay(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show_panel(tray.app_handle());
                    }
                })
                .build(app)?;

            hotkeys::init(app.handle().clone());
            if let Err(failed) = hotkeys::register(&config.general.hotkeys) {
                eprintln!("hotkeys unavailable: {}", failed.join(", "));
            }
            if config.general.start_minimized {
                hide_panel(app.handle());
            }

            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                let interval = handle.state::<AppState>().settings.lock().overlay.interval_ms;
                std::thread::sleep(Duration::from_millis(interval.clamp(100, 5000)));
                let _ = handle.emit("weakia://snapshot", hub.snapshot());
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if app.state::<AppState>().settings.lock().general.tray_close {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot, commands::get_device_info, commands::get_settings, commands::set_settings,
            commands::reset_page, commands::reset_all, commands::undo_page, commands::get_styles,
            commands::preview_style, commands::overlay_set_enabled, commands::overlay_set_style,
            commands::overlay_set_options, commands::overlay_move, commands::overlay_lock,
            commands::recording_start, commands::recording_stop, commands::recording_status,
            commands::screenshot_take, commands::filters_apply, commands::filters_reset,
            commands::filters_original, commands::hotkeys_set, commands::admin_status,
            commands::admin_relaunch, commands::app_quit, commands::panel_show, commands::panel_hide,
            commands::open_folder, commands::copy_to_clipboard, commands::reset_extremes
        ])
        .build(tauri::generate_context!())
        .expect("failed to build weakia");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            app.state::<AppState>().overlay.shutdown();
        }
    });
}
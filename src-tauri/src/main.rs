#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod admin;
mod capture;
mod commands;
mod filters;
mod hotkeys;
mod overlay;
mod sensors;
mod settings;

use std::{sync::Arc, time::Duration};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Listener, Manager, RunEvent, WindowEvent};
use overlay::OverlayHandle;

fn show_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn toggle_overlay(app: &AppHandle) {
    let mut s = settings::load();
    s.overlay.enabled = !s.overlay.enabled;
    let _ = settings::save(&s);
    app.state::<OverlayHandle>().apply(&s);
}

fn on_hotkey(app: &AppHandle, action: hotkeys::Action) {
    use hotkeys::Action;
    match action {
        Action::Overlay => toggle_overlay(app),
        Action::Panel => show_panel(app),
        Action::Record => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let recording = capture::commands::recording_status().await
                    .is_ok_and(|s| s.state == "recording");
                let result = if recording {
                    capture::commands::recording_stop().await
                } else {
                    capture::commands::recording_start(app.clone()).await
                };
                if let Err(e) = result { let _ = app.emit("weakia://error", e); }
            });
        }
        Action::Screenshot => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = commands::screenshot_take().await {
                    let _ = app.emit("weakia://error", e);
                }
            });
        }
    }
}

fn main() {
    let pages = capture::pages::arg();
    let mut s = settings::load();
    if pages.is_some() {
        s.overlay.enabled = false;
    } else if s.general.always_admin && !admin::is_elevated() {
        admin::relaunch_elevated();
    }
    let hub = Arc::new(sensors::SensorHub::start(s.overlay.interval_ms));

    let app = commands::register(tauri::Builder::default())
        .setup(move |app| {
            let source = hub.clone();
            app.manage(OverlayHandle::start(move || source.snapshot(), s.clone()));
            app.manage(hub.clone());

            let open = MenuItem::with_id(app, "open", "Open weakia", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "Toggle overlay", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &toggle, &quit])?;
            let mut tray = TrayIconBuilder::new().menu(&menu).tooltip("weakia")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show_panel(app),
                    "toggle" => toggle_overlay(app),
                    "quit" => app.exit(0),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            let handle = app.handle().clone();
            hotkeys::init(move |action| on_hotkey(&handle, action));
            if pages.is_none() {
                if let Err(errors) = hotkeys::register(&s.general.hotkeys) {
                    let _ = app.emit("weakia://error", errors.join(", "));
                }
                let f = &s.filters;
                if f.brightness != 0.0 || f.contrast != 1.0 || f.saturation != 1.0 || f.hue != 0.0 || f.warmth != 0.0 {
                    let _ = filters::apply(f);
                }
            }

            let handle = app.handle().clone();
            app.listen_any("weakia://autostart", move |event| {
                if let Err(e) = admin::autostart_set(event.payload() == "true") {
                    let _ = handle.emit("weakia://error", e);
                }
            });

            let (handle, sensors) = (app.handle().clone(), hub.clone());
            std::thread::spawn(move || loop {
                let _ = handle.emit("weakia://snapshot", sensors.snapshot());
                let ms = settings::load().overlay.interval_ms.clamp(250, 5000);
                std::thread::sleep(Duration::from_millis(ms));
            });

            if let Some(w) = app.get_webview_window("main") {
                let hide = s.general.start_minimized && pages.is_none();
                let _ = if hide { w.hide() } else { w.show() };
            }
            if let Some(dir) = pages {
                capture::pages::start(app, dir);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() != "main" { return; }
                if settings::load().general.close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    window.app_handle().exit(0);
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to build weakia");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            filters::reset();
            app.state::<OverlayHandle>().shutdown();
        }
    });
}
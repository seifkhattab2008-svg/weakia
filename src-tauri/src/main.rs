#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod admin;
mod alerts;
mod capture;
mod commands;
mod filters;
mod hotkeys;
mod ingame;
mod overlay;
mod pawnio;
mod sensors;
mod session;
mod settings;

use std::{sync::Arc, time::Duration};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Listener, Manager, RunEvent, WindowEvent, Wry};
use overlay::OverlayHandle;

fn show_panel(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("panel") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn toggle_overlay(app: &AppHandle) {
    match settings::update(|s| s.overlay.enabled = !s.overlay.enabled) {
        Ok(s) => {
            app.state::<OverlayHandle>().apply(&s);
            let _ = app.emit("weakia://settings", ());
        }
        Err(e) => { let _ = app.emit("weakia://error", e); }
    }
}

struct TrayItems { open: MenuItem<Wry>, toggle: MenuItem<Wry>, quit: MenuItem<Wry> }

fn tray_labels(language: &str) -> [&'static str; 3] {
    if language == "ar" {
        ["فتح weakia", "إظهار أو إخفاء الطبقة", "إنهاء"]
    } else {
        ["Open weakia", "Toggle overlay", "Quit"]
    }
}

pub fn relabel_tray(app: &AppHandle, language: &str) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let [open, toggle, quit] = tray_labels(language);
        let _ = items.open.set_text(open);
        let _ = items.toggle.set_text(toggle);
        let _ = items.quit.set_text(quit);
    }
}

fn on_hotkey(app: &AppHandle, action: hotkeys::Action) {
    use hotkeys::Action;
    match action {
        Action::Overlay => toggle_overlay(app),
        Action::Panel => ingame::toggle(app),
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
    admin::wait_for_previous();
    if admin::elevated_instance_running() { return; }
    let pages = capture::pages::arg();
    let mut s = settings::load();
    if pages.is_some() {
        s.overlay.enabled = false;
    } else if s.general.always_admin && !admin::is_elevated() {
        if admin::relaunch_elevated() { return; }
    }
    let hub = Arc::new(sensors::SensorHub::start(s.overlay.interval_ms));

    // Single instance must be the first plugin, so a second copy exits before doing anything else.
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_panel(app)))
        .plugin(tauri_plugin_dialog::init());
    let app = commands::register(builder)
        .setup(move |app| {
            let (source, fps) = (hub.clone(), hub.clone());
            let handle = app.handle().clone();
            app.manage(OverlayHandle::start(
                move || source.snapshot(),
                s.clone(),
                move |visible| fps.set_fps_active(visible),
                move || { let _ = handle.emit("weakia://settings", ()); },
            ));
            app.manage(hub.clone());
            let session = session::start(hub.clone());
            app.manage(alerts::start(app.handle().clone(), hub.clone(), session.clone()));
            app.manage(session);

            let [open_text, toggle_text, quit_text] = tray_labels(&s.general.language);
            let open = MenuItem::with_id(app, "open", open_text, true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", toggle_text, true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", quit_text, true, None::<&str>)?;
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
            app.manage(TrayItems { open, toggle, quit });

            let handle = app.handle().clone();
            hotkeys::init(move |action| on_hotkey(&handle, action));
            if pages.is_none() {
                if let Err(errors) = hotkeys::register(&s.general.hotkeys) {
                    let _ = app.emit("weakia://error", errors.join(", "));
                }
                filters::recover();
                pawnio::resume_setup();
                let f = &s.filters;
                if f.brightness != 0.0 || f.contrast != 1.0 || f.saturation != 1.0 || f.gamma != 1.0 || f.hue != 0.0 || f.warmth != 0.0 {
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
                // Nothing is serialised while every window is hidden or minimised.
                let watching = handle.webview_windows().values()
                    .any(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
                if watching {
                    let _ = handle.emit("weakia://snapshot", sensors.snapshot());
                }
                let ms = settings::load().overlay.interval_ms.clamp(250, 5000);
                std::thread::sleep(Duration::from_millis(ms));
            });

            if let Some(w) = app.get_webview_window("panel") {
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
                if window.label() != "panel" { return; }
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
            capture::commands::stop_now();
            filters::reset();
            app.state::<OverlayHandle>().shutdown();
        }
    });
}
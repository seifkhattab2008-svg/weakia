#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod admin;
mod alerts;
mod capture;
mod commands;
mod filters;
mod hotkeys;
mod ingame;
mod logs;
mod maintenance;
mod overlay;
mod pawnio;
mod sensors;
mod session;
mod settings;
mod system;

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

/// Opens or closes the desktop widget to match the setting. It stays behind other windows.
fn sync_widget(app: &AppHandle, on: bool) {
    match (app.get_webview_window("widget"), on) {
        (None, true) => {
            let _ = tauri::WebviewWindowBuilder::new(app, "widget", tauri::WebviewUrl::App("widget.html".into()))
                .title("weakia")
                .inner_size(220.0, 140.0)
                .position(40.0, 40.0)
                .decorations(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_bottom(true)
                .focused(false)
                .build();
        }
        (Some(window), false) => {
            let _ = window.destroy();
        }
        _ => {}
    }
}

fn set_look(app: &AppHandle, style: String, metrics: Vec<String>) {
    if let Ok(s) = settings::update(|s| (s.overlay.style, s.overlay.metrics) = (style, metrics)) {
        app.state::<OverlayHandle>().apply(&s);
        let _ = app.emit("weakia://settings", ());
    }
}

fn toggle_to(app: &AppHandle, on: bool) {
    if let Ok(s) = settings::update(|s| s.overlay.enabled = on) {
        app.state::<OverlayHandle>().apply(&s);
        let _ = app.emit("weakia://settings", ());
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
        // In kiosk mode the panel hotkey is the way out.
        Action::Panel if settings::load().general.kiosk => {
            if settings::update(|s| s.general.kiosk = false).is_ok() {
                let _ = app.emit("weakia://settings", ());
                show_panel(app);
            }
        }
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
        Action::MicMute => {
            if capture::commands::current().state == "recording" || capture::commands::replay_current().state == "recording" {
                capture::record::toggle_mic_mute();
                // Redraws the badges.
                app.state::<OverlayHandle>().set_recording(capture::commands::current().state == "recording");
            }
        }
        Action::SaveReplay => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = capture::commands::replay_save().await {
                    let _ = app.emit("weakia://error", e);
                }
            });
        }
        Action::Screenshot => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = commands::screenshot_take(app.clone()).await {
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
            if pages.is_none() {
                if let Some(fresh) = maintenance::safe_start() {
                    s = fresh;
                    hub.set_interval(s.overlay.interval_ms);
                }
                app.listen_any("weakia://ready", |_| maintenance::healthy());
                app.listen_any("weakia://alert", |event| {
                    let alert: serde_json::Value = serde_json::from_str(event.payload()).unwrap_or_default();
                    maintenance::notify("alert", alert["message"].as_str().unwrap_or_default());
                });
                app.listen_any("weakia://error", |event| maintenance::log(&format!("error {}", event.payload())));
                maintenance::log("start");
            }
            let (source, fps) = (hub.clone(), hub.clone());
            let handle = app.handle().clone();
            let session = session::start(hub.clone());
            let timer = session.clone();
            let alerts = alerts::start(app.handle().clone(), hub.clone(), session.clone());
            let badge = alerts.clone();
            app.manage(alerts);
            app.manage(OverlayHandle::start(
                move || {
                    let mut snap = source.snapshot();
                    snap.session_s = timer.elapsed_s();
                    timer.fill(&mut snap);
                    snap.alert = badge.recent(snap.ts_ms);
                    snap
                },
                s.clone(),
                move |visible| fps.set_fps_active(visible),
                move || { let _ = handle.emit("weakia://settings", ()); },
            ));
            app.manage(hub.clone());
            let (watched, shower) = (session.clone(), app.handle().clone());
            app.manage(session);
            std::thread::spawn(move || {
                let (mut was, mut shown, mut recording) = (false, false, false);
                let mut exits = watched.exits();
                // The game's profile, and the look it replaced.
                let mut applied: Option<(settings::GameProfile, String, Vec<String>)> = None;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    let running = watched.running();
                    let config = settings::load();
                    sync_widget(&shower, config.general.widget);
                    let now_recording = capture::commands::current().state == "recording";
                    if now_recording != recording {
                        recording = now_recording;
                        maintenance::notify(if recording { "record_start" } else { "record_stop" }, "");
                    }
                    if running != was {
                        was = running;
                        if running && config.general.panel_with_game {
                            // No set_focus, so the game keeps the keyboard where Windows allows it.
                            if let Some(w) = shower.get_webview_window("panel") {
                                let _ = w.unminimize();
                                let _ = w.show();
                            }
                        }
                        let wanted = running && config.session.auto_show && !config.overlay.enabled;
                        if wanted || (!running && shown) {
                            toggle_to(&shower, wanted);
                        }
                        shown = wanted;
                    }
                    // After auto-show, and clearing `shown`, so the two never toggle twice.
                    let now = watched.exits();
                    if now != exits {
                        exits = now;
                        if config.overlay.hide_on_game_exit && settings::load().overlay.enabled {
                            toggle_to(&shower, false);
                            shown = false;
                        }
                    }
                    let game = if running { watched.game() } else { String::new() };
                    capture::naming::set_game(&game);
                    if let Err(e) = filters::set_game(&game) { let _ = shower.emit("weakia://error", e); }
                    let profile = config.profiles.games.iter().find(|p| !game.is_empty() && p.exe == game);
                    if applied.as_ref().is_some_and(|(p, ..)| p.exe != game) {
                        let Some((p, style, metrics)) = applied.take() else { continue };
                        // A look the user changed during the game is kept.
                        if config.overlay.style == p.style && config.overlay.metrics == p.metrics {
                            set_look(&shower, style, metrics);
                        }
                    } else if applied.is_none() {
                        if let Some(p) = profile {
                            applied = Some((p.clone(), config.overlay.style.clone(), config.overlay.metrics.clone()));
                            set_look(&shower, p.style.clone(), p.metrics.clone());
                        }
                    }
                }
            });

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
                logs::begin();
                if let Err(errors) = hotkeys::register(&s.general.hotkeys) {
                    let _ = app.emit("weakia://error", errors.join(", "));
                }
                filters::recover();
                pawnio::resume_setup();
                let handle = app.handle().clone();
                capture::gamepad::start(move |press| on_hotkey(&handle, match press {
                    capture::gamepad::Press::Record => hotkeys::Action::Record,
                    capture::gamepad::Press::Screenshot => hotkeys::Action::Screenshot,
                }));
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    if let Err(e) = capture::commands::sync_replay() { let _ = handle.emit("weakia://error", e); }
                });
                let f = &s.filters;
                if f.brightness != 0.0 || f.contrast != 1.0 || f.saturation != 1.0 || f.gamma != 1.0 || f.hue != 0.0 || f.warmth != 0.0 || f.colorblind != "off" {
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
                let general = settings::load().general;
                if general.kiosk {
                    api.prevent_close();
                } else if general.close_to_tray {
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
            logs::end();
            maintenance::healthy();
            filters::reset();
            app.state::<OverlayHandle>().shutdown();
        }
    });
}
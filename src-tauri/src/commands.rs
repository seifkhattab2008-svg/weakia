use std::{io::Write, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}};
use tauri::{AppHandle, Manager, State};
use crate::{capture, filters, overlay::{self, OverlayHandle}, sensors::{SensorHub, Snapshot}};
use crate::settings::{self, Hotkeys, Settings};

static UNDO: Mutex<Option<Settings>> = Mutex::new(None);
static LAST_SHOT: Mutex<Option<String>> = Mutex::new(None);
type R<T = ()> = Result<T, String>;

/// Import, reset and undo can change the replay switch.
fn resync_replay(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = capture::commands::sync_replay() { let _ = tauri::Emitter::emit(&app, "weakia://error", e); }
    });
}

fn commit(app: &AppHandle, s: &Settings, overlay: &OverlayHandle) -> R {
    let autostart_changed = settings::load().general.start_with_windows != s.general.start_with_windows;
    settings::save(s)?;
    if autostart_changed {
        crate::admin::autostart_set(s.general.start_with_windows)?;
    }
    overlay.apply(s);
    crate::relabel_tray(app, &s.general.language);
    resync_replay(app);
    Ok(())
}


#[tauri::command]
pub async fn get_snapshot(hub: State<'_, Arc<SensorHub>>) -> R<Snapshot> { Ok(hub.snapshot()) }
#[tauri::command]
pub async fn get_device_info(hub: State<'_, Arc<SensorHub>>) -> R<Snapshot> { Ok(hub.snapshot()) }
#[tauri::command]
pub async fn reset_extremes(hub: State<'_, Arc<SensorHub>>) -> R { hub.reset_extremes(); Ok(()) }
#[tauri::command]
pub async fn get_settings() -> R<Settings> { Ok(settings::load()) }

#[tauri::command]
pub async fn set_settings(app: AppHandle, settings: Settings, hub: State<'_, Arc<SensorHub>>, overlay: State<'_, OverlayHandle>) -> R {
    hub.set_interval(settings.overlay.interval_ms);
    commit(&app, &settings, &overlay)
}

#[tauri::command]
pub async fn reset_page(app: AppHandle, page: String, overlay: State<'_, OverlayHandle>) -> R<Settings> {
    if !["overlay", "items", "styles", "recording", "screenshots", "filters", "general"].contains(&page.as_str()) {

        return Err(format!("Unknown page: {page}"));
    }
    let s = settings::update(|s| {
        *UNDO.lock().unwrap() = Some(s.clone());
        let d = Settings::default();
        match page.as_str() {
            "recording" => s.recording = d.recording,
            "screenshots" => s.screenshots = d.screenshots,
            "filters" => s.filters = d.filters,
            "general" => s.general = d.general,
            _ => s.overlay = d.overlay,
        }
    })?;
    if page == "filters" { filters::reset(); }
    if page == "general" { crate::admin::autostart_set(s.general.start_with_windows)?; }
    overlay.apply(&s);
    crate::relabel_tray(&app, &s.general.language);
    resync_replay(&app);

    Ok(s)
}

#[tauri::command]
pub async fn reset_all(app: AppHandle, overlay: State<'_, OverlayHandle>) -> R<Settings> {
    let s = settings::update(|s| {
        *UNDO.lock().unwrap() = Some(s.clone());
        *s = Settings::default();
    })?;
    filters::reset();
    crate::admin::autostart_set(s.general.start_with_windows)?;
    overlay.apply(&s);
    crate::relabel_tray(&app, &s.general.language);
    resync_replay(&app);
    Ok(s)
}

#[tauri::command]

pub async fn undo_page(app: AppHandle, overlay: State<'_, OverlayHandle>) -> R<Settings> {
    let s = UNDO.lock().unwrap().take().ok_or("Nothing to undo.")?;
    commit(&app, &s, &overlay)?;
    Ok(s)
}

/// One capture at a time, so a held button does not pile them up.
static SHOOTING: AtomicBool = AtomicBool::new(false);
/// The settings of the last shot, for "repeat".
static LAST_CONFIG: Mutex<Option<settings::ShotSettings>> = Mutex::new(None);

/// The chosen readings as text. A reading the machine does not give is left out.
fn metric_lines(app: &AppHandle, chosen: &[String]) -> Vec<String> {
    let snap = app.state::<Arc<SensorHub>>().snapshot();
    let index = settings::load().overlay.gpu_index as usize;
    let gpu = snap.gpus.get(index).or_else(|| snap.gpus.first());
    chosen.iter().filter_map(|id| {
        let (label, value, unit) = match id.as_str() {
            "fps" => ("FPS", snap.fps.value, ""),
            "cpu_usage" => ("CPU", snap.cpu.usage.value, "%"),
            "cpu_temp" => ("CPU", snap.cpu.temp.value, " °C"),
            "gpu_usage" => ("GPU", gpu?.usage.value, "%"),
            "gpu_temp" => ("GPU", gpu?.temp.value, " °C"),
            "ram" => ("RAM", snap.ram_used_mb.value, " MB"),
            _ => return None,
        };
        value.map(|v| format!("{label} {v:.0}{unit}"))
    }).collect()
}

/// Waits, captures and saves, all off the UI thread.
async fn shoot(app: AppHandle, cfg: settings::ShotSettings) -> R<String> {
    if SHOOTING.swap(true, Ordering::SeqCst) { return Err("A screenshot is already being taken.".into()); }
    let result = tauri::async_runtime::spawn_blocking(move || {
        capture::countdown::wait(&app, cfg.delay_s, cfg.countdown);
        let lines = if cfg.burn_metrics { metric_lines(&app, &cfg.metrics) } else { Vec::new() };
        let path = capture::shot::take(&cfg, &lines)?;
        *LAST_CONFIG.lock().unwrap() = Some(cfg);
        *LAST_SHOT.lock().unwrap() = Some(path.clone());
        Ok(path)
    }).await;
    SHOOTING.store(false, Ordering::SeqCst);
    result.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn screenshot_take(app: AppHandle) -> R<String> {
    shoot(app, settings::load().screenshots).await
}
/// Takes the last shot again: same source, region and options.
#[tauri::command]
pub async fn screenshot_repeat(app: AppHandle) -> R<String> {
    let cfg = LAST_CONFIG.lock().unwrap().clone().unwrap_or_else(|| settings::load().screenshots);
    shoot(app, cfg).await
}
#[tauri::command]
pub async fn screenshot_last() -> R<Option<String>> { Ok(LAST_SHOT.lock().unwrap().clone()) }

#[tauri::command]

pub async fn filters_apply() -> R { filters::apply(&settings::load().filters) }
#[tauri::command]
pub async fn filters_reset() -> R { filters::reset(); Ok(()) }
#[tauri::command]
pub async fn filters_original(original: bool) -> R {
    if original { filters::reset(); Ok(()) } else { filters::apply(&settings::load().filters) }
}
#[tauri::command]
pub async fn filters_available() -> R<bool> { Ok(filters::available()) }

#[tauri::command]
pub async fn filters_displays() -> R<Vec<String>> { Ok(filters::displays()) }

#[tauri::command]
pub async fn hotkeys_set(hotkeys: Hotkeys) -> R {
    // Save first, so a failed write leaves the registrations untouched.
    let mut before = None;
    settings::update(|s| before = Some(std::mem::replace(&mut s.general.hotkeys, hotkeys.clone())))?;
    if let Err((errors, in_force)) = crate::hotkeys::change(&hotkeys) {

        // The settings may already have held the new set (import, reset, undo),
        // so prefer the set that is actually registered.
        if let Some(old) = in_force.or(before) {
            settings::update(|s| s.general.hotkeys = old)?;
        }
        return Err(errors.join(", "));
    }
    Ok(())
}

#[tauri::command]
pub async fn admin_status() -> R<serde_json::Value> {
    Ok(serde_json::json!({ "elevated": crate::admin::is_elevated(), "autostart": crate::admin::autostart_get() }))
}
#[tauri::command]
pub async fn admin_relaunch(app: AppHandle) -> R {

    if !crate::admin::relaunch_elevated() {
        return Err("Administrator restart was cancelled or failed.".into());
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn app_quit(app: AppHandle, overlay: State<'_, OverlayHandle>) -> R {
    filters::reset();
    overlay.shutdown();
    app.exit(0);
    Ok(())
}

#[tauri::command]

pub async fn panel_show(app: AppHandle) -> R {
    let w = app.get_webview_window("panel").ok_or("No panel window.")?;
    w.show().and_then(|_| w.set_focus()).map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn panel_hide(app: AppHandle) -> R {
    app.get_webview_window("panel").ok_or("No panel window.")?.hide().map_err(|e| e.to_string())
}

/// Compact or normal size of the main window.
#[tauri::command]
pub async fn panel_shape(app: AppHandle, mini: bool) -> R {
    let w = app.get_webview_window("panel").ok_or("No panel window.")?;
    let (min, size) = if mini { ((360.0, 420.0), (460.0, 640.0)) } else { ((940.0, 620.0), (1180.0, 760.0)) };
    w.unmaximize()
        .and_then(|_| w.set_min_size(Some(tauri::LogicalSize::new(min.0, min.1))))
        .and_then(|_| w.set_size(tauri::LogicalSize::new(size.0, size.1)))
        .map_err(|e| e.to_string())
}

/// Native folder picker. Returns None if it was cancelled.
#[tauri::command]
pub async fn pick_folder(app: AppHandle, start: String) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let mut dialog = app.dialog().file();
    if let Some(window) = app.get_webview_window("panel") {
        dialog = dialog.set_parent(&window);
    }
    if !start.is_empty() {
        dialog = dialog.set_directory(start);
    }
    Ok(dialog.blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

/// Settings changed in the in-game panel: the main window is told to reload them.
#[tauri::command]
pub async fn ingame_save(app: AppHandle, settings: Settings, hub: State<'_, Arc<SensorHub>>, overlay: State<'_, OverlayHandle>) -> R {
    hub.set_interval(settings.overlay.interval_ms);
    commit(&app, &settings, &overlay)?;
    let _ = tauri::Emitter::emit(&app, "weakia://settings", ());
    Ok(())
}

#[tauri::command]
pub async fn ingame_close(app: AppHandle) -> R {
    crate::ingame::close(&app);
    Ok(())
}

/// Closes the in-game panel first, so it is not in the picture.
#[tauri::command]
pub async fn ingame_screenshot(app: AppHandle) -> R {
    crate::ingame::close(&app);
    std::thread::sleep(std::time::Duration::from_millis(400));
    screenshot_take(app).await.map(|_| ())
}

#[tauri::command]
pub async fn ingame_open_main(app: AppHandle) -> R {
    crate::ingame::close(&app);
    crate::show_panel(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_folder(path: String) -> R {
    if !std::path::Path::new(&path).is_dir() { return Err("Folder not found.".into()); }
    std::process::Command::new("explorer").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]

pub async fn copy_to_clipboard(text: String) -> R {
    let mut child = std::process::Command::new("clip")
        .stdin(std::process::Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    child.stdin.take().ok_or("No clipboard pipe.")?.write_all(&bytes).map_err(|e| e.to_string())?;
    child.wait().map(|_| ()).map_err(|e| e.to_string())
}

pub fn register(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    use capture::commands as rec;
    use overlay::commands as hud;
    builder.invoke_handler(tauri::generate_handler![
        crate::alerts::get_alerts, crate::logs::get_logs, crate::logs::speed_test, crate::session::get_session, crate::session::get_history, crate::session::export_report, crate::session::save_card, crate::session::clear_history, crate::session::session_start, crate::session::session_stop,
        get_snapshot, get_device_info, get_settings, set_settings, reset_page, reset_all, undo_page,
        screenshot_take, screenshot_repeat, screenshot_last, filters_apply, filters_reset, filters_original, filters_available, filters_displays,
        crate::system::startup_list, crate::system::startup_set, crate::system::process_list, crate::system::process_end,
        crate::system::process_boost, crate::system::dns_flush, crate::system::ping_sample, crate::system::hwinfo_read,
        hotkeys_set, admin_status, admin_relaunch, app_quit, panel_show, panel_hide, panel_shape, open_folder, copy_to_clipboard,
        hud::get_styles, hud::preview_style, hud::overlay_set_enabled, hud::overlay_set_style,

        hud::overlay_set_options, hud::overlay_move, hud::overlay_lock, hud::suggest_style,
        rec::recording_start, rec::recording_stop, rec::recording_status, rec::recording_recheck,
        rec::replay_set, rec::replay_status, rec::replay_save, rec::encoder_list, rec::macro_run,
        capture::library::library_trim,
        capture::gallery::shot_list, capture::gallery::shot_thumbnail, capture::gallery::shot_data,
        capture::gallery::shot_save_copy, capture::gallery::shot_text, capture::gallery::shot_full_path,
        capture::gallery::shot_upload,
        rec::open_recordings_folder, capture::sources::capture_sources,
        capture::library::library_list, capture::library::library_thumbnail, capture::library::library_play,
        capture::library::library_rename, capture::library::library_delete, pick_folder, ingame_save, ingame_close, ingame_screenshot, ingame_open_main, reset_extremes,
        crate::maintenance::run_log, crate::maintenance::safe_notice, crate::maintenance::update_check, crate::maintenance::open_release,
        crate::pawnio::cpu_temp_status, crate::pawnio::cpu_temp_setup
    ])
}

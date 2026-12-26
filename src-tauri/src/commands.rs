use std::{io::Write, sync::{Arc, Mutex}};
use tauri::{AppHandle, Manager, State};
use crate::{capture, filters, overlay::{self, OverlayHandle}, sensors::{SensorHub, Snapshot}};
use crate::settings::{self, Hotkeys, Settings};

static UNDO: Mutex<Option<Settings>> = Mutex::new(None);
static LAST_SHOT: Mutex<Option<String>> = Mutex::new(None);
type R<T = ()> = Result<T, String>;

fn commit(app: &AppHandle, s: &Settings, overlay: &OverlayHandle) -> R {
    settings::save(s)?;
    overlay.apply(s);
    crate::relabel_tray(app, &s.general.language);
    Ok(())
}


#[tauri::command]
pub async fn get_snapshot(hub: State<'_, Arc<SensorHub>>) -> R<Snapshot> { Ok(hub.snapshot()) }
#[tauri::command]
pub async fn get_device_info(hub: State<'_, Arc<SensorHub>>) -> R<Snapshot> { Ok(hub.snapshot()) }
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
    overlay.apply(&s);
    crate::relabel_tray(&app, &s.general.language);

    Ok(s)
}

#[tauri::command]
pub async fn reset_all(app: AppHandle, overlay: State<'_, OverlayHandle>) -> R<Settings> {
    let s = settings::update(|s| {
        *UNDO.lock().unwrap() = Some(s.clone());
        *s = Settings::default();
    })?;
    filters::reset();
    overlay.apply(&s);
    crate::relabel_tray(&app, &s.general.language);
    Ok(s)
}

#[tauri::command]

pub async fn undo_page(app: AppHandle, overlay: State<'_, OverlayHandle>) -> R<Settings> {
    let s = UNDO.lock().unwrap().take().ok_or("Nothing to undo.")?;
    commit(&app, &s, &overlay)?;
    Ok(s)
}

#[tauri::command]
pub async fn screenshot_take() -> R<String> {
    let path = capture::shot::take(&settings::load().screenshots)?;
    *LAST_SHOT.lock().unwrap() = Some(path.clone());
    Ok(path)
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
        get_snapshot, get_device_info, get_settings, set_settings, reset_page, reset_all, undo_page,
        screenshot_take, screenshot_last, filters_apply, filters_reset, filters_original, filters_available,
        hotkeys_set, admin_status, admin_relaunch, app_quit, panel_show, panel_hide, open_folder, copy_to_clipboard,
        hud::get_styles, hud::preview_style, hud::overlay_set_enabled, hud::overlay_set_style,

        hud::overlay_set_options, hud::overlay_move, hud::overlay_lock,
        rec::recording_start, rec::recording_stop, rec::recording_status, rec::recording_recheck,
        rec::open_recordings_folder
    ])
}

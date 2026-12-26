use crate::overlay::{styles, OverlayHandle};
use crate::sensors::{SensorHub, Snapshot};
use crate::settings::{self, Hotkeys, OverlaySettings, Settings};
use crate::{admin, hotkeys};
use parking_lot::Mutex;
use serde_json::{json, Value};
use tauri::{AppHandle, State};

pub struct AppState {
    pub hub: SensorHub,
    pub overlay: OverlayHandle,
    pub settings: Mutex<Settings>,
}

type Cmd<T> = Result<T, String>;
const LATER: &str = "not implemented in this phase";

/// Saves and applies a change while the caller holds the settings lock.
pub fn commit(state: &AppState, current: &mut Settings, next: Settings) -> Cmd<Settings> {
    if next.general.start_with_windows != current.general.start_with_windows {
        admin::autostart_set(next.general.start_with_windows)?;
    }
    settings::save(&next)?;
    settings::remember(current, &next);
    state.overlay.apply(&next);
    state.hub.set_interval(next.overlay.interval_ms);
    *current = next.clone();
    Ok(next)
}

fn update(state: &AppState, f: impl FnOnce(&mut Settings)) -> Cmd<Settings> {
    let mut current = state.settings.lock();
    let mut next = current.clone();
    f(&mut next);
    commit(state, &mut current, next)
}

#[tauri::command]
pub async fn get_snapshot(state: State<'_, AppState>) -> Cmd<Snapshot> {
    Ok(state.hub.snapshot())
}

#[tauri::command]
pub async fn get_device_info(state: State<'_, AppState>) -> Cmd<Value> {
    let s = state.hub.snapshot();
    let extras = state.hub.extras();
    Ok(json!({
        "cpu": { "name": s.cpu.name, "cores": s.cpu.cores, "threads": s.cpu.threads, "arch": extras.arch, "base_mhz": extras.base_mhz },
        "gpus": s.gpus, "ram_total_mb": s.ram_total_mb, "disks": s.disks,
        "nets": s.nets, "battery": s.battery, "extras": extras, "elevated": admin::is_elevated()
    }))
}

#[tauri::command]
pub async fn reset_extremes(state: State<'_, AppState>) -> Cmd<()> {
    state.hub.reset_extremes();
    Ok(())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Cmd<Settings> {
    Ok(state.settings.lock().clone())
}

#[tauri::command]
pub async fn set_settings(state: State<'_, AppState>, settings: Settings) -> Cmd<Settings> {
    update(&state, |s| *s = settings)
}

#[tauri::command]
pub async fn reset_page(state: State<'_, AppState>, page: String) -> Cmd<Settings> {
    let mut current = state.settings.lock();
    let next = settings::reset_page(&current, &page)?;
    commit(&state, &mut current, next)
}

#[tauri::command]
pub async fn reset_all(state: State<'_, AppState>) -> Cmd<Settings> {
    let mut current = state.settings.lock();
    let next = settings::reset_all(&current);
    commit(&state, &mut current, next)
}

#[tauri::command]
pub async fn undo_page(state: State<'_, AppState>, page: String) -> Cmd<Settings> {
    let mut current = state.settings.lock();
    let next = settings::undo_page(&current, &page)?;
    commit(&state, &mut current, next)
}

#[tauri::command]
pub async fn get_styles() -> Cmd<Vec<styles::StyleMeta>> {
    Ok(styles::all_styles())
}

#[tauri::command]
pub async fn preview_style() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn overlay_set_enabled(state: State<'_, AppState>, enabled: bool) -> Cmd<()> {
    update(&state, |s| s.overlay.enabled = enabled).map(|_| ())
}

#[tauri::command]
pub async fn overlay_set_style(state: State<'_, AppState>, style: String) -> Cmd<()> {
    if !styles::all_styles().iter().any(|s| s.id == style) {
        return Err(format!("unknown style: {style}"));
    }
    update(&state, |s| s.overlay.style = style).map(|_| ())
}

#[tauri::command]
pub async fn overlay_set_options(state: State<'_, AppState>, options: OverlaySettings) -> Cmd<()> {
    update(&state, |s| s.overlay = options).map(|_| ())
}

#[tauri::command]
pub async fn overlay_move(state: State<'_, AppState>, x: i32, y: i32) -> Cmd<()> {
    update(&state, |s| {
        s.overlay.position = "custom".into();
        s.overlay.custom_x = x;
        s.overlay.custom_y = y;
    })
    .map(|_| ())
}

#[tauri::command]
pub async fn overlay_lock(state: State<'_, AppState>, locked: bool) -> Cmd<()> {
    update(&state, |s| s.overlay.locked = locked).map(|_| ())
}

#[tauri::command]
pub async fn recording_start() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn recording_stop() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn recording_status() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn screenshot_take() -> Cmd<String> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn filters_apply() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn filters_reset() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn filters_original() -> Cmd<()> {
    Err(LATER.into())
}

#[tauri::command]
pub async fn hotkeys_set(state: State<'_, AppState>, hotkeys: Hotkeys) -> Cmd<()> {
    let previous = state.settings.lock().general.hotkeys.clone();
    if let Err(failed) = hotkeys::register(&hotkeys) {
        let _ = hotkeys::register(&previous);
        return Err(format!("could not register: {}", failed.join(", ")));
    }
    update(&state, |s| s.general.hotkeys = hotkeys).map(|_| ())
}

#[tauri::command]
pub async fn admin_status() -> Cmd<bool> {
    Ok(admin::is_elevated())
}

#[tauri::command]
pub async fn admin_relaunch(app: AppHandle) -> Cmd<()> {
    if !admin::relaunch_elevated() {
        return Err("elevation was cancelled".into());
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn app_quit(app: AppHandle) -> Cmd<()> {
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn panel_show(app: AppHandle) -> Cmd<()> {
    crate::show_panel(&app);
    Ok(())
}

#[tauri::command]
pub async fn panel_hide(app: AppHandle) -> Cmd<()> {
    crate::hide_panel(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_folder(path: String) -> Cmd<()> {
    if !std::path::Path::new(&path).is_dir() {
        return Err("folder not found".into());
    }
    std::process::Command::new("explorer").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn copy_to_clipboard() -> Cmd<()> {
    Err(LATER.into())
}
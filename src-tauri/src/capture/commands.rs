use std::sync::Mutex;
use tauri::{Emitter, Manager};
use super::record::{Recorder, RecordingStatus};
use crate::overlay::OverlayHandle;

static REC: Mutex<Option<Recorder>> = Mutex::new(None);

fn current() -> RecordingStatus {
    REC.lock().unwrap().as_ref().map(|r| r.status())
        .unwrap_or_else(|| RecordingStatus { state: "idle".into(), ..Default::default() })
}

#[tauri::command]
pub async fn recording_start(app: tauri::AppHandle) -> Result<(), String> {
    {
        let mut rec = REC.lock().unwrap();
        if rec.as_ref().is_some_and(|r| r.status().state == "recording") {
            return Err("Already recording.".into());
        }
        *rec = Some(Recorder::start(&crate::settings::load().recording)?);
    }
    app.state::<OverlayHandle>().set_recording(true);
    std::thread::spawn(move || {
        loop {
            let status = current();
            let _ = app.emit("weakia://recording", &status);
            if status.state != "recording" { break; }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        app.state::<OverlayHandle>().set_recording(false);
    });
    Ok(())
}

#[tauri::command]
pub async fn recording_stop() -> Result<(), String> {
    if let Some(r) = REC.lock().unwrap().as_mut() { r.stop(); }
    Ok(())
}

#[tauri::command]
pub async fn recording_status() -> Result<RecordingStatus, String> { Ok(current()) }

#[tauri::command]
pub async fn recording_recheck() -> Result<String, String> {
    super::igpu::recheck().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_recordings_folder() -> Result<(), String> {
    let mut dir = serde_json::to_value(crate::settings::load().recording).map_err(|e| e.to_string())?
        ["folder"].as_str().unwrap_or("").to_string();
    if dir.is_empty() {
        dir = format!("{}\\Videos\\weakia", std::env::var("USERPROFILE").map_err(|e| e.to_string())?);
    }
    std::process::Command::new("explorer").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}
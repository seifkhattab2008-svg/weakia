use std::sync::Mutex;
use std::time::Duration;
use tauri::{Emitter, Manager};
use super::record::{Recorder, RecordingStatus};
use crate::overlay::OverlayHandle;

static REC: Mutex<Option<Recorder>> = Mutex::new(None);
/// The instant replay buffer, independent of an ordinary recording.
static REPLAY: Mutex<Option<Recorder>> = Mutex::new(None);

fn lock(slot: &'static Mutex<Option<Recorder>>) -> std::sync::MutexGuard<'static, Option<Recorder>> {
    slot.lock().unwrap_or_else(|e| e.into_inner())
}

fn idle() -> RecordingStatus { RecordingStatus { state: "idle".into(), ..Default::default() } }

pub(crate) fn current() -> RecordingStatus {
    lock(&REC).as_ref().map(|r| r.status()).unwrap_or_else(idle)
}

pub(crate) fn replay_current() -> RecordingStatus {
    lock(&REPLAY).as_ref().map(|r| r.status()).unwrap_or_else(idle)
}

/// Stops everything and waits until the files are finalised. Safe to call during exit.
pub fn stop_now() {
    for slot in [&REC, &REPLAY] {
        if let Some(r) = lock(slot).as_ref() { r.signal_stop(); }
    }
    // The lock is not held while waiting, so status requests still get answers.
    for slot in [&REC, &REPLAY] {
        while lock(slot).as_ref().is_some_and(|r| !r.finished()) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn start_blocking(app: tauri::AppHandle) -> Result<(), String> {
    {
        let mut rec = lock(&REC);
        if rec.as_ref().is_some_and(|r| r.status().state != "idle") {
            return Err("Already recording.".into());
        }
        *rec = Some(Recorder::start(&crate::settings::load().recording)?);
    }
    app.state::<OverlayHandle>().set_recording(true);
    std::thread::spawn(move || {
        loop {
            let status = current();
            let _ = app.emit("weakia://recording", &status);
            if status.state == "idle" { break; }
            app.state::<OverlayHandle>().set_recording(status.state == "recording");
            std::thread::sleep(Duration::from_millis(500));
        }
        app.state::<OverlayHandle>().set_recording(false);
    });
    Ok(())
}

#[tauri::command]
pub async fn recording_start(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || start_blocking(app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn recording_stop() -> Result<(), String> {
    if let Some(r) = lock(&REC).as_ref() { r.signal_stop(); }
    // Returns once the file is written, without holding the lock while waiting.
    tauri::async_runtime::spawn_blocking(|| {
        while lock(&REC).as_ref().is_some_and(|r| !r.finished()) { std::thread::sleep(Duration::from_millis(20)); }
    }).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn recording_status() -> Result<RecordingStatus, String> { Ok(current()) }

/// Starts or stops the replay buffer to match the setting.
pub fn sync_replay() -> Result<(), String> {
    let s = crate::settings::load().recording;
    let mut replay = lock(&REPLAY);
    let running = replay.as_ref().is_some_and(|r| !r.finished());
    if !s.replay {
        if let Some(r) = replay.as_ref() { r.signal_stop(); }
    } else if !running {
        *replay = Some(Recorder::replay(&s)?);
    }
    Ok(())
}

/// Turns the replay buffer on or off and remembers the choice. Turning it on
/// again restarts it, so changed settings take effect.
#[tauri::command]
pub async fn replay_set(on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::settings::update(|s| s.recording.replay = on)?;
        if let Some(r) = lock(&REPLAY).take() {
            r.signal_stop();
            while !r.finished() { std::thread::sleep(Duration::from_millis(20)); }
        }
        sync_replay().inspect_err(|_| { let _ = crate::settings::update(|s| s.recording.replay = false); })
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn replay_status() -> Result<RecordingStatus, String> { Ok(replay_current()) }

/// Saves the buffered seconds and returns the new file's path.
#[tauri::command]
pub async fn replay_save() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let reply = lock(&REPLAY).as_ref().filter(|r| !r.finished())
            .ok_or("Instant replay is not running.")?.save_replay()?;
        reply.recv().map_err(|_| "Instant replay is not running.".to_string())?
    }).await.map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
pub struct Encoders { gpus: Vec<String>, cpu: String }

#[tauri::command]
pub async fn encoder_list(hub: tauri::State<'_, std::sync::Arc<crate::sensors::SensorHub>>) -> Result<Encoders, String> {
    Ok(Encoders { gpus: super::igpu::adapter_names(), cpu: hub.snapshot().cpu.name.clone() })
}

/// Sends one saved macro to the game. Called from the in-game panel, which closes first.
#[tauri::command]
pub async fn macro_run(app: tauri::AppHandle, index: usize) -> Result<(), String> {
    let keys = crate::settings::load().recording.macros.get(index).map(|m| m.keys.clone())
        .ok_or("The macro no longer exists.")?;
    crate::ingame::close(&app);
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(300));
        super::macros::send(&keys)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn recording_recheck() -> Result<String, String> {
    super::igpu::recheck().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_recordings_folder() -> Result<(), String> {
    let dir = super::library::folder()?;
    let _ = std::fs::create_dir_all(&dir);
    std::process::Command::new("explorer").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

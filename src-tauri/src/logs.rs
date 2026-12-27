//! Crash log, throttling log and the on-demand network speed test.

use crate::sensors::SensorHub;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::System::SystemInformation::GetTickCount64;

#[derive(Clone, Serialize, Deserialize)]
pub struct Crash {
    pub ts_ms: u64,
    pub name: String,
    /// Exit code of a game; `None` when weakia itself did not close cleanly.
    pub code: Option<u32>,
}

#[derive(Clone, Serialize)]
pub struct Throttle {
    pub ts_ms: u64,
    pub part: &'static str,
    pub reason: &'static str,
    pub clock_mhz: Option<f64>,
}

static THROTTLES: Mutex<VecDeque<Throttle>> = Mutex::new(VecDeque::new());
static CRASHES: Mutex<()> = Mutex::new(());
/// Cached, so the sensor thread does not read the file on every tick.
static COUNT: AtomicUsize = AtomicUsize::new(0);
static SPEED: Mutex<(Option<f64>, Option<f64>)> = Mutex::new((None, None));
static TESTING: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join(name)
}

fn crashes() -> Vec<Crash> {
    std::fs::read(file("crashes.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(list: &[Crash]) {
    let path = file("crashes.json");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_vec(list) {
        let _ = std::fs::write(path, text);
    }
    COUNT.store(list.len(), Ordering::Relaxed);
}

pub fn crashed(name: String, code: Option<u32>) {
    let _guard = CRASHES.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = crashes();
    list.insert(0, Crash { ts_ms: now_ms(), name, code });
    list.truncate(50);
    save(&list);
}

pub fn crash_count() -> usize {
    COUNT.load(Ordering::Relaxed)
}

/// Call once at start. A marker left from before means weakia did not exit normally,
/// unless Windows has restarted since, which also ends programs without notice.
pub fn begin() {
    COUNT.store(crashes().len(), Ordering::Relaxed);
    let marker = file("running");
    let booted = now_ms().saturating_sub(unsafe { GetTickCount64() });
    let started = std::fs::read_to_string(&marker).ok().and_then(|t| t.parse::<u64>().ok());
    if started.is_some_and(|t| t > booted) {
        crashed("weakia".into(), None);
    }
    if let Some(dir) = marker.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(marker, now_ms().to_string());
}

pub fn end() {
    let _ = std::fs::remove_file(file("running"));
}

pub fn throttled(ts_ms: u64, part: &'static str, reason: &'static str, clock_mhz: Option<f64>) {
    let mut list = THROTTLES.lock().unwrap_or_else(|e| e.into_inner());
    list.push_front(Throttle { ts_ms, part, reason, clock_mhz });
    list.truncate(100);
}

/// Download and upload of the last test, in megabits per second.
pub fn speed() -> (Option<f64>, Option<f64>) {
    *SPEED.lock().unwrap_or_else(|e| e.into_inner())
}

/// One transfer with the curl.exe that ships with Windows. `what` is speed_download or speed_upload.
fn curl(args: &[&str], what: &str) -> Option<f64> {
    let root = std::env::var_os("SystemRoot")?;
    let out = Command::new(PathBuf::from(root).join("System32").join("curl.exe"))
        .args(["-s", "-o", "NUL", "--max-time", "30", "-w", &format!("%{{http_code}} %{{{what}}}")])
        .args(args)
        .creation_flags(0x0800_0000) // no console window
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (code, rate) = text.trim().split_once(' ')?;
    // A timeout on a slow line still leaves a valid rate.
    let rate: f64 = rate.parse().ok()?;
    (code == "200" && rate > 0.0).then(|| rate * 8.0 / 1e6)
}

/// Runs only when asked. Downloads 25 MB from and uploads 10 MB to speed.cloudflare.com
/// over a single connection, so fast lines read lower than multi-connection tests.
#[tauri::command]
pub async fn speed_test() -> Result<(f64, Option<f64>), String> {
    if TESTING.swap(true, Ordering::SeqCst) {
        return Err("A speed test is already running.".into());
    }
    let result = tauri::async_runtime::spawn_blocking(|| {
        let down = curl(&["https://speed.cloudflare.com/__down?bytes=25000000"], "speed_download")
            .ok_or("The speed test failed.")?;
        let path = std::env::temp_dir().join("weakia-upload.bin");
        let up = std::fs::write(&path, vec![0u8; 10_000_000]).ok().and_then(|_| {
            let data = format!("@{}", path.display());
            curl(&["--data-binary", &data, "https://speed.cloudflare.com/__up"], "speed_upload")
        });
        let _ = std::fs::remove_file(path);
        *SPEED.lock().unwrap_or_else(|e| e.into_inner()) = (Some(down), up);
        Ok((down, up))
    })
    .await;
    TESTING.store(false, Ordering::SeqCst);
    result.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct Logs {
    crashes: Vec<Crash>,
    throttles: Vec<Throttle>,
    top_ram: Vec<(String, f64)>,
    top_cpu: Vec<(String, f64)>,
}

#[tauri::command]
pub async fn get_logs(hub: tauri::State<'_, Arc<SensorHub>>) -> Result<Logs, String> {
    let snap = hub.snapshot();
    Ok(Logs {
        crashes: crashes(),
        throttles: THROTTLES.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect(),
        top_ram: snap.top_ram,
        top_cpu: snap.top_cpu,
    })
}

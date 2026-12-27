use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

macro_rules! section {
    ($name:ident { $($(#[$m:meta])* $f:ident : $t:ty = $d:expr),* $(,)? }) => {
        #[derive(Clone, Debug, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name { $($(#[$m])* pub $f: $t),* }
        impl Default for $name {
            fn default() -> Self { Self { $($f: $d),* } }
        }
    };
}

section!(OverlaySettings {
    enabled: bool = true, style: String = "nvidia".into(),
    metrics: Vec<String> = ["fps", "cpu_usage", "gpu_usage", "gpu_temp"].map(String::from).to_vec(),
    show_units: bool = true, show_labels: bool = true, show_cpu_name: bool = false,
    font_family: String = "Segoe UI".into(), font_size: u32 = 16, font_weight: u32 = 400, crisp: bool = false,
    ui_scale: f64 = 1.0, accent: String = "#A855F7".into(), plate_opacity: f64 = 0.7, gpu_index: u32 = 0,
    position: String = "top-left".into(), monitor: u32 = 0, custom_x: i32 = 0, custom_y: i32 = 0,
    locked: bool = true, interval_ms: u64 = 1000,
    // Used when position is "percent": 0 = left or top, 100 = right or bottom.
    pos_x: f64 = 100.0, pos_y: f64 = 0.0, text_color: String = "#FFFFFF".into(),
    record_indicator: String = "bottom-right".into(), mic_indicator: String = "bottom-right".into(),
});

section!(RecordingSettings {
    resolution: String = "source".into(), custom_width: u32 = 1920, custom_height: u32 = 1080,
    fps: u32 = 60, bitrate_mbps: f64 = 20.0, quality: String = "high".into(), codec: String = "h264".into(),
    container: String = "mp4".into(), system_audio: bool = false, mic: bool = false,
    target: String = "monitor".into(), folder: String = String::new(),
    filename: String = "weakia_{ts}".into(), hide_overlay: bool = false, use_igpu: bool = false,
});

section!(ShotSettings {
    format: String = "png".into(), folder: String = String::new(),
    filename: String = "shot_{ts}".into(), delay_s: u64 = 0,
});

section!(FilterSettings {
    brightness: f32 = 0.0, contrast: f32 = 1.0, saturation: f32 = 1.0,
    gamma: f32 = 1.0, hue: f32 = 0.0, warmth: f32 = 0.0,
});

section!(Hotkeys {
    #[serde(alias = "toggle_overlay")]
    overlay: String = "Ctrl+Shift+KeyO".into(),
    #[serde(alias = "open_panel")]
    panel: String = "Ctrl+Shift+KeyW".into(),
    record: String = "Ctrl+Shift+KeyR".into(),
    screenshot: String = "Ctrl+Shift+KeyS".into(),
});

section!(GeneralSettings {
    language: String = "en".into(), start_with_windows: bool = false, start_minimized: bool = false,
    always_admin: bool = false, close_to_tray: bool = true, hotkeys: Hotkeys = Hotkeys::default(),
});

section!(SessionSettings {
    auto_detect: bool = false, window_s: u32 = 60,
});

section!(PerformanceUiSettings {
    session_open: bool = true, frames_open: bool = true, reports_open: bool = false, alerts_open: bool = true,
});

section!(AlertSettings {
    cooldown_s: u64 = 60,
    cpu_temp_on: bool = false, cpu_temp_limit: f64 = 90.0,
    gpu_temp_on: bool = false, gpu_temp_limit: f64 = 85.0,
    disk_temp_on: bool = false, disk_temp_limit: f64 = 65.0,
    fps_on: bool = false, fps_floor: f64 = 30.0, fps_seconds: u64 = 5,
    ping_on: bool = false, ping_limit: f64 = 100.0,
});

section!(Settings {
    alerts: AlertSettings = Default::default(),
    performance_ui: PerformanceUiSettings = Default::default(),
    session: SessionSettings = Default::default(),
    overlay: OverlaySettings = Default::default(), recording: RecordingSettings = Default::default(),
    screenshots: ShotSettings = Default::default(), filters: FilterSettings = Default::default(),
    general: GeneralSettings = Default::default(),
});

fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join("settings.json")
}

/// Held across every read, write and load-modify-save.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> { LOCK.lock().unwrap_or_else(|e| e.into_inner()) }

/// A missing file gives defaults. An unparseable one is moved to settings.json.bak first.
fn read() -> Result<Settings, String> {
    let p = path();
    let bytes = match std::fs::read(&p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e.to_string()),
    };
    let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    match serde_json::from_slice(json) {
        Ok(s) => Ok(s),
        Err(_) => {
            std::fs::rename(&p, p.with_extension("json.bak")).map_err(|e| e.to_string())?;
            Ok(Settings::default())
        }
    }
}

fn write(s: &Settings) -> Result<(), String> {
    let p = path();
    if let Some(dir) = p.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("json.tmp");
    let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes()).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(tmp, p).map_err(|e| e.to_string())
}

pub fn load() -> Settings {
    let _guard = lock();
    read().unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<(), String> {
    let _guard = lock();
    write(s)
}

pub fn update(change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    let _guard = lock();
    let mut s = read()?;
    change(&mut s);
    write(&s)?;
    Ok(s)
}
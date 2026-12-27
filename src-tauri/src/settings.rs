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
    // Metric id to the label the user gave it.
    names: std::collections::BTreeMap<String, String> = Default::default(),
    show_units: bool = true, show_labels: bool = true, show_cpu_name: bool = false,
    font_family: String = "Segoe UI".into(), font_size: u32 = 16, font_weight: u32 = 400, crisp: bool = false,
    ui_scale: f64 = 1.0, accent: String = "#A855F7".into(), plate_opacity: f64 = 0.7, gpu_index: u32 = 0,
    position: String = "top-left".into(), monitor: u32 = 0, custom_x: i32 = 0, custom_y: i32 = 0,
    locked: bool = true, interval_ms: u64 = 1000,
    // Used when position is "percent": 0 = left or top, 100 = right or bottom.
    pos_x: f64 = 100.0, pos_y: f64 = 0.0, text_color: String = "#FFFFFF".into(),
    record_indicator: String = "bottom-right".into(), mic_indicator: String = "bottom-right".into(),
    // Phase 4B. Every default keeps the previous look and behaviour.
    color_values: bool = false,
    // Metric id to [amber, red]. A missing entry uses the default (alert limits where they exist).
    limits: std::collections::BTreeMap<String, [f64; 2]> = Default::default(),
    metric_icons: bool = false, hide_record_indicator: bool = false, dim_plate: bool = false,
    // Pixels at 100% scale; 0 = no cap.
    max_width: u32 = 0,
    style_hints: bool = false, dismissed_hints: Vec<String> = Vec::new(),
    hide_on_game_exit: bool = false,
    // Monitor of the in-game panel; -1 = the game's monitor.
    panel_monitor: i32 = -1,
    quick_filters: bool = false,
    // Filled by `Settings::overlay_runtime` for drawing; never saved.
    #[serde(skip)] alert_limits: [f64; 3] = [90.0, 85.0, 30.0],
    #[serde(skip)] filter_values: [f32; 3] = [0.0, 1.0, 1.0],
});

section!(RecordingSettings {
    resolution: String = "source".into(), custom_width: u32 = 1920, custom_height: u32 = 1080,
    fps: u32 = 60, bitrate_mbps: f64 = 20.0, quality: String = "high".into(), codec: String = "h264".into(),
    container: String = "mp4".into(), system_audio: bool = false, mic: bool = false,
    target: String = "monitor".into(), monitor: u32 = 0,
    window_exe: String = String::new(), window_title: String = String::new(),
    region_x: u32 = 0, region_y: u32 = 0, region_width: u32 = 0, region_height: u32 = 0,
    stop_after_s: u64 = 0, max_size_mb: u64 = 0, min_free_mb: u64 = 0,
    hide_cursor: bool = false, watermark: bool = false, watermark_text: String = "weakia".into(), folder: String = String::new(),
    filename: String = "weakia_{ts}".into(), hide_overlay: bool = false, use_igpu: bool = false,
    replay: bool = false, replay_seconds: u64 = 30, replay_max_mb: u64 = 1024,
    separate_mic: bool = false, auto_bitrate: bool = false,
    // "gpu" or "cpu"; gpu_adapter -1 keeps the default card (or the iGPU switch).
    encoder: String = "gpu".into(), gpu_adapter: i32 = -1,
    camera: bool = false, camera_size: u32 = 20, camera_position: String = "bottom-left".into(), camera_round: bool = true,
    gamepad: String = "off".into(), macros: Vec<Macro> = Vec::new(),
});

section!(Macro {
    name: String = String::new(), keys: String = String::new(),
});

section!(ShotSettings {
    format: String = "png".into(), folder: String = String::new(),
    filename: String = "shot_{ts}".into(), delay_s: u64 = 0, monitor: u32 = 0,
    target: String = "monitor".into(), window_exe: String = String::new(), window_title: String = String::new(),
    region_x: u32 = 0, region_y: u32 = 0, region_width: u32 = 0, region_height: u32 = 0,
    cursor: bool = true, jpeg_quality: u32 = 90,
    smart_name: bool = false, countdown: bool = false, gamepad: String = "off".into(),
    burn_metrics: bool = false,
    metrics: Vec<String> = ["fps", "cpu_usage", "gpu_usage", "gpu_temp"].map(String::from).to_vec(),
});

section!(FilterSettings {
    brightness: f32 = 0.0, contrast: f32 = 1.0, saturation: f32 = 1.0,
    gamma: f32 = 1.0, hue: f32 = 0.0, warmth: f32 = 0.0,
    colorblind: String = "off".into(), monitor: String = String::new(),
    hide_games: Vec<String> = Vec::new(),
    // Values are brightness, contrast, saturation, gamma, hue, warmth.
    games: std::collections::BTreeMap<String, [f32; 6]> = Default::default(),
    slot_a: Option<[f32; 6]> = None, slot_b: Option<[f32; 6]> = None, on_b: bool = false,
});

section!(Hotkeys {
    #[serde(alias = "toggle_overlay")]
    overlay: String = "Ctrl+Shift+KeyO".into(),
    #[serde(alias = "open_panel")]
    panel: String = "Ctrl+Shift+KeyW".into(),
    record: String = "Ctrl+Shift+KeyR".into(),
    screenshot: String = "Ctrl+Shift+KeyS".into(),
    // Empty: not registered until the user picks a key.
    mic_mute: String = String::new(),
    save_replay: String = String::new(),
});

section!(GeneralSettings {
    language: String = "en".into(), start_with_windows: bool = false, start_minimized: bool = false,
    always_admin: bool = false, widget: bool = false, close_to_tray: bool = true,
    simple_mode: bool = false, developer_mode: bool = false, mini_panel: bool = false,
    panel_with_game: bool = false, panel_theme: String = "dark".into(), panel_accent: String = "#a855f7".into(),
    kiosk: bool = false, panel_gamepad: bool = false, hotkeys: Hotkeys = Hotkeys::default(),
});

section!(SessionSettings {
    auto_detect: bool = false, auto_show: bool = false, window_s: u32 = 60,
    keep_lows: bool = true, retain_sessions: u32 = 20,
});

section!(PerformanceUiSettings {
    session_open: bool = true, frames_open: bool = true, reports_open: bool = false, alerts_open: bool = true, profiles_open: bool = false, metrics_open: bool = true,
});

section!(AlertSettings {
    cooldown_s: u64 = 60,
    cpu_temp_on: bool = false, cpu_temp_limit: f64 = 90.0,
    gpu_temp_on: bool = false, gpu_temp_limit: f64 = 85.0,
    disk_temp_on: bool = false, disk_temp_limit: f64 = 65.0,
    fps_on: bool = false, fps_floor: f64 = 30.0, fps_seconds: u64 = 5,
    ping_on: bool = false, ping_limit: f64 = 100.0,
});

section!(SystemUiSettings {
    diagnostics_open: bool = true, startup_open: bool = false, processes_open: bool = false, hwinfo: bool = false,
});

// The overlay look to use for one game.
section!(GameProfile {
    exe: String = String::new(), style: String = String::new(), metrics: Vec<String> = Vec::new(),
});

section!(ProfileSettings {
    games: Vec<GameProfile> = Vec::new(),
});

section!(MaintenanceSettings {
    notify_record_start: bool = false, notify_record_stop: bool = false, notify_alert: bool = false,
    notify_export: bool = false, notify_fullscreen: bool = false,
    hover_changed: bool = false, safe_mode: bool = false,
});

section!(Settings {
    maintenance: MaintenanceSettings = Default::default(),
    // "section.field" to the time it last changed, in milliseconds. Filled by `write`.
    changed: std::collections::BTreeMap<String, u64> = Default::default(),
    system_ui: SystemUiSettings = Default::default(), profiles: ProfileSettings = Default::default(),
    alerts: AlertSettings = Default::default(),
    performance_ui: PerformanceUiSettings = Default::default(),
    session: SessionSettings = Default::default(),
    overlay: OverlaySettings = Default::default(), recording: RecordingSettings = Default::default(),
    screenshots: ShotSettings = Default::default(), filters: FilterSettings = Default::default(),
    general: GeneralSettings = Default::default(),
});

impl Settings {
    /// The overlay settings plus the values from other sections that drawing needs.
    pub fn overlay_runtime(&self) -> OverlaySettings {
        let mut o = self.overlay.clone();
        o.alert_limits = [self.alerts.cpu_temp_limit, self.alerts.gpu_temp_limit, self.alerts.fps_floor];
        o.filter_values = [self.filters.brightness, self.filters.contrast, self.filters.gamma];
        o
    }
}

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
    let mut s = s.clone();
    stamp(&mut s, &p);
    let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("json.tmp");
    let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes()).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(tmp, p).map_err(|e| e.to_string())
}

/// The file on disk owns the stamps: a page may hold an older copy of the map.
fn stamp(s: &mut Settings, p: &std::path::Path) {
    let Some(old) = std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok()) else { return };
    let (Ok(before), Ok(after)) = (serde_json::to_value(&old), serde_json::to_value(&*s)) else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    s.changed = old.changed;
    let Some(sections) = after.as_object() else { return };
    for (section, fields) in sections.iter().filter(|(k, _)| k.as_str() != "changed") {
        for (field, value) in fields.as_object().into_iter().flatten() {
            if before[section.as_str()][field.as_str()] != *value {
                s.changed.insert(format!("{section}.{field}"), now);
            }
        }
    }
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
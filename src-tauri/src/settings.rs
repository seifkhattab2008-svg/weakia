use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

macro_rules! model {
    ($name:ident { 
(
(field:ident : $ty:ty = $def:expr),* $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name { $(pub $field: $ty),* }
        impl Default for $name {
            fn default() -> Self { Self { 
(
(field: $def),* } }
        }
    };
}

model!(OverlaySettings {
    enabled: bool = true,
    style: String = “line”.into(),
    monitor: u32 = 0,
    position: String = “top-right”.into(),
    custom_x: i32 = 0,
    custom_y: i32 = 0,
    locked: bool = true,
    font_family: String = “Segoe UI”.into(),
    font_size: f32 = 16.0,
    font_weight: u32 = 600,
    crisp: bool = false,
    ui_scale: f32 = 1.0,
    interval_ms: u64 = 1000,
    gpu_index: u32 = 0,
    show_cpu_name: bool = false,
    metrics: Vec<String> = vec![“fps”.into(), “gpu”.into(), “cpu”.into(), “ram”.into()],
    accent: String = “
#A855F7”.into(),
    plate_opacity: f32 = 0.55,
});

model!(RecordingSettings {
    resolution: String = “native”.into(),
    custom_w: u32 = 1920,
    custom_h: u32 = 1080,
    fps: u32 = 60,
    bitrate_mbps: u32 = 20,
    quality: String = “high”.into(),
    codec: String = “h264”.into(),
    container: String = “mp4”.into(),
    audio: bool = true,
    mic: bool = false,
    capture_target: String = “monitor:0”.into(),
    folder: String = String::new(),
    filename: String = “weakia-{date}-{time}”.into(),
    hide_overlay: bool = false,
    encoder_gpu: u32 = 0,
});

model!(ShotSettings {
    format: String = “png”.into(),
    quality: u32 = 92,
    folder: String = String::new(),
    filename: String = “weakia-{date}-{time}”.into(),
    monitor: u32 = 0,
    include_overlay: bool = true,
    cursor: bool = false,
    delay_s: u32 = 0,
    clipboard: bool = false,
});

model!(FilterSettings {
    brightness: f32 = 0.0,
    contrast: f32 = 1.0,
    saturation: f32 = 1.0,
    gamma: f32 = 1.0,
    hue: f32 = 0.0,
    tint: String = String::new(),
    original: bool = true,
});

model!(Hotkeys {
    overlay: String = “Ctrl+Alt+O”.into(),
    panel: String = “Ctrl+Alt+P”.into(),
});

model!(GeneralSettings {
    language: String = “en”.into(),
    start_with_windows: bool = false,
    start_minimized: bool = false,
    always_admin: bool = false,
    tray_close: bool = true,
    first_run: bool = true,
    hotkeys: Hotkeys = Hotkeys::default(),
});

model!(Settings {
    overlay: OverlaySettings = OverlaySettings::default(),
    recording: RecordingSettings = RecordingSettings::default(),
    screenshots: ShotSettings = ShotSettings::default(),
    filters: FilterSettings = FilterSettings::default(),
    general: GeneralSettings = GeneralSettings::default(),
});

pub const PAGES: [&str; 7] = [“styles”, “items”, “overlay”, “recording”, “screenshots”, “filters”, “general”];

static UNDO: Lazy<Mutex<HashMap<&’static str, Settings>>> = Lazy::new(|| Mutex::new(HashMap::new()));

fn path() -> PathBuf {
    let base = std::env::var_os(“APPDATA”).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join(“weakia”).join(“settings.json”)
}

pub fn load() -> Settings {
    fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<(), String> {
    let p = path();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension(“tmp”);
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn copy_page(dst: &mut Settings, src: &Settings, page: &str) -> Result<(), String> {
    let (d, s) = (&mut dst.overlay, &src.overlay);
    match page {
        “styles” => {
            d.style = s.style.clone();
            d.font_family = s.font_family.clone();
            d.font_size = s.font_size;
            d.font_weight = s.font_weight;
            d.crisp = s.crisp;
            d.ui_scale = s.ui_scale;
            d.accent = s.accent.clone();
            d.plate_opacity = s.plate_opacity;
        }
        “items” => {
            d.metrics = s.metrics.clone();
            d.show_cpu_name = s.show_cpu_name;
            d.gpu_index = s.gpu_index;
        }
        “overlay” => {
            d.enabled = s.enabled;
            d.monitor = s.monitor;
            d.position = s.position.clone();
            d.custom_x = s.custom_x;
            d.custom_y = s.custom_y;
            d.locked = s.locked;
            d.interval_ms = s.interval_ms;
        }
        “recording” => dst.recording = src.recording.clone(),
        “screenshots” => dst.screenshots = src.screenshots.clone(),
        “filters” => dst.filters = src.filters.clone(),
        “general” => dst.general = src.general.clone(),
        _ => return Err(format!(“unknown page: {page}”)),
    }
    Ok(())
}

/// Stores an undo snapshot for every page that differs between old and new.
pub fn remember(old: &Settings, new: &Settings) {
    let mut undo = UNDO.lock();
    for page in PAGES {
        let mut probe = old.clone();
        if copy_page(&mut probe, new, page).is_ok() && probe != *old {
            undo.insert(page, old.clone());
        }
    }
}

pub fn reset_page(current: &Settings, page: &str) -> Result<Settings, String> {
    let mut next = current.clone();
    copy_page(&mut next, &Settings::default(), page)?;
    Ok(next)
}

pub fn reset_all(current: &Settings) -> Settings {
    let mut next = Settings::default();
    next.general.first_run = current.general.first_run;
    next
}

pub fn undo_page(current: &Settings, page: &str) -> Result<Settings, String> {
    let previous = UNDO.lock().get(page).cloned().ok_or(“nothing to undo”)?;
    let mut next = current.clone();
    copy_page(&mut next, &previous, page)?;
    Ok(next)
}


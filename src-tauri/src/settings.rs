use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
    enabled: bool = true, style: String = "line".into(),
    metrics: Vec<String> = ["fps", "cpu_usage", "gpu_usage", "gpu_temp"].map(String::from).to_vec(),
    show_units: bool = true, show_labels: bool = true, show_cpu_name: bool = false,
    font_family: String = "Segoe UI".into(), font_size: u32 = 16, font_weight: u32 = 400, crisp: bool = false,
    ui_scale: f64 = 1.0, accent: String = "#A855F7".into(), plate_opacity: f64 = 0.7, gpu_index: u32 = 0,
    position: String = "top-left".into(), monitor: u32 = 0, custom_x: i32 = 0, custom_y: i32 = 0,
    locked: bool = true, interval_ms: u64 = 1000,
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

section!(Settings {
    overlay: OverlaySettings = Default::default(), recording: RecordingSettings = Default::default(),
    screenshots: ShotSettings = Default::default(), filters: FilterSettings = Default::default(),
    general: GeneralSettings = Default::default(),
});

fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(path()).ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<(), String> {
    let p = path();
    if let Some(dir) = p.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}
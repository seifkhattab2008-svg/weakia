use super::render::Canvas;
use crate::sensors::Snapshot;
use crate::settings::OverlaySettings;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct StyleMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub name_ar: &'static str,
}

pub fn all_styles() -> Vec<StyleMeta> {
    vec![StyleMeta { id: "line", name: "Line", name_ar: "سطر" }]
}

pub const LABEL: u32 = 0xFFB9_AECF;
pub const VALUE: u32 = 0xFFFF_FFFF;

fn accent(cfg: &OverlaySettings) -> u32 {
    let hex = cfg.accent.trim_start_matches('#');
    match u32::from_str_radix(hex, 16) {
        Ok(rgb) if hex.len() == 6 => 0xFF00_0000 | rgb,
        _ => 0xFFA8_55F7,
    }
}

pub fn draw(style_id: &str, snap: &Snapshot, cfg: &OverlaySettings, canvas: &mut Canvas) {
    // Only one style exists in this phase; unknown ids fall back to it.
    let _ = style_id;
    line(snap, cfg, canvas);
}

fn line(snap: &Snapshot, cfg: &OverlaySettings, canvas: &mut Canvas) {
    let number = |v: Option<f64>| v.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
    let gpu = snap.gpus.get(cfg.gpu_index as usize).or_else(|| snap.gpus.first());
    let ram = snap.ram_used_mb.value.map(|m| format!("{:.1} GB", m / 1024.0)).unwrap_or_else(|| "—".into());
    let percent = |v: Option<f64>| match v {
        Some(v) => format!("{v:.0}%"),
        None => "—".into(),
    };
    let items = [
        ("fps", "FPS", number(snap.fps.value)),
        ("gpu", "GPU", percent(gpu.and_then(|g| g.usage.value))),
        ("cpu", "CPU", percent(snap.cpu.usage.value)),
        ("ram", "RAM", ram),
    ];
    if cfg.show_cpu_name && !snap.cpu.name.is_empty() {
        canvas.text(&snap.cpu.name, LABEL);
        canvas.new_line();
    }
    let mut first = true;
    for (id, label, value) in items {
        if !cfg.metrics.iter().any(|m| m == id) {
            continue;
        }
        if !first {
            canvas.text("  |  ", accent(cfg));
        }
        first = false;
        canvas.text(&format!("{label} "), LABEL);
        canvas.text(&value, VALUE);
    }
}
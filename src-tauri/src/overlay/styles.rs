use serde::Serialize;
use super::render::Canvas;
use crate::sensors::{Reading, Snapshot};
use crate::settings::OverlaySettings;

#[derive(Clone, Serialize)]
pub struct StyleMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub supports_name: bool,
    pub default_metrics: &'static [&'static str],
}

const FULL: &[&str] = &["fps", "frametime", "cpu_usage", "cpu_temp", "gpu_usage", "gpu_temp", "vram", "ram"];
const SHORT: &[&str] = &["fps", "cpu_usage", "gpu_usage", "gpu_temp"];

pub fn all_styles() -> Vec<StyleMeta> {
    [("line", "Line", false, SHORT), ("afterburner", "Afterburner", true, FULL), ("chips", "Chips", false, SHORT),
     ("bars", "Bars", true, FULL), ("compact", "Compact", false, SHORT), ("card", "Card", true, FULL),
     ("minimal", "Minimal", false, &["fps"]), ("stack", "Stack", false, SHORT), ("neon", "Neon", false, SHORT),
     ("classic", "Classic", false, FULL)]
        .into_iter()
        .map(|(id, name, supports_name, default_metrics)| StyleMeta { id, name, supports_name, default_metrics })
        .collect()
}

struct Item { label: &'static str, value: String, frac: Option<f32> }

fn item(id: &str, s: &Snapshot, c: &OverlaySettings) -> Option<Item> {
    let g = s.gpus.get(c.gpu_index as usize);
    let gr = |f: fn(&crate::sensors::GpuSnapshot) -> &Reading| g.map(|g| f(g).clone()).unwrap_or_default();
    let (label, r, unit, div, max): (_, Reading, &str, f64, Option<f64>) = match id {
        "fps" => ("FPS", s.fps.clone(), "", 1.0, None),
        "frametime" => ("FT", s.frametime.clone(), "ms", 1.0, None),
        "cpu_usage" => ("CPU", s.cpu.usage.clone(), "%", 1.0, Some(100.0)),
        "cpu_temp" => ("CPU T", s.cpu.temp.clone(), "°C", 1.0, Some(100.0)),
        "cpu_power" => ("CPU W", s.cpu.power.clone(), "W", 1.0, None),
        "cpu_clock" => ("CPU CLK", s.cpu.clock_mhz.clone(), "MHz", 1.0, None),
        "gpu_usage" => ("GPU", gr(|g| &g.usage), "%", 1.0, Some(100.0)),
        "gpu_temp" => ("GPU T", gr(|g| &g.temp), "°C", 1.0, Some(100.0)),
        "gpu_power" => ("GPU W", gr(|g| &g.power), "W", 1.0, None),
        "gpu_clock" => ("GPU CLK", gr(|g| &g.clock_mhz), "MHz", 1.0, None),
        "vram" => ("VRAM", gr(|g| &g.vram_used_mb), "GB", 1024.0, g.map(|g| g.vram_total_mb)),
        "ram" => ("RAM", s.ram_used_mb.clone(), "GB", 1024.0, Some(s.ram_total_mb)),
        _ => return None,
    };
    let value = match r.value {
        None => if matches!(id, "fps" | "frametime") { "N/A".into() } else { "—".into() },
        Some(v) => {
            let n = if div > 1.0 || id == "frametime" { format!("{:.1}", v / div) } else { format!("{:.0}", v) };
            if c.show_units && !unit.is_empty() { format!("{n} {unit}") } else { n }
        }
    };
    let frac = r.value.zip(max).filter(|(_, m)| *m > 0.0).map(|(v, m)| (v / m) as f32);
    Some(Item { label, value, frac })
}

fn accent(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).map(|v| 0xFF00_0000 | v).unwrap_or(0xFFA8_55F7)
}

pub fn draw(style_id: &str, snap: &Snapshot, cfg: &OverlaySettings, cv: &mut Canvas) {
    let items: Vec<Item> = cfg.metrics.iter().filter_map(|m| item(m, snap, cfg)).collect();
    let s = cfg.font_size as f32 * cfg.ui_scale as f32;
    let (pad, gap, row) = (s * 0.6, s, s * 1.4);
    let (white, dim, acc) = (0xFFFF_FFFFu32, 0xFFB8_B8C4u32, accent(&cfg.accent));
    let alpha = ((cfg.plate_opacity as f32).clamp(0.0, 1.0) * 255.0) as u32;
    let plate = (alpha << 24) | 0x0012_1018;
    let lab = |i: &Item| if cfg.show_labels { i.label } else { "" };
    let lw = items.iter().map(|i| cv.text_width(lab(i), s)).fold(0.0, f32::max);
    let vw = items.iter().map(|i| cv.text_width(&i.value, s)).fold(0.0, f32::max);
    let col = if lw > 0.0 { lw + gap } else { 0.0 };
    let named = cfg.show_cpu_name && all_styles().iter().any(|m| m.id == style_id && m.supports_name);
    let mut y = pad;
    if named {
        cv.text(pad, y, &snap.cpu.name, s * 0.85, dim);
        y += row;
    }

    match style_id {
        "line" | "compact" | "minimal" | "chips" => {
            let mut x = pad;
            for (n, i) in items.iter().enumerate() {
                let l = if style_id == "compact" || style_id == "minimal" { "" } else { lab(i) };
                let l_w = if l.is_empty() { 0.0 } else { cv.text_width(l, s) + s * 0.4 };
                let w = l_w + cv.text_width(&i.value, s);
                if style_id == "chips" {
                    cv.rect(x - pad * 0.6, y - pad * 0.3, w + pad * 1.2, row + pad * 0.6, row / 2.0, plate);
                }
                cv.text(x, y, l, s, acc);
                cv.text(x + l_w, y, &i.value, s, if style_id == "minimal" && n == 0 { acc } else { white });
                x += w + if style_id == "compact" { gap * 0.6 } else { gap * 1.6 };
            }
        }
        "stack" => {
            for i in &items {
                cv.text(pad, y, &i.value, s * 1.6, white);
                cv.text(pad, y + s * 1.9, lab(i), s * 0.75, acc);
                y += s * 3.1;
            }
        }
        _ => {
            let width = (col + vw).max(s * if style_id == "card" { 14.0 } else { 10.0 });
            if style_id == "card" {
                cv.text(pad, y, "weakia", s, acc);
                y += row;
                cv.rect(pad, y, width, 1.0, 0.0, acc);
                y += s * 0.4;
            }
            for i in &items {
                let right = pad + width - cv.text_width(&i.value, s);
                match style_id {
                    "neon" => {
                        cv.glow(pad, y, lab(i), s, acc);
                        cv.glow(right, y, &i.value, s, acc);
                    }
                    "classic" => {
                        let t = if cfg.show_labels { format!("{}: {}", i.label, i.value) } else { i.value.clone() };
                        cv.text(pad, y, &t, s, acc);
                    }
                    _ => {
                        cv.text(pad, y, lab(i), s, acc);
                        cv.text(right, y, &i.value, s, white);
                    }
                }
                y += row;
                if style_id == "bars" {
                    if let Some(f) = i.frac {
                        cv.bar(pad, y, width, s * 0.3, f, acc);
                        y += s * 0.6;
                    }
                }
            }
        }
    }

    match style_id {
        "chips" | "minimal" => cv.plate(pad, 0.0, 0),
        "classic" => cv.plate(pad, 0.0, plate),
        _ => cv.plate(pad, s * 0.5, plate),
    }
}
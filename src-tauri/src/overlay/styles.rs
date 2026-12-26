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
    let s = (cfg.font_size as f32 * cfg.ui_scale as f32).max(6.0);

    // Padding is never smaller than the reach of the neon glow.
    let pad = (s * 0.6).round().max(8.0);
    let row_gap = (s * 0.25).round().max(2.0);
    let label_gap = (s * 0.4).round().max(3.0);
    let column_gap = s.round();
    let (white, dim, acc) = (0xFFFF_FFFFu32, 0xFFB8_B8C4u32, accent(&cfg.accent));
    let alpha = ((cfg.plate_opacity as f32).clamp(0.0, 1.0) * 255.0) as u32;
    let plate = (alpha << 24) | 0x0012_1018;
    let lab = |i: &Item| if cfg.show_labels { i.label } else { "" };
    let line_h = cv.measure("Ag°—", s).1;
    let named = cfg.show_cpu_name && all_styles().iter().any(|m| m.id == style_id && m.supports_name);

    // Size of the content inside the padding.
    let mut content_w = 0.0f32;
    let mut y = pad;
    if named {

        let (w, h) = cv.measure(&snap.cpu.name, s * 0.85);
        cv.text(pad, y, &snap.cpu.name, s * 0.85, dim);
        content_w = w;
        y += h + row_gap;
    }
    let mut bottom = y;

    match style_id {
        "line" | "compact" | "minimal" | "chips" => {
            let chips = style_id == "chips";
            let (inner_x, inner_y) = if chips {
                ((s * 0.5).round(), (s * 0.25).round())
            } else {
                (0.0, 0.0)
            };
            let between = match style_id {

                "chips" => (s * 0.5).round(),
                "compact" => (s * 0.8).round(),
                _ => (s * 1.2).round(),
            };
            let cell_h = line_h + inner_y * 2.0;
            let mut x = pad;
            for (n, i) in items.iter().enumerate() {
                let label = if style_id == "compact" || style_id == "minimal" { "" } else { lab(i) };
                let label_w = if label.is_empty() { 0.0 } else { cv.measure(label, s).0 + label_gap };
                let cell_w = label_w + cv.measure(&i.value, s).0 + inner_x * 2.0;
                if chips {
                    cv.rect(x, y, cell_w, cell_h, cell_h / 2.0, plate);
                }
                cv.text(x + inner_x, y + inner_y, label, s, acc);
                let color = if style_id == "minimal" && n == 0 { acc } else { white };
                cv.text(x + inner_x + label_w, y + inner_y, &i.value, s, color);

                content_w = content_w.max(x + cell_w - pad);
                x += cell_w + between;
            }
            if !items.is_empty() {
                bottom = y + cell_h;
            }
        }
        "stack" => {
            for i in &items {
                let (value_w, value_h) = cv.measure(&i.value, s * 1.6);
                cv.text(pad, y, &i.value, s * 1.6, white);
                y += value_h;
                let (label_w, label_h) = cv.measure(lab(i), s * 0.75);
                cv.text(pad, y, lab(i), s * 0.75, acc);
                y += label_h;
                content_w = content_w.max(value_w).max(label_w);

                bottom = y;
                y += (s * 0.5).round();
            }
        }
        _ => {
            let classic = |i: &Item| {
                if cfg.show_labels { format!("{}: {}", i.label, i.value) } else { i.value.clone() }
            };
            let label_col = items.iter().map(|i| cv.measure(lab(i), s).0).fold(0.0, f32::max);
            let value_col = items.iter().map(|i| cv.measure(&i.value, s).0).fold(0.0, f32::max);
            let table_w = if style_id == "classic" {
                items.iter().map(|i| cv.measure(&classic(i), s).0).fold(0.0, f32::max)
            } else if label_col > 0.0 {
                label_col + column_gap + value_col
            } else {
                value_col

            };
            let min_w = s * if style_id == "card" { 14.0 } else { 10.0 };
            let mut width = content_w.max(table_w).max(min_w).ceil();
            if style_id == "card" {
                width = width.max(cv.measure("weakia", s).0);
                cv.text(pad, y, "weakia", s, acc);
                y += line_h + row_gap;
                cv.rect(pad, y, width, 1.0, 0.0, acc);
                y += 1.0 + row_gap;
                bottom = y;
            }
            content_w = width;
            for i in &items {
                let right = pad + width - cv.measure(&i.value, s).0;
                match style_id {
                    "neon" => {

                        cv.glow(pad, y, lab(i), s, acc);
                        cv.glow(right, y, &i.value, s, acc);
                    }
                    "classic" => cv.text(pad, y, &classic(i), s, acc),
                    _ => {
                        cv.text(pad, y, lab(i), s, acc);
                        cv.text(right, y, &i.value, s, white);
                    }
                }
                y += line_h;
                if style_id == "bars" {
                    if let Some(f) = i.frac {
                        let bar_h = (s * 0.3).round().max(3.0);
                        y += 2.0;
                        cv.bar(pad, y, width, bar_h, f, acc);
                        y += bar_h;

                    }
                }
                bottom = y;
                y += row_gap;
            }
        }
    }

    cv.reserve(content_w + pad * 2.0, bottom + pad);
    match style_id {
        "chips" | "minimal" => cv.plate(0.0, 0),
        "classic" => cv.plate(0.0, plate),
        _ => cv.plate(s * 0.5, plate),
    }
}

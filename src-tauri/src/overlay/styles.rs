use serde::Serialize;
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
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
/// Language of the few status words drawn on screen.
pub static ARABIC: AtomicBool = AtomicBool::new(false);

fn word(key: &str) -> String {
    let (en, ar) = match key {
        "requires admin" => ("Requires admin", "يتطلب صلاحيات المسؤول"),
        "no game detected" => ("No game detected", "لم تُكتشف لعبة"),
        "needs PawnIO" => ("Needs PawnIO", "يتطلب PawnIO"),
        "CPU not supported" => ("CPU not supported", "المعالج غير مدعوم"),
        "no reading" => ("No reading", "لا توجد قراءة"),
        "driver error" => ("Driver error", "خطأ في برنامج التشغيل"),
        "FPS capture unavailable" => ("FPS unavailable", "تعذّر قياس الإطارات"),
        "heat" => ("Heat", "حرارة"),
        "power" => ("Power", "حد الطاقة"),
        "heat+power" => ("Heat + power", "حرارة + طاقة"),
        "no" => ("No", "لا"),
        "on" => ("On", "مفعّل"),
        "off" => ("Off", "متوقف"),
        "rec" => ("REC", "تسجيل"),
        "mic" => ("MIC", "ميكروفون"),
        "bri" => ("BRI", "سطوع"),
        "con" => ("CON", "تباين"),
        "gam" => ("GAM", "جاما"),
        _ => ("N/A", "N/A"),
    };
    if ARABIC.load(Ordering::Relaxed) { ar } else { en }.into()
}

const SHORT: &[&str] = &["fps", "cpu_usage", "gpu_usage", "gpu_temp"];


pub fn all_styles() -> Vec<StyleMeta> {
    [("nvidia", "Statistics bar", false, FULL), ("line", "Line", false, SHORT), ("afterburner", "Afterburner", true, FULL), ("chips", "Chips", false, SHORT),
     ("bars", "Bars", true, FULL), ("compact", "Compact", false, SHORT), ("card", "Card", true, FULL),
     ("minimal", "Minimal", false, &["fps"]), ("stack", "Stack", false, SHORT), ("neon", "Neon", false, SHORT),
     ("classic", "Classic", false, FULL)]
        .into_iter()
        .map(|(id, name, supports_name, default_metrics)| StyleMeta { id, name, supports_name, default_metrics })
        .collect()
}

/// Overlay label and decimal places of the metrics kept in `Snapshot::extra`.
const EXTRA: &[(&str, &str, usize)] = &[
    ("power_total", "PWR", 0), ("session_wh", "ENERGY", 2), ("uptime", "UP", 0), ("drive_hours", "DRIVE H", 0),
    ("bottleneck", "LIMIT", 0), ("top_ram", "TOP RAM", 0), ("fps_minute", "1 MIN", 0), ("disk_read", "READ", 1),
    ("disk_write", "WRITE", 1), ("crashes", "CRASHES", 0), ("device_temp", "HOTTEST", 0), ("speed_down", "DOWN", 1),
    ("speed_up", "UP LINK", 1), ("resolution", "RES", 0), ("refresh", "HZ", 0), ("hdr", "HDR", 0),
    ("low_1", "1% LOW", 0), ("low_01", "0.1% LOW", 0), ("throttle_cpu", "CPU THR", 0), ("throttle_gpu", "GPU THR", 0),
    ("top_cpu", "TOP CPU", 0), ("gpu_fan", "FAN", 0), ("power_limit", "PL", 0), ("gpu_latency", "GPU LAT", 1),
    ("temp_fps", "T/FPS r", 2), ("charger", "CHARGER", 0),
];

/// The user's name for a metric, if any.
fn custom<'a>(c: &'a OverlaySettings, id: &str) -> Option<&'a str> {
    c.names.get(id).map(|n| n.trim()).filter(|n| !n.is_empty())
}

fn extra_item(id: &str, s: &Snapshot, c: &OverlaySettings) -> Option<Item> {
    let &(_, label, decimals) = EXTRA.iter().find(|e| e.0 == id)?;
    let label = custom(c, id).unwrap_or(label).to_string();
    let r = s.extra.get(id).cloned().unwrap_or_default();
    let text = s.texts.get(id).map(|t| match t.as_str() {
        "heat" | "power" | "heat+power" | "no" | "on" | "off" => word(t),
        _ => t.clone(),
    });
    let unit = if r.value.is_some() && text.is_none() && c.show_units { r.unit } else { "" };
    let number = text.or_else(|| r.value.map(|v| format!("{v:.decimals$}"))).unwrap_or_else(|| "—".into());
    let value = if unit.is_empty() { number.clone() } else { format!("{number} {unit}") };
    let frac = r.value.filter(|_| r.unit == "%").map(|v| (v / 100.0) as f32);
    Some(Item { label, value, frac, number, unit, note: None, tone: None, icon: icon_of(id) })
}

struct Item { label: String, value: String, frac: Option<f32>, number: String, unit: &'static str, note: Option<String>, tone: Option<u32>, icon: Icon }

#[derive(Clone, Copy)]
enum Icon { Temp, Load, Frames, Memory, Power, Clock, Fan, Transfer, Dot }

fn icon_of(id: &str) -> Icon {
    match id {
        "cpu_temp" | "gpu_temp" | "device_temp" => Icon::Temp,
        "cpu_usage" | "gpu_usage" | "top_cpu" | "bottleneck" => Icon::Load,
        "fps" | "frametime" | "fps_minute" | "low_1" | "low_01" | "resolution" | "refresh" | "hdr" => Icon::Frames,
        "ram" | "vram" | "top_ram" | "gpu_mem_clock" => Icon::Memory,
        "cpu_power" | "gpu_power" | "power_total" | "session_wh" | "charger" | "power_limit" | "cpu_voltage" | "gpu_voltage" => Icon::Power,
        "cpu_clock" | "gpu_clock" | "session_time" | "uptime" | "drive_hours" | "gpu_latency" => Icon::Clock,
        "gpu_fan" => Icon::Fan,
        "disk_read" | "disk_write" | "speed_down" | "speed_up" => Icon::Transfer,
        _ => Icon::Dot,
    }
}

/// Draws a small glyph from rectangles inside a square of side `d`.
fn glyph(cv: &mut Canvas, icon: Icon, x: f32, y: f32, d: f32, c: u32) {
    // (left, top, width, height, corner radius), as fractions of the square.
    let parts: &[(f32, f32, f32, f32, f32)] = match icon {
        Icon::Temp => &[(0.38, 0.0, 0.24, 0.7, 0.12), (0.25, 0.55, 0.5, 0.45, 0.25)],
        Icon::Load => &[(0.05, 0.6, 0.22, 0.4, 0.0), (0.39, 0.35, 0.22, 0.65, 0.0), (0.73, 0.05, 0.22, 0.95, 0.0)],
        Icon::Frames => &[(0.0, 0.1, 1.0, 0.14, 0.0), (0.0, 0.66, 1.0, 0.14, 0.0), (0.0, 0.1, 0.14, 0.7, 0.0), (0.86, 0.1, 0.14, 0.7, 0.0), (0.3, 0.86, 0.4, 0.14, 0.0)],
        Icon::Memory => &[(0.0, 0.25, 1.0, 0.45, 0.0), (0.08, 0.7, 0.18, 0.2, 0.0), (0.41, 0.7, 0.18, 0.2, 0.0), (0.74, 0.7, 0.18, 0.2, 0.0)],
        Icon::Power => &[(0.45, 0.0, 0.3, 0.55, 0.0), (0.2, 0.4, 0.6, 0.18, 0.0), (0.25, 0.45, 0.3, 0.55, 0.0)],
        Icon::Clock => &[(0.0, 0.0, 1.0, 0.14, 0.0), (0.0, 0.86, 1.0, 0.14, 0.0), (0.0, 0.0, 0.14, 1.0, 0.0), (0.86, 0.0, 0.14, 1.0, 0.0), (0.44, 0.25, 0.12, 0.35, 0.0), (0.44, 0.48, 0.3, 0.12, 0.0)],
        Icon::Fan => &[(0.38, 0.0, 0.24, 0.42, 0.12), (0.38, 0.58, 0.24, 0.42, 0.12), (0.0, 0.38, 0.42, 0.24, 0.12), (0.58, 0.38, 0.42, 0.24, 0.12)],
        Icon::Transfer => &[(0.18, 0.0, 0.18, 1.0, 0.0), (0.04, 0.0, 0.46, 0.18, 0.0), (0.64, 0.0, 0.18, 1.0, 0.0), (0.5, 0.82, 0.46, 0.18, 0.0)],
        Icon::Dot => &[(0.25, 0.25, 0.5, 0.5, 0.25)],
    };
    for &(px, py, w, h, r) in parts {
        cv.rect(x + px * d, y + py * d, (w * d).max(1.0), (h * d).max(1.0), r * d, c);
    }
}

/// Width the icon takes before a value; zero when icons are off.
fn lead(cfg: &OverlaySettings, size: f32) -> f32 {
    if cfg.metric_icons { (size * 1.05).round() } else { 0.0 }
}

/// Icon (if on) then the value, both in the threshold colour when there is one.
fn put(cv: &mut Canvas, cfg: &OverlaySettings, i: &Item, x: f32, y: f32, size: f32, color: u32, glow: bool) {
    let color = i.tone.unwrap_or(color);
    let lead = lead(cfg, size);
    if lead > 0.0 {
        let d = (size * 0.75).round();
        glyph(cv, i.icon, x, y + (size * 0.3).round(), d, color);
    }
    if glow { cv.glow(x + lead, y, &i.value, size, color) } else { cv.text(x + lead, y, &i.value, size, color) }
}

/// Green, amber or red against the user's limits. `None` for metrics without one.
fn tone(id: &str, value: Option<f64>, frac: Option<f32>, c: &OverlaySettings) -> Option<u32> {
    if !c.color_values { return None; }
    let [cpu, gpu, floor] = c.alert_limits;
    let floor = floor.max(1.0);
    let default = match id {
        "fps" => [floor * 1.5, floor],
        "frametime" => [1000.0 / (floor * 1.5), 1000.0 / floor],
        "cpu_temp" => [cpu - 10.0, cpu],
        "gpu_temp" => [gpu - 10.0, gpu],
        "cpu_usage" | "gpu_usage" | "ram" | "vram" => [80.0, 95.0],
        _ => return None,
    };
    let [amber, red] = c.limits.get(id).copied().unwrap_or(default);
    // RAM and VRAM limits are percentages of the total.
    let v = if matches!(id, "ram" | "vram") { frac? as f64 * 100.0 } else { value? };
    // Only FPS is worse when lower.
    let over = |limit: f64| if id == "fps" { v <= limit } else { v >= limit };
    Some(if over(red) { 0xFFEF_4444 } else if over(amber) { 0xFFFB_BF24 } else { 0xFF4A_DE80 })
}

/// The text cut with an ellipsis to fit `max` pixels; `max <= 0` means no cap.
fn fit<'a>(cv: &Canvas, text: &'a str, size: f32, max: f32) -> Cow<'a, str> {
    if max <= 0.0 || cv.measure(text, size).0 <= max { return Cow::Borrowed(text); }
    let mut cut = text.to_string();
    while cut.pop().is_some() {
        let out = format!("{cut}…");
        if cv.measure(&out, size).0 <= max { return Cow::Owned(out); }
    }
    Cow::Borrowed("…")
}

/// Brightness, contrast and gamma with - and + buttons. Returns the bottom edge.
/// Zone codes: setting * 2, plus 1 for "+".
fn quick_filters(cv: &mut Canvas, cfg: &OverlaySettings, x0: f32, y0: f32, s: f32, limit: f32) -> f32 {
    let size = s * 0.8;
    let line = cv.measure("Ag+−", size).1;
    let gap = (size * 0.4).round();
    let (mut x, mut y) = (x0, y0);
    for (n, key) in ["bri", "con", "gam"].iter().enumerate() {
        let text = format!("{} {:.2}", word(key), cfg.filter_values[n]);
        let text_w = cv.measure(&text, size).0;
        let cell = line * 2.0 + gap * 2.0 + text_w;
        if limit > 0.0 && x > x0 && x + cell - x0 > limit { x = x0; y += line + gap; }
        let mut button = |cv: &mut Canvas, x: f32, sign: &str, code: u8| {
            cv.rect(x, y, line, line, 3.0, 0x60FF_FFFF);
            let w = cv.measure(sign, size).0;
            cv.text(x + (line - w) / 2.0, y, sign, size, 0xFFFF_FFFF);
            cv.zones.push((x, y, line, line, code));
        };
        button(cv, x, "−", n as u8 * 2);
        cv.text(x + line + gap, y, &text, size, 0xFFFF_FFFF);
        button(cv, x + line + gap * 2.0 + text_w, "+", n as u8 * 2 + 1);
        x += cell + gap * 3.0;
    }
    y + line
}

fn item(id: &str, s: &Snapshot, c: &OverlaySettings) -> Option<Item> {
    let g = s.gpus.get(c.gpu_index as usize).or_else(|| s.gpus.first());
    let gr = |f: fn(&crate::sensors::GpuSnapshot) -> &Reading| g.map(|g| f(g).clone()).unwrap_or_default();
    if id == "alert" {
        let value = s.alert?.to_uppercase();
        return Some(Item { label: custom(c, id).unwrap_or("ALERT").into(), number: value.clone(), value, frac: None, unit: "", note: None, tone: None, icon: Icon::Dot });
    }
    if id == "session_time" {
        let value = s.session_s.map_or("—".to_string(), |t| format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60));
        return Some(Item { label: custom(c, id).unwrap_or("TIME").into(), number: value.clone(), value, frac: None, unit: "", note: None, tone: None, icon: Icon::Clock });
    }
    let (label, r, unit, div, max): (_, Reading, &str, f64, Option<f64>) = match id {
        "fps" => ("FPS", s.fps.clone(), "", 1.0, None),
        "frametime" => ("FT", s.frametime.clone(), "ms", 1.0, None),
        "cpu_usage" => ("CPU", s.cpu.usage.clone(), "%", 1.0, Some(100.0)),
        "cpu_temp" => ("CPU T", s.cpu.temp.clone(), "°C", 1.0, Some(100.0)),
        "cpu_power" => ("CPU W", s.cpu.power.clone(), "W", 1.0, None),
        "cpu_clock" => ("CPU CLK", s.cpu.clock_mhz.clone(), "MHz", 1.0, None),
        "cpu_voltage" => ("CPU V", s.cpu.voltage.clone(), "V", 1.0, None),
        "gpu_usage" => ("GPU", gr(|g| &g.usage), "%", 1.0, Some(100.0)),
        "gpu_temp" => ("GPU T", gr(|g| &g.temp), "°C", 1.0, Some(100.0)),
        "gpu_power" => ("GPU W", gr(|g| &g.power), "W", 1.0, None),
        "gpu_clock" => ("GPU CLK", gr(|g| &g.clock_mhz), "MHz", 1.0, None),
        "gpu_voltage" => ("GPU V", gr(|g| &g.voltage), "V", 1.0, None),
        "gpu_mem_clock" => ("MEM CLK", gr(|g| &g.mem_clock_mhz), "MHz", 1.0, None),
        "vram" => ("VRAM", gr(|g| &g.vram_used_mb), "GB", 1024.0, g.map(|g| g.vram_total_mb)),
        "ram" => ("RAM", s.ram_used_mb.clone(), "GB", 1024.0, Some(s.ram_total_mb)),
        _ => return extra_item(id, s, c),
    };
    let label = custom(c, id).unwrap_or(label).to_string();
    let number = match r.value {
        None => "N/A".to_string(),
        Some(v) if unit == "V" => format!("{v:.3}"),
        Some(v) if div > 1.0 || id == "frametime" => format!("{:.1}", v / div),
        Some(v) => format!("{v:.0}"),
    };
    // FPS and CPU temperature say why they are empty.
    let note = (r.value.is_none() && matches!(id, "fps" | "cpu_temp") && !r.source.is_empty()).then(|| word(r.source));
    let value = match (&note, r.value) {
        (Some(n), _) => n.clone(),
        (None, None) => if matches!(id, "fps" | "frametime") { "N/A".into() } else { "—".into() },
        (None, Some(_)) if c.show_units && !unit.is_empty() => format!("{number} {unit}"),
        _ => number.clone(),
    };
    let unit = if r.value.is_some() && c.show_units { unit } else { "" };
    let frac = r.value.zip(max).filter(|(_, m)| *m > 0.0).map(|(v, m)| (v / m) as f32);
    let tone = tone(id, r.value, frac, c);
    Some(Item { label, value, frac, number, unit, note, tone, icon: icon_of(id) })
}

/// Widest value a metric normally takes, so the bar does not jitter as numbers change.
fn template(id: &str) -> &'static str {
    match id {
        "session_time" => "0:00:00",
        "cpu_clock" | "gpu_clock" | "gpu_mem_clock" => "0000",
        "gpu_voltage" | "cpu_voltage" => "0.000",
        "frametime" | "vram" | "ram" => "00.0",
        _ => "000",
    }
}

/// The NVIDIA-style linear bar: one section per device, divided by thin lines.
/// Returns the size of the content.
fn statistics_bar(snap: &Snapshot, cfg: &OverlaySettings, cv: &mut Canvas, pad: f32, s: f32, color: u32) -> (f32, f32) {
    const GROUPS: [(&str, &[&str]); 6] = [
        ("FPS", &["fps", "frametime", "session_time", "low_1", "low_01", "fps_minute", "gpu_latency", "bottleneck"]),
        ("GPU", &["gpu_usage", "gpu_temp", "gpu_clock", "gpu_voltage", "gpu_power", "gpu_mem_clock", "vram", "gpu_fan", "throttle_gpu"]),
        ("CPU", &["cpu_usage", "cpu_temp", "cpu_clock", "cpu_voltage", "cpu_power", "throttle_cpu", "power_limit", "top_cpu"]),
        ("RAM", &["ram", "top_ram"]),
        ("SYS", &["power_total", "session_wh", "charger", "device_temp", "temp_fps", "disk_read", "disk_write",
            "speed_down", "speed_up", "resolution", "refresh", "hdr", "uptime", "drive_hours", "crashes"]),
        ("ALERT", &["alert"]),
    ];
    let small = s * 0.75;
    let line_h = cv.measure_weight("Ag0°", s, true).1;
    let small_h = cv.measure_weight("Ag0°", small, false).1;
    let (gap, unit_gap, divider_gap) = ((s * 0.55).round(), (s * 0.15).round(), (s * 0.8).round());
    let limit = cfg.max_width as f32 * cfg.ui_scale as f32;
    let (mut x, mut y, mut right) = (pad, pad, pad);
    let mut first = true;
    for (title, members) in GROUPS {
        let ids: Vec<&String> = cfg.metrics.iter().filter(|m| members.contains(&m.as_str()) && item(m, snap, cfg).is_some()).collect();
        if ids.is_empty() { continue; }
        for (n, id) in ids.into_iter().enumerate() {
            let Some(i) = item(id, snap, cfg) else { continue };
            // The bar has one label per group, so a name the user chose, or a
            // value that is unclear on its own, gets its own.
            let own = custom(cfg, id).is_some() || (title == "SYS" || EXTRA.iter().any(|e| e.0 == id.as_str()));
            let label = fit(cv, &i.label, small, limit * 0.4);
            let label_w = if own && cfg.show_labels { cv.measure_weight(&label, small, false).0 + unit_gap * 2.0 } else { 0.0 };
            let note = i.note.as_deref().map(|note| fit(cv, note, s, limit * 0.8));
            let (width, slot, unit_w) = match &note {
                Some(note) => { let w = cv.measure_weight(note, s, true).0; (w, w, 0.0) }
                None => {
                    let width = cv.measure_weight(&i.number, s, true).0;
                    let slot = width.max(cv.measure_weight(template(id), s, true).0);
                    let unit_w = if i.unit.is_empty() { 0.0 } else { unit_gap + cv.measure_weight(i.unit, small, false).0 };
                    (width, slot, unit_w)
                }
            };
            let title_w = if n == 0 && cfg.show_labels { cv.measure_weight(title, s, false).0 + gap } else { 0.0 };
            let between = if n > 0 { gap } else if first { 0.0 } else { divider_gap * 2.0 + 1.0 };
            let need = between + title_w + label_w + lead(cfg, s) + slot + unit_w;
            let wrap = limit > 0.0 && x > pad && x - pad + need > limit;
            if wrap {
                x = pad;
                y += line_h + (s * 0.25).round();
            } else if n > 0 {
                x += gap;
            } else if !first {
                x += divider_gap;
                cv.rect(x, y, 1.0f32.max((s / 16.0).floor()), line_h, 0.0, (color & 0x00FF_FFFF) | 0x8000_0000);
                x += 1.0 + divider_gap;
            }
            first = false;
            if n == 0 && cfg.show_labels {
                cv.text_weight(x, y, title, s, color, false);
                x += title_w;
            }
            let baseline = y + ((line_h - small_h) * 0.8).round();
            if own && cfg.show_labels {
                cv.text_weight(x, baseline, &label, small, color, false);
                x += label_w;
            }
            let value_color = i.tone.unwrap_or(color);
            if cfg.metric_icons {
                glyph(cv, i.icon, x, y + (s * 0.3).round(), (s * 0.75).round(), value_color);
                x += lead(cfg, s);
            }
            if let Some(note) = &note {
                cv.text_weight(x, y, note, s, value_color, true);
                x += width;
            } else {
                cv.text_weight(x + slot - width, y, &i.number, s, value_color, true);
                x += slot;
                if !i.unit.is_empty() {
                    x += unit_gap;
                    // Sits on roughly the same baseline as the larger number.
                    cv.text_weight(x, baseline, i.unit, small, color, false);
                    x += unit_w - unit_gap;
                }
            }
            right = right.max(x);
        }
    }
    (right - pad, if first { 0.0 } else { y - pad + line_h })
}

/// A small "REC" or "MIC" badge.
pub fn indicator(recording: bool, cfg: &OverlaySettings, scale: f64) -> Canvas {
    let mut cv = Canvas::new(&cfg.font_family, true, cfg.crisp);
    let s = (cfg.font_size as f64 * scale) as f32;
    let pad = (s * 0.5).round();
    let label = word(if recording { "rec" } else { "mic" });
    let (w, h) = cv.measure(&label, s);
    let dot = (s * 0.6).round();
    cv.rect(pad, pad + (h - dot) / 2.0, dot, dot, dot / 2.0, if recording { 0xFFEF_4444 } else { 0xFF76_B900 });
    cv.text(pad + dot + pad, pad, &label, s, 0xFFFF_FFFF);
    cv.reserve(pad * 3.0 + dot + w, h + pad * 2.0);
    cv.plate(0.0, 0xC000_0000);
    cv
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
    let (white, dim, acc) = (accent(&cfg.text_color), 0xFFB8_B8C4u32, accent(&cfg.accent));
    if style_id == "nvidia" {
        let (pad_x, pad_y) = ((s * 0.8).round(), (s * 0.45).round());
        let alpha = ((cfg.plate_opacity as f32).clamp(0.0, 1.0) * 255.0) as u32;
        let (w, h) = statistics_bar(snap, cfg, cv, pad_y, s, white);
        cv.reserve(w + pad_y * 2.0, h + pad_y * 2.0);
        if cfg.quick_filters && !cfg.locked {
            let top = cv.size().1 as f32;
            let bottom = quick_filters(cv, cfg, pad_y, top, s, cfg.max_width as f32 * cfg.ui_scale as f32);
            cv.reserve(0.0, bottom + pad_y);
        }
        cv.shift(pad_x - pad_y);
        // A layered window cannot blur what is behind it (and a live blur would cost
        // GPU time in game), so the "blurred plate" option darkens the plate instead.
        cv.plate(0.0, if cfg.dim_plate { alpha.max(225) << 24 } else { alpha << 24 });
        return;
    }
    let alpha = ((cfg.plate_opacity as f32).clamp(0.0, 1.0) * 255.0) as u32;
    // Dimmed instead of blurred: see the note in the NVIDIA branch above.
    let plate = if cfg.dim_plate { (alpha.max(225) << 24) | 0x0008_060C } else { (alpha << 24) | 0x0012_1018 };
    let limit = cfg.max_width as f32 * cfg.ui_scale as f32;
    fn shown(i: &Item, on: bool) -> &str { if on { &i.label } else { "" } }
    let labels = cfg.show_labels;
    let lab = |i: &Item| shown(i, labels).to_string();
    let line_h = cv.measure("Ag°—", s).1;
    let named = cfg.show_cpu_name && all_styles().iter().any(|m| m.id == style_id && m.supports_name);

    // Size of the content inside the padding.
    let mut content_w = 0.0f32;
    let mut y = pad;
    if named {

        let name = fit(cv, &snap.cpu.name, s * 0.85, limit);
        let (w, h) = cv.measure(&name, s * 0.85);
        cv.text(pad, y, &name, s * 0.85, dim);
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
                let label = if style_id == "compact" || style_id == "minimal" { String::new() } else { lab(i) };
                let label = fit(cv, &label, s, limit * 0.5);
                let label_w = if label.is_empty() { 0.0 } else { cv.measure(&label, s).0 + label_gap };
                let cell_w = label_w + lead(cfg, s) + cv.measure(&i.value, s).0 + inner_x * 2.0;
                if limit > 0.0 && x > pad && x + cell_w - pad > limit {
                    x = pad;
                    y += cell_h + row_gap;
                }
                if chips {
                    cv.rect(x, y, cell_w, cell_h, cell_h / 2.0, plate);
                }
                cv.text(x + inner_x, y + inner_y, &label, s, acc);
                let color = if style_id == "minimal" && n == 0 { acc } else { white };
                put(cv, cfg, i, x + inner_x + label_w, y + inner_y, s, color, false);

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
                let value_w = value_w + lead(cfg, s * 1.6);
                put(cv, cfg, i, pad, y, s * 1.6, white, false);
                y += value_h;
                let label = lab(i);
                let label = fit(cv, &label, s * 0.75, limit);
                let (label_w, label_h) = cv.measure(&label, s * 0.75);
                cv.text(pad, y, &label, s * 0.75, acc);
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
            let value_col = items.iter().map(|i| lead(cfg, s) + cv.measure(&i.value, s).0).fold(0.0, f32::max);
            // With a cap, labels get what the widest value leaves.
            let label_max = if limit > 0.0 { (limit - value_col - column_gap).max(s * 2.0) } else { 0.0 };
            let label_col = items.iter().map(|i| cv.measure(&fit(cv, &lab(i), s, label_max), s).0).fold(0.0, f32::max);
            let table_w = if style_id == "classic" {
                items.iter().map(|i| lead(cfg, s) + cv.measure(&fit(cv, &classic(i), s, limit), s).0).fold(0.0, f32::max)
            } else if label_col > 0.0 {
                label_col + column_gap + value_col
            } else {
                value_col

            };
            let min_w = s * if style_id == "card" { 14.0 } else { 10.0 };
            let mut width = content_w.max(table_w).max(min_w).ceil();
            if limit > 0.0 {
                width = width.min(limit.max(value_col).ceil());
            }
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
                let right = pad + width - cv.measure(&i.value, s).0 - lead(cfg, s);
                let label = lab(i);
                let label = fit(cv, &label, s, label_max);
                match style_id {
                    "neon" => {
                        cv.glow(pad, y, &label, s, acc);
                        put(cv, cfg, i, right, y, s, acc, true);
                    }
                    // One string unless the value needs its own colour or an icon.
                    "classic" if i.tone.is_none() && !cfg.metric_icons => cv.text(pad, y, &fit(cv, &classic(i), s, limit), s, acc),
                    "classic" => {
                        let mut x = pad;
                        if cfg.show_labels {
                            let room = if limit > 0.0 { (limit - lead(cfg, s) - cv.measure(&i.value, s).0).max(s * 2.0) } else { 0.0 };
                            let prefix = format!("{}: ", i.label);
                            let prefix = fit(cv, &prefix, s, room);
                            cv.text(x, y, &prefix, s, acc);
                            x += cv.measure(&prefix, s).0;
                        }
                        put(cv, cfg, i, x, y, s, acc, false);
                    }
                    _ => {
                        cv.text(pad, y, &label, s, acc);
                        put(cv, cfg, i, right, y, s, white, false);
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
    if cfg.quick_filters && !cfg.locked {
        let top = cv.size().1 as f32;
        let end = quick_filters(cv, cfg, pad, top, s, limit);
        cv.reserve(0.0, end + pad);
    }
    match style_id {
        "chips" | "minimal" if !cfg.dim_plate => cv.plate(0.0, 0),
        "classic" => cv.plate(0.0, plate),
        _ => cv.plate(s * 0.5, plate),
    }
}

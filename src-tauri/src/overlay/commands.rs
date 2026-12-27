use std::sync::Arc;
use base64::Engine;
use tauri::State;
use crate::{sensors::SensorHub, session::SessionEngine};
use super::{render::Canvas, styles::{self, StyleMeta}, OverlayHandle};
use crate::settings::{self, OverlaySettings, Settings};

fn update(overlay: &OverlayHandle, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let s = settings::update(f)?;
    overlay.apply(&s);
    Ok(())
}

#[tauri::command]
pub async fn overlay_set_enabled(overlay: State<'_, OverlayHandle>, enabled: bool) -> Result<(), String> {
    update(&overlay, |s| s.overlay.enabled = enabled)
}

#[tauri::command]
pub async fn overlay_set_style(overlay: State<'_, OverlayHandle>, style: String) -> Result<(), String> {
    update(&overlay, |s| s.overlay.style = style)
}

#[tauri::command]
pub async fn overlay_set_options(overlay: State<'_, OverlayHandle>, options: OverlaySettings) -> Result<(), String> {
    update(&overlay, |s| s.overlay = options)
}

#[tauri::command]
pub async fn overlay_move(overlay: State<'_, OverlayHandle>, x: i32, y: i32) -> Result<(), String> {
    update(&overlay, |s| {
        s.overlay.position = "custom".into();
        s.overlay.custom_x = x;
        s.overlay.custom_y = y;
    })
}

#[tauri::command]
pub async fn overlay_lock(overlay: State<'_, OverlayHandle>, locked: bool) -> Result<(), String> {
    update(&overlay, |s| s.overlay.locked = locked)
}

#[derive(serde::Serialize)]
pub struct Suggestion { style: &'static str, game: String, key: String }

/// A style for the running game and the overlay's screen. Only a hint: nothing is changed.
#[tauri::command]
pub async fn suggest_style(hub: State<'_, Arc<SensorHub>>, session: State<'_, SessionEngine>) -> Result<Option<Suggestion>, String> {
    let o = settings::load().overlay;
    let game = session.game();
    if !o.style_hints || !session.running() || game.is_empty() { return Ok(None); }
    let (area, dpi) = super::monitor_area(o.monitor as usize);
    let (w, h) = ((area.right - area.left) as f64 / dpi, (area.bottom - area.top) as f64 / dpi);
    let style = if w < 1600.0 {
        "compact"
    } else if h > 0.0 && w / h > 2.0 {
        "line"
    } else if hub.snapshot().fps.value.is_some_and(|f| f >= 144.0) {
        "minimal"
    } else {
        "nvidia"
    };
    let key = format!("{game}|{style}");
    if style == o.style || o.dismissed_hints.contains(&key) { return Ok(None); }
    Ok(Some(Suggestion { style, game, key }))
}

#[tauri::command]
pub async fn get_styles() -> Result<Vec<StyleMeta>, String> { Ok(styles::all_styles()) }

#[tauri::command]
pub async fn preview_style(overlay: State<'_, OverlayHandle>, style_id: String) -> Result<String, String> {
    let all = settings::load();
    styles::ARABIC.store(all.general.language == "ar", std::sync::atomic::Ordering::Relaxed);
    let cfg = all.overlay_runtime();
    let mut cv = Canvas::new(&cfg.font_family, cfg.font_weight >= 600, cfg.crisp);
    styles::draw(&style_id, &overlay.snapshot(), &cfg, &mut cv);
    let (w, h, mut px) = cv.rasterize();
    for p in px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 {
            for c in &mut p[..3] { *c = (*c as u32 * 255 / a).min(255) as u8; }
        }
        p.swap(0, 2);
    }
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).map_err(|e| e.to_string())?;
    Ok(base64::engine::general_purpose::STANDARD.encode(out))
}
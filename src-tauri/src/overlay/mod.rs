pub mod commands;
pub mod render;
pub mod styles;

use std::sync::{atomic::{AtomicBool, AtomicU8, Ordering}, mpsc::{self, Receiver, RecvTimeoutError, Sender}, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::sensors::Snapshot;
use crate::settings::{OverlaySettings, Settings};

static MOVED: AtomicBool = AtomicBool::new(false);
/// Quick filter buttons in window pixels, and the one clicked (code + 1; 0 = none).
static ZONES: Mutex<Vec<(f32, f32, f32, f32, u8)>> = Mutex::new(Vec::new());
static CLICKED: AtomicU8 = AtomicU8::new(0);

fn zone_at(x: i32, y: i32) -> Option<u8> {
    let (x, y) = (x as f32, y as f32);
    ZONES.lock().unwrap_or_else(|e| e.into_inner()).iter()
        .find(|z| x >= z.0 && x < z.0 + z.2 && y >= z.1 && y < z.1 + z.3)
        .map(|z| z.4)
}

/// The signed 16-bit x and y packed in a mouse message.
fn point(lp: LPARAM) -> POINT {
    POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 }
}

/// One step of brightness, contrast or gamma, applied like the Filters page does.
fn step_filter(code: u8) -> Option<Settings> {
    let d = if code % 2 == 1 { 0.05 } else { -0.05 };
    // Rounded so repeated steps return exactly to the neutral value.
    let step = |v: f32, lo: f32, hi: f32| (((v + d) * 100.0).round() / 100.0).clamp(lo, hi);
    let stored = crate::settings::update(|s| {
        let f = &mut s.filters;
        match code / 2 {
            0 => f.brightness = step(f.brightness, -0.5, 0.5),
            1 => f.contrast = step(f.contrast, 0.5, 1.5),
            _ => f.gamma = step(f.gamma, 0.5, 2.0),
        }
    }).ok()?;
    let _ = crate::filters::apply(&stored.filters);
    Some(stored)
}

/// Full rectangle of a monitor and its DPI scale.
pub fn monitor_area(index: usize) -> (RECT, f64) {
    let (info, dpi) = unsafe { monitor_info(index) };
    (info.rcMonitor, dpi)
}

type Source = Arc<dyn Fn() -> Snapshot + Send + Sync>;

/// Distance of the preset positions from the edges of the work area. A title bar
/// taller than this is still partly covered in the top positions.
const INSET: i32 = 24;
/// The smallest distance a preset position may be clamped to.
const MIN_MARGIN: i32 = 16;

enum Msg { Apply(Box<Settings>), Enabled(bool), Style(String), Recording(bool), Quit }

pub struct OverlayHandle { tx: Sender<Msg>, source: Source, thread: Mutex<Option<std::thread::JoinHandle<()>>> }

impl OverlayHandle {
    pub fn start(
        source: impl Fn() -> Snapshot + Send + Sync + 'static,
        settings: Settings,

        on_visible: impl Fn(bool) + Send + 'static,
        on_moved: impl Fn() + Send + 'static,
    ) -> Self {
        let source: Source = Arc::new(source);
        let (tx, rx) = mpsc::channel();
        let s = source.clone();
        let thread = std::thread::spawn(move || run(rx, s, settings, on_visible, on_moved));
        Self { tx, source, thread: Mutex::new(Some(thread)) }
    }
    pub fn snapshot(&self) -> Snapshot { (self.source)() }
    pub fn set_enabled(&self, on: bool) { let _ = self.tx.send(Msg::Enabled(on)); }
    pub fn set_style(&self, id: String) { let _ = self.tx.send(Msg::Style(id)); }
    pub fn set_recording(&self, on: bool) { let _ = self.tx.send(Msg::Recording(on)); }
    pub fn apply(&self, s: &Settings) { let _ = self.tx.send(Msg::Apply(Box::new(s.clone()))); }
    pub fn shutdown(&self) {
        let _ = self.tx.send(Msg::Quit);

        if let Some(t) = self.thread.lock().unwrap().take() { let _ = t.join(); }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Buttons take clicks; the rest of the bar still drags the window.
        WM_NCHITTEST => {
            let mut p = point(lp);
            let _ = ScreenToClient(hwnd, &mut p);
            LRESULT(if zone_at(p.x, p.y).is_some() { HTCLIENT } else { HTCAPTION } as isize)
        }
        WM_LBUTTONUP => {
            let p = point(lp);
            if let Some(code) = zone_at(p.x, p.y) { CLICKED.store(code + 1, Ordering::Relaxed); }
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => { MOVED.store(true, Ordering::Relaxed); LRESULT(0) }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    (*(data.0 as *mut Vec<HMONITOR>)).push(m);
    true.into()
}


/// Work area and DPI scale of the chosen monitor. Read on every draw, so display changes are picked up.
unsafe fn monitor(index: usize) -> (RECT, f64) {
    let (info, dpi) = monitor_info(index);
    (info.rcWork, dpi)
}

unsafe fn monitor_info(index: usize) -> (MONITORINFO, f64) {
    let mut list: Vec<HMONITOR> = Vec::new();
    let _ = EnumDisplayMonitors(HDC::default(), None, Some(collect), LPARAM(&mut list as *mut _ as isize));
    let m = list.get(index).or(list.first()).copied().unwrap_or_default();
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(m, &mut info);
    let (mut x, mut y) = (96, 96);
    let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    (info, x as f64 / 96.0)
}

fn place(o: &OverlaySettings, work: RECT, w: i32, h: i32) -> (i32, i32) {
    if o.position == "custom" {
        return (o.custom_x, o.custom_y);
    }
    if o.position == "percent" {
        let along = |start: i32, end: i32, size: i32, pct: f64| start + ((end - start - size).max(0) as f64 * pct.clamp(0.0, 100.0) / 100.0) as i32;
        return (along(work.left, work.right, w, o.pos_x), along(work.top, work.bottom, h, o.pos_y));
    }
    let (l, c, r) = (work.left + INSET, (work.left + work.right - w) / 2, work.right - w - INSET);
    let (t, b) = (work.top + INSET, work.bottom - h - INSET);
    let (x, y) = match o.position.as_str() {
        "top" => (c, t),
        "top-right" => (r, t),
        "bottom-left" => (l, b),
        "bottom" => (c, b),
        "bottom-right" => (r, b),
        _ => (l, t),
    };
    let (min_x, min_y) = (work.left + MIN_MARGIN, work.top + MIN_MARGIN);
    (
        x.clamp(min_x, (work.right - w - MIN_MARGIN).max(min_x)),
        y.clamp(min_y, (work.bottom - h - MIN_MARGIN).max(min_y)),
    )

}

/// Draws the plate, scaled down if needed so that all of it fits in the work area.
fn compose(o: &mut OverlaySettings, snapshot: &Snapshot, work: RECT) -> render::Canvas {
    let max_w = (work.right - work.left - 2 * INSET).max(1);
    let max_h = (work.bottom - work.top - 2 * INSET).max(1);
    let mut attempt = 0;
    loop {
        let mut cv = render::Canvas::new(&o.font_family, o.font_weight >= 600, o.crisp);
        styles::draw(&o.style, snapshot, o, &mut cv);
        let (w, h) = cv.size();
        attempt += 1;
        if (w <= max_w && h <= max_h) || attempt == 4 {
            return cv;
        }
        o.ui_scale *= (max_w as f64 / w as f64).min(max_h as f64 / h as f64) * 0.97;

    }
}

/// Shows or hides the recording and microphone badges.
unsafe fn indicators(windows: &[HWND; 2], s: &Settings, recording: bool) {
    let (work, dpi) = monitor(s.overlay.monitor as usize);
    let show = [recording && !s.overlay.hide_record_indicator, recording && s.recording.mic && !crate::capture::record::mic_muted()];
    let places = [&s.overlay.record_indicator, &s.overlay.mic_indicator];
    for (i, &hwnd) in windows.iter().enumerate() {
        if !show[i] || places[i] == "off" {
            let _ = ShowWindow(hwnd, SW_HIDE);
            continue;
        }
        let cv = styles::indicator(i == 0, &s.overlay, dpi);
        let (w, h, px) = cv.rasterize();
        let mut o = s.overlay.clone();
        o.position = places[i].clone();
        let (x, mut y) = place(&o, work, w, h);
        // Stack the microphone badge when both share a position.
        if i == 1 && show[0] && places[0] == places[1] {
            y += if places[1].starts_with("bottom") { -(h + 4) } else { h + 4 };
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        present(hwnd, x, y, w, h, &px, 255);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

unsafe fn present(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, px: &[u8], alpha: u8) {
    let screen = GetDC(HWND::default());
    let mem = CreateCompatibleDC(screen);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    if let Ok(bmp) = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0) {

        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
        let old = SelectObject(mem, bmp);
        let (pos, size, src) = (POINT { x, y }, SIZE { cx: w, cy: h }, POINT::default());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(hwnd, screen, Some(&pos), Some(&size), mem, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
    }
    let _ = DeleteDC(mem);
    ReleaseDC(HWND::default(), screen);
}

fn run(rx: Receiver<Msg>, source: Source, mut s: Settings, on_visible: impl Fn(bool), on_moved: impl Fn()) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let Ok(module) = GetModuleHandleW(None) else { return };

        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: module.into(), lpszClassName: w!("weakia_hud"), ..Default::default() };
        RegisterClassW(&class);
        let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let Ok(hwnd) = CreateWindowExW(ex, w!("weakia_hud"), w!("weakia"), WS_POPUP, 0, 0, 1, 1,
            HWND::default(), HMENU::default(), HINSTANCE::from(module), None) else { return };
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let badge = || CreateWindowExW(ex, w!("weakia_hud"), w!("weakia"), WS_POPUP, 0, 0, 1, 1,
            HWND::default(), HMENU::default(), HINSTANCE::from(module), None);
        let (Ok(rec_badge), Ok(mic_badge)) = (badge(), badge()) else { return };
        let badges = [rec_badge, mic_badge];
        styles::ARABIC.store(s.general.language == "ar", Ordering::Relaxed);

        let (mut alpha, mut recording, mut dirty) = (0u8, false, true);
        let mut last = Instant::now();
        let mut shown = None;
        let mut changed = false;
        let mut frame: Option<(i32, i32, i32, i32, Vec<u8>)> = None;
        loop {
            let visible = s.overlay.enabled && !(recording && s.recording.hide_overlay);
            let target = if visible { 255 } else { 0 };
            let wait = if alpha != target || !s.overlay.locked { 16 } else { 100 };
            match rx.recv_timeout(Duration::from_millis(wait)) {

                Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(msg) => {
                    match msg {
                        Msg::Apply(new) => s = *new,
                        Msg::Enabled(on) => s.overlay.enabled = on,
                        Msg::Style(id) => s.overlay.style = id,
                        Msg::Recording(on) => recording = on,
                        Msg::Quit => {}
                    }
                    styles::ARABIC.store(s.general.language == "ar", Ordering::Relaxed);
                    indicators(&badges, &s, recording);
                    dirty = true;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);

            }
            if MOVED.swap(false, Ordering::Relaxed) {
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                let stored = crate::settings::update(|stored| {
                    stored.overlay.position = "custom".into();
                    stored.overlay.custom_x = rc.left;
                    stored.overlay.custom_y = rc.top;
                });
                if let Ok(stored) = stored {
                    s = stored;
                    on_moved();
                }
                dirty = true;
            }
            let clicked = CLICKED.swap(0, Ordering::Relaxed);
            if clicked > 0 {
                if let Some(stored) = step_filter(clicked - 1) {
                    s = stored;
                    on_moved();
                    dirty = true;
                }
            }
            if dirty {
                let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if s.overlay.locked { style |= WS_EX_TRANSPARENT.0 } else { style &= !WS_EX_TRANSPARENT.0 }
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize);
            }

            let visible = s.overlay.enabled && !(recording && s.recording.hide_overlay);
            let target: u8 = if visible { 255 } else { 0 };
            if shown != Some(visible) {
                shown = Some(visible);
                on_visible(visible);
            }
            let render_due = dirty || last.elapsed() >= Duration::from_millis((s.overlay.interval_ms as u64).max(100));
            if render_due && (visible || alpha > 0) {
                let (work, dpi) = monitor(s.overlay.monitor as usize);
                let mut o = s.overlay_runtime();
                o.ui_scale *= dpi;

                let cv = compose(&mut o, &source(), work);
                {
                    // Reuses the vector's capacity, so nothing is allocated per frame.
                    let mut zones = ZONES.lock().unwrap_or_else(|e| e.into_inner());
                    zones.clear();
                    zones.extend_from_slice(&cv.zones);
                }
                let (w, h, px) = cv.rasterize();
                let (x, y) = place(&o, work, w, h);
                let next = Some((x, y, w, h, px));
                // Unchanged readings do not repaint the window.
                changed = next != frame;
                frame = next;
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                last = Instant::now();
                dirty = false;
            }
            let fading = alpha != target;
            if fading {
                alpha = if target > alpha { alpha.saturating_add(32) } else { alpha.saturating_sub(32) };
            }
            if fading || std::mem::take(&mut changed) {
                if let Some((x, y, w, h, px)) = &frame {
                    present(hwnd, *x, *y, *w, *h, px, alpha);
                }

            }
        }
        on_visible(false);
        for window in [hwnd, badges[0], badges[1]] {
            let _ = DestroyWindow(window);
        }
    }
}

pub mod render;
pub mod styles;

use crate::sensors::SensorHub;
use crate::settings::{OverlaySettings, Settings};
use parking_lot::Mutex;
use render::{Canvas, Renderer};
use std::ffi::c_void;
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_WAKE: u32 = WM_APP + 1;

struct State {
    cfg: OverlaySettings,
    dirty: bool,
    quit: bool,
}

pub struct OverlayHandle {
    state: Arc<Mutex<State>>,
    hwnd: isize,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl OverlayHandle {
    pub fn start(hub: SensorHub, cfg: OverlaySettings) -> OverlayHandle {
        let state = Arc::new(Mutex::new(State { cfg, dirty: true, quit: false }));
        let (tx, rx) = mpsc::channel();
        let shared = state.clone();
        let thread = std::thread::spawn(move || run(hub, shared, tx));
        let hwnd = rx.recv().unwrap_or(0);
        OverlayHandle { state, hwnd, thread: Mutex::new(Some(thread)) }
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        {
            let mut s = self.state.lock();
            f(&mut s);
            s.dirty = true;
        }
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(HWND(self.hwnd as *mut c_void), WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.change(|s| s.cfg.enabled = on);
    }
    pub fn set_style(&self, style: String) {
        self.change(|s| s.cfg.style = style);
    }
    pub fn apply(&self, settings: &Settings) {
        self.change(|s| s.cfg = settings.overlay.clone());
    }
    pub fn shutdown(&self) {
        self.change(|s| s.quit = true);
        if let Some(t) = self.thread.lock().take() {
            let _ = t.join();
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let list = &mut *(data.0 as *mut Vec<RECT>);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(monitor, &mut info).as_bool() {
        list.push(info.rcMonitor);
    }
    BOOL(1)
}

fn position(cfg: &OverlaySettings, w: i32, h: i32) -> (i32, i32) {
    if cfg.position == "custom" {
        return (cfg.custom_x, cfg.custom_y);
    }
    let mut monitors: Vec<RECT> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(collect), LPARAM(&mut monitors as *mut _ as isize));
    }
    let r = monitors.get(cfg.monitor as usize).or_else(|| monitors.first()).copied().unwrap_or_default();
    const INSET: i32 = 12;
    let x = if cfg.position.ends_with("left") { r.left + INSET } else { r.right - w - INSET };
    let y = if cfg.position.starts_with("bottom") { r.bottom - h - INSET } else { r.top + INSET };
    (x, y)
}

unsafe fn create_window() -> windows::core::Result<HWND> {
    let instance = GetModuleHandleW(None)?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: w!("weakiaOverlay"),
        ..Default::default()
    };
    RegisterClassW(&class);
    CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        w!("weakiaOverlay"),
        w!(""),
        WS_POPUP,
        0,
        0,
        1,
        1,
        HWND::default(),
        HMENU::default(),
        windows::Win32::Foundation::HINSTANCE::from(instance),
        None,
    )
}

fn run(hub: SensorHub, state: Arc<Mutex<State>>, ready: mpsc::Sender<isize>) {
    unsafe {
        let Ok(hwnd) = create_window() else {
            let _ = ready.send(0);
            return;
        };
        let _ = ready.send(hwnd.0 as isize);
        let mut renderer = Renderer::new();
        let mut last: Option<Canvas> = None;
        let mut alpha = 0i32;
        let mut shown = false;
        let mut top = Instant::now();
        let mut period = 100u32;
        SetTimer(hwnd, 1, period, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            DispatchMessageW(&msg);
            if msg.message != WM_TIMER && msg.message != WM_WAKE {
                continue;
            }
            let (cfg, dirty, quit) = {
                let mut s = state.lock();
                let out = (s.cfg.clone(), s.dirty, s.quit);
                s.dirty = false;
                out
            };
            if quit {
                break;
            }
            let mut repaint = dirty;
            if cfg.enabled || alpha > 0 {
                let mut canvas = Canvas::new();
                styles::draw(&cfg.style, &hub.snapshot(), &cfg, &mut canvas);
                if dirty || last.as_ref() != Some(&canvas) {
                    renderer.paint(&cfg, &canvas);
                    last = Some(canvas);
                    repaint = true;
                }
            }
            let has_text = last.as_ref().is_some_and(|c| c.lines.iter().any(|l| !l.is_empty()));
            let target = if cfg.enabled && has_text { 255 } else { 0 };
            let next = if alpha < target { (alpha + 32).min(target) } else { (alpha - 32).max(target) };
            if next != alpha {
                repaint = true;
            }
            alpha = next;
            if repaint && (alpha > 0 || shown) {
                let (x, y) = position(&cfg, renderer.width, renderer.height);
                renderer.present(hwnd, x, y, alpha as u8);
            }
            if (alpha > 0) != shown {
                shown = alpha > 0;
                let _ = ShowWindow(hwnd, if shown { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
            if shown && top.elapsed() >= Duration::from_secs(1) {
                top = Instant::now();
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let wanted = if alpha != target { 16 } else if shown { 100 } else { 500 };
            if wanted != period {
                period = wanted;
                SetTimer(hwnd, 1, period, None);
            }
        }
        let _ = DestroyWindow(hwnd);
    }
}
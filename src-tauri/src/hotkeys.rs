pub use crate::settings::Hotkeys;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use std::sync::mpsc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY};

type Request = (Hotkeys, mpsc::Sender<Result<(), Vec<String>>>);

struct Worker {
    thread_id: u32,
    queue: Mutex<mpsc::Sender<Request>>,
}

static WORKER: OnceCell<Worker> = OnceCell::new();

/// Hotkeys belong to the thread that registers them, so one thread owns them all.
pub fn init(app: tauri::AppHandle) {
    WORKER.get_or_init(|| {
        let (queue, requests) = mpsc::channel::<Request>();
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
            let _ = ready.send(GetCurrentThreadId());
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                if msg.message == WM_HOTKEY {
                    crate::on_hotkey(&app, msg.wParam.0 as i32);
                } else if msg.message == WM_APP {
                    while let Ok((keys, reply)) = requests.try_recv() {
                        let _ = reply.send(bind(&keys));
                    }
                }
            }
        });
        Worker { thread_id: started.recv().unwrap_or(0), queue: Mutex::new(queue) }
    });
}

fn parse(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut key = None;
    for part in combo.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "CTRL" => mods |= MOD_CONTROL,
            "ALT" => mods |= MOD_ALT,
            "SHIFT" => mods |= MOD_SHIFT,
            "WIN" => mods |= MOD_WIN,
            k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => key = Some(k.as_bytes()[0] as u32),
            k => {
                let n: u32 = k.strip_prefix('F')?.parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                key = Some(0x70 + n - 1);
            }
        }
    }
    key.map(|k| (mods, k))
}

fn bind(keys: &Hotkeys) -> Result<(), Vec<String>> {
    let mut failed = Vec::new();
    for (id, combo) in [(1, &keys.overlay), (2, &keys.panel)] {
        unsafe {
            let _ = UnregisterHotKey(HWND::default(), id);
            let ok = parse(combo).is_some_and(|(mods, vk)| RegisterHotKey(HWND::default(), id, mods, vk).is_ok());
            if !ok {
                failed.push(combo.clone());
            }
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(failed) }
}

pub fn register(keys: &Hotkeys) -> Result<(), Vec<String>> {
    let unavailable = || vec!["hotkey thread unavailable".to_string()];
    let worker = WORKER.get().ok_or_else(unavailable)?;
    let (reply, result) = mpsc::channel();
    worker.queue.lock().send((keys.clone(), reply)).map_err(|_| unavailable())?;
    unsafe { PostThreadMessageW(worker.thread_id, WM_APP, WPARAM(0), LPARAM(0)) }.map_err(|_| unavailable())?;
    result.recv().map_err(|_| unavailable())?
}
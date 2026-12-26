use std::sync::{mpsc::{self, RecvTimeoutError}, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY};
use crate::settings::Hotkeys;

#[derive(Clone, Copy)]
pub enum Action { Overlay, Panel, Record, Screenshot }

const ACTIONS: [Action; 4] = [Action::Overlay, Action::Panel, Action::Record, Action::Screenshot];

type Job = ([String; 4], mpsc::Sender<Vec<String>>);
static TX: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

pub fn init(on_hotkey: impl Fn(Action) + Send + 'static) {
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            let mut msg = MSG::default();
            loop {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok((combos, reply)) => { let _ = reply.send(bind(&combos)); }
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                while unsafe { PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE) }.as_bool() {
                    if msg.message == WM_HOTKEY {
                        if let Some(action) = ACTIONS.get(msg.wParam.0) { on_hotkey(*action); }
                    }
                }
            }
        });
        tx
    });
}

pub fn register(h: &Hotkeys) -> Result<(), Vec<String>> {
    let tx = TX.get().ok_or_else(|| vec!["Hotkeys are not initialised.".to_string()])?;
    let (reply, result) = mpsc::channel();
    let combos = [h.overlay.clone(), h.panel.clone(), h.record.clone(), h.screenshot.clone()];
    tx.send((combos, reply)).map_err(|e| vec![e.to_string()])?;
    let errors = result.recv().map_err(|e| vec![e.to_string()])?;
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

fn bind(combos: &[String; 4]) -> Vec<String> {
    for id in 0..4 {
        let _ = unsafe { UnregisterHotKey(HWND::default(), id) };
    }
    let mut errors = Vec::new();
    for (id, combo) in combos.iter().enumerate() {
        if combo.is_empty() { continue; }
        match parse(combo) {
            Some((mods, key)) => {
                if unsafe { RegisterHotKey(HWND::default(), id as i32, mods, key) }.is_err() {
                    errors.push(format!("{combo} is already in use."));
                }
            }
            None => errors.push(format!("{combo} is not a supported hotkey.")),
        }
    }
    errors
}

fn parse(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut key = None;
    for part in combo.split('+') {
        match part {
            "Ctrl" => mods = mods | MOD_CONTROL,
            "Alt" => mods = mods | MOD_ALT,
            "Shift" => mods = mods | MOD_SHIFT,
            "Super" => mods = mods | MOD_WIN,
            code => key = Some(virtual_key(code)?),
        }
    }
    Some((mods, key?))
}

fn virtual_key(code: &str) -> Option<u32> {
    let short = code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")).unwrap_or(code);
    if short.len() == 1 && short.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(short.as_bytes()[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = code.strip_prefix("Numpad").and_then(|n| n.parse::<u32>().ok()) {
        return (n <= 9).then_some(0x60 + n);
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| 0x6F + n);
    }
    Some(match code {
        "Space" => 0x20, "PageUp" => 0x21, "PageDown" => 0x22, "End" => 0x23,
        "Home" => 0x24, "PrintScreen" => 0x2C, "Insert" => 0x2D, "Delete" => 0x2E,
        _ => return None,
    })
}
use std::sync::{mpsc::{self, RecvTimeoutError}, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY};
use crate::settings::Hotkeys;

#[derive(Clone, Copy)]
pub enum Action { Overlay, Panel, Record, Screenshot, MicMute, SaveReplay }

const ACTIONS: [Action; 6] = [Action::Overlay, Action::Panel, Action::Record, Action::Screenshot, Action::MicMute, Action::SaveReplay];

/// Ids used to test new combinations while the current ones stay registered.
const TRIAL_ID: i32 = 100;

type Binding = Option<(HOT_KEY_MODIFIERS, u32)>;

/// On failure: the messages, and the set that is still in force, if there was one.
type Reply = Result<(), (Vec<String>, Option<[String; 6]>)>;
type Job = ([String; 6], mpsc::Sender<Reply>);
static TX: OnceLock<mpsc::Sender<Job>> = OnceLock::new();

/// Owned by the hotkey thread.
#[derive(Default)]
struct Registry {
    /// The last accepted set of combinations.
    requested: Option<[String; 6]>,
    /// What Windows currently has registered for each action.
    held: [Binding; 6],
}

pub fn init(on_hotkey: impl Fn(Action) + Send + 'static) {
    TX.get_or_init(|| {

        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            let mut registry = Registry::default();
            let mut msg = MSG::default();
            loop {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok((combos, reply)) => { let _ = reply.send(registry.bind(&combos)); }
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
    change(h).map_err(|(errors, _)| errors)
}

/// Like `register`, but a failure also returns the set that remains in force.
pub fn change(h: &Hotkeys) -> Result<(), (Vec<String>, Option<Hotkeys>)> {
    let tx = TX.get().ok_or_else(|| (vec!["Hotkeys are not initialised.".to_string()], None))?;
    let (reply, result) = mpsc::channel();
    let combos = [h.overlay.clone(), h.panel.clone(), h.record.clone(), h.screenshot.clone(), h.mic_mute.clone(), h.save_replay.clone()];
    tx.send((combos, reply)).map_err(|e| (vec![e.to_string()], None))?;
    let answer = result.recv().map_err(|e| (vec![e.to_string()], None))?;

    answer.map_err(|(errors, previous)| {
        let previous = previous.map(|[overlay, panel, record, screenshot, mic_mute, save_replay]| Hotkeys { overlay, panel, record, screenshot, mic_mute, save_replay });
        (errors, previous)
    })
}

fn add(id: i32, (mods, key): (HOT_KEY_MODIFIERS, u32)) -> bool {
    unsafe { RegisterHotKey(HWND::default(), id, mods, key) }.is_ok()
}

fn remove(id: i32) {
    let _ = unsafe { UnregisterHotKey(HWND::default(), id) };
}

fn in_use(combo: &str) -> String {
    format!("{combo} is already in use.")

}

fn unsupported(combo: &str) -> String {
    format!("{combo} is not a supported hotkey.")
}

impl Registry {
    fn bind(&mut self, combos: &[String; 6]) -> Reply {
        let parsed: [Binding; 6] = std::array::from_fn(|i| parse(&combos[i]));
        let mut errors = Vec::new();

        // The first set is the one loaded at start-up. There is nothing to fall
        // back to, so register every combination that is available.
        let Some(previous) = self.requested.clone() else {
            for (i, combo) in combos.iter().enumerate() {
                if combo.is_empty() { continue; }

                match parsed[i] {
                    Some(binding) if add(i as i32, binding) => self.held[i] = Some(binding),
                    Some(_) => errors.push(in_use(combo)),
                    None => errors.push(unsupported(combo)),
                }
            }
            self.requested = Some(combos.clone());
            return if errors.is_empty() { Ok(()) } else { Err((errors, None)) };
        };

        // A change must succeed for every new combination and every working one.
        // An unchanged combination that was already unavailable does not block it,
        // otherwise two such conflicts could never be fixed one at a time.
        let required: [bool; 6] = std::array::from_fn(|i| {
            !combos[i].is_empty() && (combos[i] != previous[i] || self.held[i].is_some())
        });


        // Validate while the current set is still registered.
        let mut trials = Vec::new();
        for i in 0..6 {
            if !required[i] { continue; }
            let Some(binding) = parsed[i] else {
                errors.push(unsupported(&combos[i]));
                continue;
            };
            if (0..i).any(|j| required[j] && parsed[j] == Some(binding)) {
                errors.push(in_use(&combos[i]));
            } else if !self.held.contains(&Some(binding)) {
                let id = TRIAL_ID + i as i32;
                if add(id, binding) { trials.push(id); } else { errors.push(in_use(&combos[i])); }
            }
        }

        for id in trials {
            remove(id);
        }
        if !errors.is_empty() {
            return Err((errors, Some(previous)));
        }

        // Switch over, required combinations first.
        let old = self.held;
        for id in 0..6 {
            remove(id);
        }
        self.held = [None; 6];
        let mut order = [0usize, 1, 2, 3, 4, 5];
        order.sort_by_key(|&i| !required[i]);
        for i in order {

            let Some(binding) = parsed[i] else { continue };
            if add(i as i32, binding) {
                self.held[i] = Some(binding);
            } else if required[i] {
                errors.push(in_use(&combos[i]));
            }
        }
        if errors.is_empty() {
            self.requested = Some(combos.clone());
            return Ok(());
        }

        // Another program took a combination in the meantime: put the old set back.
        for id in 0..6 {
            remove(id);
        }

        for i in 0..6 {
            self.held[i] = old[i].filter(|&binding| add(i as i32, binding));
        }
        Err((errors, Some(previous)))
    }
}

pub(crate) fn parse(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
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

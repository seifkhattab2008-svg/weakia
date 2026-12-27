//! Controller buttons for recording and screenshots, through XInput.

use std::time::Duration;
use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

#[derive(Clone, Copy)]
pub enum Press { Record, Screenshot }

/// The button mask of a setting value; None when off.
fn mask(name: &str) -> Option<u16> {
    // BACK 0x20, START 0x10, LB 0x100, RB 0x200, A 0x1000, B 0x2000, X 0x4000, Y 0x8000, sticks 0x40 / 0x80.
    Some(match name {
        "back+start" => 0x30,
        "back+a" => 0x1020,
        "back+b" => 0x2020,
        "back+x" => 0x4020,
        "back+y" => 0x8020,
        "lb+rb+start" => 0x310,
        "l3+r3" => 0xC0,
        _ => return None,
    })
}

fn buttons() -> [u16; 4] {
    std::array::from_fn(|i| {
        let mut state = XINPUT_STATE::default();
        // 0 is success.
        if unsafe { XInputGetState(i as u32, &mut state) } == 0 { state.Gamepad.wButtons.0 } else { 0 }
    })
}

/// Calls `on_press` once each time a chosen combination is pressed.
pub fn start(on_press: impl Fn(Press) + Send + 'static) {
    std::thread::spawn(move || {
        let mut held = [[false; 4]; 2];
        let mut wanted = [None; 2];
        let mut tick = 0u32;
        loop {
            // Settings are re-read once a second, not on every poll.
            if tick % 20 == 0 {
                let s = crate::settings::load();
                wanted = [mask(&s.recording.gamepad), mask(&s.screenshots.gamepad)];
            }
            tick = tick.wrapping_add(1);
            if wanted == [None; 2] {
                held = [[false; 4]; 2];
                std::thread::sleep(Duration::from_millis(500));
                tick = 0;
                continue;
            }
            let pads = buttons();
            for (action, press) in [Press::Record, Press::Screenshot].into_iter().enumerate() {
                let Some(mask) = wanted[action] else { continue };
                for (pad, state) in pads.iter().enumerate() {
                    let down = state & mask == mask;
                    if down && !held[action][pad] { on_press(press); }
                    held[action][pad] = down;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

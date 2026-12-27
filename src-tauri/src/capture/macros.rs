//! Macro buttons: one key combination or mouse click, sent to the focused window.

use windows::Win32::UI::Input::KeyboardAndMouse::*;

fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up { flags = flags | KEYEVENTF_KEYUP; }
    // Page keys, End, Home, Insert and Delete are "extended" keys.
    if (0x21..=0x2E).contains(&vk) { flags = flags | KEYEVENTF_EXTENDEDKEY; }
    // Games often read the scan code, so it is filled in too.
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
        wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, ..Default::default() } } }
}

fn click(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } }
}

fn events(keys: &str) -> Option<(Vec<INPUT>, Vec<INPUT>)> {
    let mouse = match keys {
        "MouseLeft" => Some((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)),
        "MouseRight" => Some((MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)),
        "MouseMiddle" => Some((MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP)),
        _ => None,
    };
    if let Some((down, up)) = mouse { return Some((vec![click(down)], vec![click(up)])); }
    let (mods, vk) = crate::hotkeys::parse(keys)?;
    let mut all: Vec<u16> = [(MOD_CONTROL, 0x11), (MOD_ALT, 0x12), (MOD_SHIFT, 0x10), (MOD_WIN, 0x5B)]
        .into_iter().filter(|m| mods.0 & m.0 .0 != 0).map(|m| m.1).collect();
    all.push(vk as u16);
    let down = all.iter().map(|&vk| key(vk, false)).collect();
    let up = all.iter().rev().map(|&vk| key(vk, true)).collect();
    Some((down, up))
}

pub fn send(keys: &str) -> Result<(), String> {
    let (down, up) = events(keys).ok_or_else(|| format!("{keys} is not a supported macro."))?;
    let size = std::mem::size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&down, size) };
    // Held briefly, because games poll the keyboard once a frame.
    std::thread::sleep(std::time::Duration::from_millis(50));
    unsafe { SendInput(&up, size) };
    if sent as usize != down.len() {
        return Err("Windows blocked the input. A game running as administrator needs weakia to run as administrator too.".into());
    }
    Ok(())
}

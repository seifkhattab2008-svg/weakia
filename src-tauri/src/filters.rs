use std::sync::{mpsc, OnceLock};
use windows::Win32::UI::Magnification::*;
use crate::settings::FilterSettings;

type Job = ([f32; 25], mpsc::Sender<bool>);

/// All Magnification calls stay on one long-lived thread.
fn worker() -> Option<&'static mpsc::Sender<Job>> {
    static W: OnceLock<Option<mpsc::Sender<Job>>> = OnceLock::new();
    W.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            let ok = MagInitialize().as_bool();
            let _ = ready_tx.send(ok);
            if !ok { return; }
            for (transform, reply) in rx {
                let effect = MAGCOLOREFFECT { transform };
                let _ = reply.send(MagSetFullscreenColorEffect(&effect).as_bool());
            }
        });
        ready.recv().unwrap_or(false).then_some(tx)
    }).as_ref()
}

fn send(m: [f32; 25]) -> Result<(), String> {
    let tx = worker().ok_or("Magnification is unavailable on this system.")?;
    let (reply, result) = mpsc::channel();
    tx.send((m, reply)).map_err(|e| e.to_string())?;
    if result.recv().unwrap_or(false) { Ok(()) } else { Err("Windows rejected the colour effect.".into()) }
}

/// Colour matrix and display gamma are independent: one failing does not block the other.
static GAME: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Called by the watcher. Reapplies only when a game with a rule starts or stops.
pub fn set_game(game: &str) -> Result<(), String> {
    let old = {
        let mut held = GAME.lock().unwrap_or_else(|e| e.into_inner());
        if *held == game { return Ok(()); }
        std::mem::replace(&mut *held, game.to_string())
    };
    let f = crate::settings::load().filters;
    let ruled = |g: &str| f.hide_games.iter().any(|x| x == g) || f.games.contains_key(g);
    if ruled(game) || ruled(&old) { apply(&f) } else { Ok(()) }
}

pub fn apply(f: &FilterSettings) -> Result<(), String> {
    let game = GAME.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if f.hide_games.contains(&game) { reset(); return Ok(()); }
    let mut f = f.clone();
    if let Some(&[b, c, s, g, h, w]) = f.games.get(&game) {
        (f.brightness, f.contrast, f.saturation, f.gamma, f.hue, f.warmth) = (b, c, s, g, h, w);
    }
    // Windows applies the colour matrix to the whole desktop, so one monitor gets the gamma ramp only.
    if !f.monitor.is_empty() {
        let _ = colour_effect(&FilterSettings::default());
        return gamma::set(f.gamma, f.brightness, f.contrast, f.warmth, &f.monitor);
    }
    let colour = colour_effect(&f);
    let curve = gamma::set(f.gamma, 0.0, 1.0, 0.0, "");
    match (colour, curve) {
        (Ok(()), other) | (other, Ok(())) => other,
        (Err(a), Err(b)) => Err(format!("{a}, {b}")),
    }
}

fn colour_effect(f: &FilterSettings) -> Result<(), String> {
    let (s, c) = (f.saturation.clamp(0.0, 2.0), f.contrast.clamp(0.5, 1.5));
    let (sin, cos) = f.hue.to_radians().sin_cos();
    let lum = [0.213f32, 0.715, 0.072];
    let skew = [[-0.213, -0.715, 0.928], [0.143, 0.140, -0.283], [-0.787, 0.715, 0.072]];
    let tint = [1.0 + 0.2 * f.warmth, 1.0, 1.0 - 0.2 * f.warmth];
    let id = |i: usize, j: usize| if i == j { 1.0 } else { 0.0 };

    let mut m = [0.0f32; 25];
    for input in 0..3 {
        for out in 0..3 {
            let mut v = 0.0;
            for k in 0..3 {
                let hue = lum[input] + cos * (id(k, input) - lum[input]) + sin * skew[k][input];
                let sat = (1.0 - s) * lum[k] + s * id(out, k);
                v += sat * hue;
            }
            m[input * 5 + out] = v * c * tint[out];
        }
    }
    for out in 0..3 {
        m[20 + out] = (1.0 - c) / 2.0 + f.brightness.clamp(-0.5, 0.5);
    }
    m[18] = 1.0;
    m[24] = 1.0;
    correct(&mut m, &f.colorblind);
    send(m)
}

/// Daltonisation: the colour lost in the simulation is shifted into channels that are seen.
fn correct(m: &mut [f32; 25], mode: &str) {
    let sim: [[f32; 3]; 3] = match mode {
        "protanopia" => [[0.567, 0.433, 0.0], [0.558, 0.442, 0.0], [0.0, 0.242, 0.758]],
        "deuteranopia" => [[0.625, 0.375, 0.0], [0.7, 0.3, 0.0], [0.0, 0.3, 0.7]],
        "tritanopia" => [[0.95, 0.05, 0.0], [0.0, 0.433, 0.567], [0.0, 0.475, 0.525]],
        _ => return,
    };
    let shift: [[f32; 3]; 3] = if mode == "tritanopia" {
        [[1.0, 0.0, 0.7], [0.0, 1.0, 0.7], [0.0, 0.0, 0.0]]
    } else {
        [[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [0.7, 0.0, 1.0]]
    };
    let id = |i: usize, j: usize| if i == j { 1.0f32 } else { 0.0 };
    let c: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j|
        id(i, j) + (0..3).map(|k| shift[i][k] * (id(k, j) - sim[k][j])).sum::<f32>()));
    let old = *m;
    for row in 0..5 {
        for out in 0..3 {
            m[row * 5 + out] = (0..3).map(|k| c[out][k] * old[row * 5 + k]).sum();
        }
    }
}

/// Device names of the attached displays.
pub fn displays() -> Vec<String> { gamma::displays() }

pub fn reset() {
    let mut m = [0.0; 25];
    for i in 0..5 { m[i * 6] = 1.0; }
    let _ = send(m);
    gamma::restore();
}

/// Puts back the original gamma if a previous run was killed before it could.
pub fn recover() { gamma::restore(); }

pub fn available() -> bool { worker().is_some() }

/// Display gamma ramps outlive the process, so the originals are written to disk before any change.
mod gamma {
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard};

    /// 256 red, 256 green, then 256 blue entries.
    type Saved = Vec<(String, Vec<u16>)>;

    #[repr(C)]
    struct DisplayDevice {
        cb: u32,
        name: [u16; 32],
        string: [u16; 128],
        flags: u32,
        id: [u16; 128],
        key: [u16; 128],
    }
    const ATTACHED: u32 = 0x1;
    const MIRRORING: u32 = 0x8;

    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayDevicesW(device: *const u16, index: u32, info: *mut DisplayDevice, flags: u32) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateDCW(driver: *const u16, device: *const u16, port: *const u16, mode: *const c_void) -> isize;
        fn DeleteDC(dc: isize) -> i32;
        fn GetDeviceGammaRamp(dc: isize, ramp: *mut c_void) -> i32;
        fn SetDeviceGammaRamp(dc: isize, ramp: *const c_void) -> i32;
    }

    static LOCK: Mutex<()> = Mutex::new(());
    fn lock() -> MutexGuard<'static, ()> { LOCK.lock().unwrap_or_else(|e| e.into_inner()) }

    fn file() -> PathBuf {
        PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join("gamma-original.json")
    }

    fn load() -> Saved {
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn store(saved: &Saved) -> std::io::Result<()> {
        let path = file();
        if saved.is_empty() {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        if let Some(dir) = path.parent() { std::fs::create_dir_all(dir)?; }
        std::fs::write(path, serde_json::to_vec(saved)?)
    }

    pub fn displays() -> Vec<String> {
        let mut found = Vec::new();
        for index in 0.. {
            let mut info: DisplayDevice = unsafe { std::mem::zeroed() };
            info.cb = std::mem::size_of::<DisplayDevice>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut info, 0) } == 0 { break; }
            if info.flags & ATTACHED != 0 && info.flags & MIRRORING == 0 {
                let end = info.name.iter().position(|&c| c == 0).unwrap_or(info.name.len());
                found.push(String::from_utf16_lossy(&info.name[..end]));
            }
        }
        found
    }

    fn with_dc(display: &str, f: impl FnOnce(isize) -> bool) -> bool {
        let name: Vec<u16> = display.encode_utf16().chain(Some(0)).collect();
        let dc = unsafe { CreateDCW(std::ptr::null(), name.as_ptr(), std::ptr::null(), std::ptr::null()) };
        if dc == 0 { return false; }
        let ok = f(dc);
        unsafe { DeleteDC(dc) };
        ok
    }

    fn write_ramp(display: &str, ramp: &[u16]) -> bool {
        ramp.len() == 768 && with_dc(display, |dc| unsafe { SetDeviceGammaRamp(dc, ramp.as_ptr().cast()) } != 0)
    }

    /// The gamma curve laid over the original one, so monitor calibration is kept.
    fn curve(original: &[u16], gamma: f32, brightness: f32, contrast: f32, warmth: f32) -> Vec<u16> {
        (0..768)
            .map(|n| {
                let (channel, i) = (n / 256, n % 256);
                let tint = [1.0 + 0.2 * warmth, 1.0, 1.0 - 0.2 * warmth][channel];
                let v = ((i as f32 / 255.0).powf(1.0 / gamma) - 0.5) * contrast + 0.5 + brightness;
                let at = (v * tint).clamp(0.0, 1.0) * 255.0;
                let low = (at.floor() as usize).min(255);
                let high = (low + 1).min(255);
                let part = at - low as f32;
                let base = channel * 256;
                (original[base + low] as f32 * (1.0 - part) + original[base + high] as f32 * part).round() as u16
            })
            .collect()
    }

    fn restore_locked() {
        let mut saved = load();
        // Entries that cannot be restored now (display unplugged) are kept for next time.
        saved.retain(|(display, ramp)| !write_ramp(display, ramp));
        let _ = store(&saved);
    }

    pub fn restore() {
        let _guard = lock();
        restore_locked();
    }

    pub fn set(gamma: f32, brightness: f32, contrast: f32, warmth: f32, only: &str) -> Result<(), String> {
        let gamma = gamma.clamp(0.5, 2.0);
        let _guard = lock();
        let neutral = (gamma - 1.0).abs() < 0.005 && brightness == 0.0 && contrast == 1.0 && warmth == 0.0;
        // Another display may still carry an earlier ramp.
        if !only.is_empty() { restore_locked(); }
        if neutral {
            restore_locked();
            return Ok(());
        }
        let refused = || "Windows refused the gamma change. HDR or the graphics driver may be blocking it.".to_string();
        let mut displays = displays();
        if !only.is_empty() { displays.retain(|d| d == only); }
        let mut saved = load();
        saved.retain(|(_, ramp)| ramp.len() == 768);
        for display in &displays {
            if saved.iter().any(|(name, _)| name == display) { continue; }
            let mut ramp = vec![0u16; 768];
            if with_dc(display, |dc| unsafe { GetDeviceGammaRamp(dc, ramp.as_mut_ptr().cast()) } != 0) {
                saved.push((display.clone(), ramp));
            }
        }
        store(&saved).map_err(|_| "Could not save the original display gamma, so it was not changed.".to_string())?;
        let mut done = 0;
        for display in &displays {
            if let Some((_, original)) = saved.iter().find(|(name, _)| name == display) {
                if write_ramp(display, &curve(original, gamma, brightness, contrast, warmth)) { done += 1; }
            }
        }
        if done > 0 && done == displays.len() { Ok(()) } else { Err(refused()) }
    }
}

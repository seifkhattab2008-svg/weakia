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

pub fn apply(f: &FilterSettings) -> Result<(), String> {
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
    send(m)
}

pub fn reset() {
    let mut m = [0.0; 25];
    for i in 0..5 { m[i * 6] = 1.0; }
    let _ = send(m);
}

pub fn available() -> bool { worker().is_some() }
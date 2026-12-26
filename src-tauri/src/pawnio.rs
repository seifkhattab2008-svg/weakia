//! CPU detection, the embedded PawnIO modules and installer, and the one-button driver setup.
//! Modules are LGPL-2.1 (github.com/namazso/PawnIO.Modules), signed, and shipped unmodified.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

const INSTALLER: &[u8] = include_bytes!("../../setup/PawnIO_setup.exe");

#[derive(Clone, Copy)]
pub enum Cpu {
    /// `package` is true when the CPU has a package sensor, not only per-core ones.
    Intel { package: bool },
    Amd0F { model: u32 },
    Amd10 { family: u32, model: u32 },
    Amd17,
}

impl Cpu {
    /// The signed module for this CPU. PawnIO loads it from memory, so nothing is copied to disk.
    pub fn module(self) -> &'static [u8] {
        match self {
            Cpu::Intel { .. } => include_bytes!("../../setup/IntelMSR.bin"),
            Cpu::Amd0F { .. } => include_bytes!("../../setup/AMDFamily0F.bin"),
            Cpu::Amd10 { .. } => include_bytes!("../../setup/AMDFamily10.bin"),
            Cpu::Amd17 => include_bytes!("../../setup/AMDFamily17.bin"),
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[allow(unused_unsafe)]
pub fn cpu() -> Option<Cpu> {
    use std::arch::x86_64::__cpuid;
    let v = unsafe { __cpuid(0) };
    let vendor = [v.ebx, v.edx, v.ecx].map(u32::to_le_bytes).concat();
    let signature = unsafe { __cpuid(1) }.eax;
    let base = (signature >> 8) & 0xF;
    let family = base + if base == 0xF { (signature >> 20) & 0xFF } else { 0 };
    let mut model = (signature >> 4) & 0xF;
    if base == 0x6 || base == 0xF {
        model |= ((signature >> 16) & 0xF) << 4;
    }
    match vendor.as_slice() {
        b"GenuineIntel" if v.eax >= 6 => {
            let thermal = unsafe { __cpuid(6) }.eax;
            // Bit 0: digital thermal sensor. Virtual machines usually lack it.
            (thermal & 1 != 0).then_some(Cpu::Intel { package: thermal & (1 << 6) != 0 })
        }
        b"AuthenticAMD" => match family {
            0x0F => Some(Cpu::Amd0F { model }),
            0x10..=0x16 => Some(Cpu::Amd10 { family, model }),
            0x17..=0x1A => Some(Cpu::Amd17),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn cpu() -> Option<Cpu> { None }

/// Tdie = Tctl + offset. Only a few early Ryzen parts differ (same table as Linux k10temp).
#[cfg(target_arch = "x86_64")]
#[allow(unused_unsafe)]
pub fn tdie_offset() -> f64 {
    use std::arch::x86_64::__cpuid;
    let mut name = Vec::new();
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        let r = unsafe { __cpuid(leaf) };
        for register in [r.eax, r.ebx, r.ecx, r.edx] {
            name.extend_from_slice(&register.to_le_bytes());
        }
    }
    let name = String::from_utf8_lossy(&name);
    let has = |part: &str| name.contains(part);
    if has("1600X") || has("1700X") || has("1800X") { -20.0 }
    else if has("2700X") { -10.0 }
    else if has("Threadripper 19") || has("Threadripper 29") { -27.0 }
    else { 0.0 }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn tdie_offset() -> f64 { 0.0 }

struct Shared {
    /// Result of the latest reading; None until the sampler has run.
    reading: Option<Result<(), &'static str>>,
    /// Windows error code of the last failed driver call.
    detail: Option<String>,
    /// Why the last setup failed.
    message: Option<String>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { reading: None, detail: None, message: None });
static BUSY: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU32 = AtomicU32::new(0);

fn shared() -> MutexGuard<'static, Shared> { SHARED.lock().unwrap_or_else(|e| e.into_inner()) }

/// Changes after a setup, which tells the sampler to open the driver again.
pub fn generation() -> u32 { GENERATION.load(Ordering::SeqCst) }
pub fn report(reading: Result<(), &'static str>) { shared().reading = Some(reading); }
pub fn set_detail(detail: String) { shared().detail = Some(detail); }

fn program_files() -> Option<PathBuf> { std::env::var_os("ProgramFiles").map(PathBuf::from) }

/// Only an administrator-writable folder is trusted: the app loads this DLL while elevated.
pub fn library() -> Option<PathBuf> {
    program_files().map(|p| p.join("PawnIO").join("PawnIOLib.dll")).filter(|p| p.is_file())
}

fn install() -> Result<(), String> {
    let prepare = |e: std::io::Error| format!("Could not prepare the PawnIO installer: {e}");
    // Under Program Files, so a non-elevated process cannot swap the file before it runs.
    let folder = program_files()
        .ok_or("Could not prepare the PawnIO installer: ProgramFiles")?
        .join("weakia-pawnio-setup");
    std::fs::create_dir_all(&folder).map_err(prepare)?;
    let exe = folder.join("PawnIO_setup.exe");
    std::fs::write(&exe, INSTALLER).map_err(prepare)?;
    let status = std::process::Command::new(&exe).args(["-install", "-silent"]).status();
    let _ = std::fs::remove_file(&exe);
    let _ = std::fs::remove_dir(&folder);
    match status.map_err(prepare)?.code() {
        Some(0) => Ok(()),
        Some(3010) => Err("Restart Windows to finish installing PawnIO.".into()),
        code => Err(format!("PawnIO setup failed (code {}).", code.unwrap_or(-1))),
    }
}

/// Needs an elevated process. Runs in the background; the UI polls the status.
fn start_install() {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    shared().message = None;
    std::thread::spawn(|| {
        let result = install();
        {
            let mut s = shared();
            s.message = result.err();
            s.reading = None;
        }
        GENERATION.fetch_add(1, Ordering::SeqCst);
        BUSY.store(false, Ordering::SeqCst);
    });
}

fn pending() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join("pawnio.pending")
}

/// Finishes a setup that was requested before the app restarted as administrator.
pub fn resume_setup() {
    let requested = std::fs::remove_file(pending()).is_ok();
    if requested && crate::admin::is_elevated() && library().is_none() {
        start_install();
    }
}

#[derive(Serialize)]
pub struct Status {
    state: &'static str,
    detail: Option<String>,
    message: Option<String>,
    installed: bool,
}

#[tauri::command]
pub async fn cpu_temp_status() -> Result<Status, String> {
    let s = shared();
    let state = if BUSY.load(Ordering::SeqCst) {
        "installing"
    } else if cpu().is_none() {
        "CPU not supported"
    } else {
        match s.reading {
            None => "starting",
            Some(Ok(())) => "ok",
            Some(Err(why)) => why,
        }
    };
    Ok(Status { state, detail: s.detail.clone(), message: s.message.clone(), installed: library().is_some() })
}

/// The single button. Not elevated: restart through one Windows prompt and continue there.
#[tauri::command]
pub async fn cpu_temp_setup(app: tauri::AppHandle) -> Result<(), String> {
    if crate::admin::is_elevated() {
        start_install();
        return Ok(());
    }
    let flag = pending();
    if let Some(folder) = flag.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    std::fs::write(&flag, b"1").map_err(|e| e.to_string())?;
    if !crate::admin::relaunch_elevated() {
        let _ = std::fs::remove_file(&flag);
        return Err("Administrator permission was declined.".into());
    }
    app.exit(0);
    Ok(())
}

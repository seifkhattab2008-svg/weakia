//! CPU temperature through the signed PawnIO driver (https://pawnio.eu) and the module for this CPU.
//! WinRing0 is not used: Windows 11 blocks it as vulnerable. Needs PawnIO installed and administrator.
//! Register formulas follow LibreHardwareMonitor and the Linux coretemp and k10temp drivers.

use crate::pawnio::{self, Cpu};
use std::ffi::c_void;
use windows::core::{s, HSTRING, PCSTR, HRESULT};
use windows::Win32::Foundation::{HANDLE, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

type Open = unsafe extern "system" fn(*mut HANDLE) -> HRESULT;
type Load = unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT;
type Execute = unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> HRESULT;
type Close = unsafe extern "system" fn(HANDLE) -> HRESULT;

// Intel MSRs
const THERM_STATUS: u64 = 0x19C;
const THERM_PACKAGE: u64 = 0x1B1;
const TEMPERATURE_TARGET: u64 = 0x1A2;
const PERF_STATUS: u64 = 0x198;
const RAPL_POWER_UNIT: u64 = 0x606;
const PKG_POWER_LIMIT: u64 = 0x610;
// AMD
const NB_REPORTED_TEMP: u64 = 0xA4;
const SMU_REPORTED_TEMP: u64 = 0xD820_0CA4;
const SMN_REPORTED_TEMP: u64 = 0x0005_9800;

/// The AMD readers share PCI index/data registers; this mutex name is shared with other monitor tools.
struct PciLock(isize);

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(security: *const c_void, owner: i32, name: *const u16) -> isize;
    fn WaitForSingleObject(handle: isize, ms: u32) -> u32;
    fn ReleaseMutex(handle: isize) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

impl PciLock {
    fn acquire() -> Option<PciLock> {
        let name: Vec<u16> = "Global\\Access_PCI".encode_utf16().chain(Some(0)).collect();
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle == 0 {
            return None;
        }
        // 0 = acquired, 0x80 = the previous owner exited without releasing.
        match unsafe { WaitForSingleObject(handle, 50) } {
            0 | 0x80 => Some(PciLock(handle)),
            _ => {
                unsafe { CloseHandle(handle) };
                None
            }
        }
    }
}

impl Drop for PciLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

pub struct Msr {
    handle: HANDLE,
    execute: Execute,
    close: Close,
    cpu: Cpu,
    tdie_offset: f64,
}

unsafe fn symbol(dll: HMODULE, name: PCSTR) -> Option<*const c_void> {
    GetProcAddress(dll, name).map(|f| f as *const c_void)
}

fn plausible(temp: f64) -> Option<f64> {
    (1.0..150.0).contains(&temp).then_some(temp)
}

impl Msr {
    /// The error is a short state key shown in the UI.
    pub fn open() -> Result<Msr, &'static str> {
        let cpu = pawnio::cpu().ok_or("CPU not supported")?;
        if !crate::admin::is_elevated() {
            return Err("requires admin");
        }
        let library = HSTRING::from(pawnio::library().ok_or("needs PawnIO")?.as_os_str());
        unsafe {
            let dll = LoadLibraryW(&library).map_err(|_| "needs PawnIO")?;
            let open: Open = std::mem::transmute(symbol(dll, s!("pawnio_open")).ok_or("driver error")?);
            let load: Load = std::mem::transmute(symbol(dll, s!("pawnio_load")).ok_or("driver error")?);
            let execute: Execute = std::mem::transmute(symbol(dll, s!("pawnio_execute")).ok_or("driver error")?);
            let close: Close = std::mem::transmute(symbol(dll, s!("pawnio_close")).ok_or("driver error")?);
            let mut handle = HANDLE::default();
            let opened = open(&mut handle);
            if opened.is_err() {
                pawnio::set_detail(format!("0x{:08X}", opened.0));
                return Err("driver error");
            }
            let msr = Msr { handle, execute, close, cpu, tdie_offset: pawnio::tdie_offset() };
            let module = cpu.module();
            let loaded = load(msr.handle, module.as_ptr(), module.len());
            if loaded.is_err() {
                pawnio::set_detail(format!("0x{:08X}", loaded.0));
                return Err("driver error");
            }
            Ok(msr)
        }
    }

    fn call(&self, function: PCSTR, input: &[u64]) -> Option<u64> {
        let (mut out, mut returned) = (0u64, 0usize);
        let hr = unsafe { (self.execute)(self.handle, function, input.as_ptr(), input.len(), &mut out, 1, &mut returned) };
        (hr.is_ok() && returned >= 1).then_some(out)
    }

    fn read(&self, register: u64) -> Option<u64> {
        self.call(s!("ioctl_read_msr"), &[register])
    }

    pub fn source(&self) -> &'static str {
        match self.cpu {
            Cpu::Intel { .. } => "CPU package (MSR)",
            Cpu::Amd0F { .. } => "CPU core (AMD THERMTRIP)",
            Cpu::Amd10 { .. } => "CPU Tctl (AMD)",
            Cpu::Amd17 => "CPU Tdie (AMD SMN)",
        }
    }

    /// CPU temperature in °C.
    pub fn package_temp(&self) -> Option<f64> {
        match self.cpu {
            Cpu::Intel { package } => {
                let status = self.read(if package { THERM_PACKAGE } else { THERM_STATUS })?;
                if status & (1 << 31) == 0 {
                    return None;
                }
                let tj_max = (self.read(TEMPERATURE_TARGET)? >> 16) & 0xFF;
                let below = (status >> 16) & 0x7F;
                (tj_max > 0).then(|| tj_max as f64 - below as f64).and_then(plausible)
            }
            Cpu::Amd0F { model } => {
                let late = model >= 0x69 && ![0xC1, 0x6C, 0x7C].contains(&model);
                let offset = if late { -28.0 } else { -49.0 };
                let _lock = PciLock::acquire()?;
                // Hotter of the two sensors; a single-core part fails the range check on one.
                (0..2u64)
                    .filter_map(|core| self.call(s!("ioctl_get_thermtrip"), &[0, core]))
                    .filter_map(|v| plausible(((v >> 16) & 0xFF) as f64 + offset))
                    .reduce(f64::max)
            }
            Cpu::Amd10 { family, model } => {
                let _lock = PciLock::acquire()?;
                let raw = if family == 0x15 && (0x60..=0x7F).contains(&model) {
                    self.call(s!("ioctl_read_smu"), &[SMU_REPORTED_TEMP])?
                } else {
                    self.call(s!("ioctl_read_miscctl"), &[0, NB_REPORTED_TEMP])?
                };
                let mut temp = ((raw >> 21) & 0x7FF) as f64 * 0.125;
                if family >= 0x15 && raw & 0x30000 == 0x30000 {
                    temp -= 49.0;
                }
                plausible(temp)
            }
            Cpu::Amd17 => {
                let _lock = PciLock::acquire()?;
                let raw = self.call(s!("ioctl_read_smn"), &[SMN_REPORTED_TEMP])?;
                let mut temp = ((raw >> 21) & 0x7FF) as f64 * 0.125;
                if raw & 0x80000 != 0 || raw & 0x30000 == 0x30000 {
                    temp -= 49.0;
                }
                plausible(temp + self.tdie_offset)
            }
        }
    }

    /// (thermal, power limit) status of the package. Intel only.
    pub fn throttle(&self) -> Option<(bool, bool)> {
        if !matches!(self.cpu, Cpu::Intel { package: true }) {
            return None;
        }
        let status = self.read(THERM_PACKAGE)?;
        Some((status & 1 != 0, status & (1 << 10) != 0))
    }

    /// (PL1, PL2) in watts. Intel only, and absent if the module refuses the register.
    pub fn power_limits(&self) -> Option<(f64, f64)> {
        if !matches!(self.cpu, Cpu::Intel { .. }) {
            return None;
        }
        let unit = 1.0 / (1u64 << (self.read(RAPL_POWER_UNIT)? & 0xF)) as f64;
        let limits = self.read(PKG_POWER_LIMIT)?;
        let watts = |shift: u32| ((limits >> shift) & 0x7FFF) as f64 * unit;
        (watts(0) > 0.0 && watts(32) > 0.0).then(|| (watts(0), watts(32)))
    }

    /// Intel only; AMD has no equivalent register.
    pub fn voltage(&self) -> Option<f64> {
        if !matches!(self.cpu, Cpu::Intel { .. }) {
            return None;
        }
        let v = ((self.read(PERF_STATUS)? >> 32) & 0xFFFF) as f64 / 8192.0;
        (0.2..2.0).contains(&v).then_some(v)
    }
}

impl Drop for Msr {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.close)(self.handle);
        }
    }
}

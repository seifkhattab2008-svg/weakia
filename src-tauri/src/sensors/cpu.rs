use super::msr::Msr;
use super::pdh::Query;
use super::{reg_dword, reg_string, CpuSnapshot, Tracker};
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPower {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle: u32,
    current_idle: u32,
}

#[link(name = "powrprof")]
extern "system" {
    fn CallNtPowerInformation(level: i32, input: *const c_void, input_len: u32, output: *mut c_void, output_len: u32) -> i32;
}

pub struct CpuSampler {
    name: String,
    cores: u32,
    threads: u32,
    pub base_mhz: Option<u32>,
    pub arch: &'static str,
    times: Option<(u64, u64)>,
    query: Query,
    utility: Option<isize>,
    performance: Option<isize>,
    thermal: Option<isize>,
    energy: Option<isize>,
    msr: Result<Msr, &'static str>,
    msr_generation: u32,
}

fn filetime(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn core_count() -> u32 {
    unsafe {
        let mut len = 0u32;
        let _ = GetLogicalProcessorInformation(None, &mut len);
        let item = std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
        let mut buf: Vec<SYSTEM_LOGICAL_PROCESSOR_INFORMATION> = vec![std::mem::zeroed(); len as usize / item];
        if GetLogicalProcessorInformation(Some(buf.as_mut_ptr()), &mut len).is_err() {
            return 0;
        }
        buf.iter().filter(|i| i.Relationship == RelationProcessorCore).count() as u32
    }
}

fn arch() -> &'static str {
    let mut info = SYSTEM_INFO::default();
    let id = unsafe {
        GetNativeSystemInfo(&mut info);
        info.Anonymous.Anonymous.wProcessorArchitecture.0
    };
    match id {
        0 => "x86",
        9 => "x64",
        12 => "ARM64",
        _ => "unknown",
    }
}

impl CpuSampler {
    pub fn new() -> Self {
        let key = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
        let query = Query::new();
        let utility = query.add("\\Processor Information(*)\\% Processor Utility");
        let performance = query.add("\\Processor Information(*)\\% Processor Performance");
        let thermal = query.add("\\Thermal Zone Information(*)\\Temperature");
        // Energy Meter exposes the RAPL package rail, unlike whole-system power meters.
        let energy = query.add("\\Energy Meter(*)\\Power");
        query.collect();
        CpuSampler {
            name: reg_string(key, w!("ProcessorNameString")),
            cores: core_count(),
            threads: std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(0),
            base_mhz: reg_dword(key, w!("~MHz")),
            arch: arch(),
            times: None,
            query,
            utility,
            performance,
            thermal,
            energy,
            msr: Msr::open(),
            msr_generation: crate::pawnio::generation(),
        }
    }

    fn system_times(&mut self) -> Option<f64> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
        let now = (filetime(idle), filetime(kernel) + filetime(user));
        let prev = self.times.replace(now)?;
        let total = now.1.checked_sub(prev.1).filter(|&t| t > 0)?;
        let idle = now.0.saturating_sub(prev.0);
        Some((total.saturating_sub(idle) as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
    }

    fn power_mhz(&self) -> Option<f64> {
        let mut info = vec![ProcessorPower::default(); self.threads as usize];
        let bytes = std::mem::size_of_val(info.as_slice()) as u32;
        // 11 = ProcessorInformation
        let status = unsafe { CallNtPowerInformation(11, std::ptr::null(), 0, info.as_mut_ptr().cast(), bytes) };
        (status == 0 && !info.is_empty()).then(|| info.iter().map(|p| p.current_mhz as f64).sum::<f64>() / info.len() as f64)
    }

    pub fn sample(&mut self, track: &mut Tracker) -> CpuSnapshot {
        self.query.collect();
        let times = self.system_times();
        let utility = self.query.values(self.utility);
        let mut cores: Vec<((u32, u32), f32)> = utility
            .iter()
            .filter_map(|(name, v)| {
                let (group, index) = name.split_once(',')?;
                Some(((group.parse().ok()?, index.parse().ok()?), v.clamp(0.0, 100.0) as f32))
            })
            .collect();
        cores.sort_by_key(|c| c.0);
        let total = utility.iter().find(|(n, _)| n == "_Total").map(|(_, v)| v.clamp(0.0, 100.0));
        let (usage, usage_source) = match total {
            Some(v) => (Some(v), "PDH"),
            None => (times, "Windows"),
        };

        let performance = self.query.values(self.performance).into_iter().find(|(n, _)| n == "_Total").map(|(_, v)| v);
        let (clock, clock_source) = match (performance, self.base_mhz) {
            (Some(p), Some(base)) if p > 0.0 => (Some(p / 100.0 * base as f64), "PDH"),
            _ => (self.power_mhz(), "Windows"),
        };

        // Open the driver again after a setup, without restarting the app.
        let generation = crate::pawnio::generation();
        if generation != self.msr_generation {
            self.msr_generation = generation;
            self.msr = Msr::open();
        }
        let die = self.msr.as_ref().ok().and_then(Msr::package_temp);
        crate::pawnio::report(match (&self.msr, die) {
            (Ok(_), Some(_)) => Ok(()),
            (Ok(_), None) => Err("no reading"),
            (Err(why), _) => Err(*why),
        });
        let die_source = self.msr.as_ref().map_or("CPU", Msr::source);
        // Fallback only. Thermal zones report Kelvin and are not guaranteed to be the CPU die.
        let (temp, temp_source) = match die {
            Some(t) => (Some(t), die_source),
            None => (
                self.query.values(self.thermal).into_iter().map(|(_, k)| k - 273.15).filter(|c| (1.0..150.0).contains(c)).reduce(f64::max),
                "Thermal zone",
            ),
        };
        let voltage = self.msr.as_ref().ok().and_then(Msr::voltage);
        let power = self
            .query
            .values(self.energy)
            .into_iter()
            .filter(|(n, _)| n.to_ascii_uppercase().ends_with("_PKG"))
            .map(|(_, milliwatts)| milliwatts / 1000.0)
            .reduce(|a, b| a + b)
            .filter(|&p| p > 0.0);

        let mut temp = track.read("cpu.temp", temp, "°C", temp_source);
        if temp.value.is_none() {
            temp.source = self.msr.as_ref().err().copied().unwrap_or("driver error");
        }

        CpuSnapshot {
            name: self.name.clone(),
            cores: self.cores,
            threads: self.threads,
            usage: track.read("cpu.usage", usage, "%", usage_source),
            per_core: cores.into_iter().map(|c| c.1).collect(),
            temp,
            power: track.read("cpu.power", power, "W", "Energy Meter"),
            voltage: track.read("cpu.voltage", voltage, "V", "CPU (MSR)"),
            clock_mhz: track.read("cpu.clock", clock, "MHz", clock_source),
            throttle: self.msr.as_ref().ok().and_then(Msr::throttle),
            limits: self.msr.as_ref().ok().and_then(Msr::power_limits),
        }
    }
}
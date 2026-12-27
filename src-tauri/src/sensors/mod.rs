pub mod battery;
pub mod cpu;
pub mod disk;
mod extra;
pub mod fps;
pub mod gpu;
pub mod memory;
mod msr;
pub mod net;
mod pdh;

use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Reading { pub value: Option<f64>, pub unit: &'static str, pub min: Option<f64>, pub max: Option<f64>, pub source: &'static str }

#[derive(Clone, Debug, Default, Serialize)]
pub struct Snapshot {
    pub ts_ms: u64,
    /// Filled for the overlay only, while a session runs.
    pub session_s: Option<u64>,
    /// Filled for the overlay only, just after an alert fires.
    pub alert: Option<&'static str>,
    pub fps: Reading, pub frametime: Reading,
    pub cpu: CpuSnapshot, pub gpus: Vec<GpuSnapshot>,
    pub ram_used_mb: Reading, pub ram_total_mb: f64,
    pub vram_used_mb: Reading, pub vram_total_mb: f64,
    /// Further metrics by id, and the display text of those that are not plain numbers.
    pub extra: BTreeMap<&'static str, Reading>,
    pub texts: BTreeMap<&'static str, String>,
    /// Largest programs by private memory (MB) and processor time (%).
    pub top_ram: Vec<(String, f64)>,
    pub top_cpu: Vec<(String, f64)>,
    pub disks: Vec<DiskInfo>, pub nets: Vec<NetInfo>, pub battery: BatteryInfo,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CpuSnapshot { pub name: String, pub cores: u32, pub threads: u32, pub usage: Reading, pub per_core: Vec<f32>, pub temp: Reading, pub power: Reading, pub voltage: Reading, pub clock_mhz: Reading,
    /// (thermal, power limit) flags, and (PL1, PL2) in watts. Intel only.
    pub throttle: Option<(bool, bool)>, pub limits: Option<(f64, f64)> }

#[derive(Clone, Debug, Default, Serialize)]
pub struct GpuSnapshot { pub voltage: Reading, pub index: u32, pub name: String, pub vendor: String, pub usage: Reading, pub temp: Reading, pub power: Reading, pub clock_mhz: Reading, pub mem_clock_mhz: Reading, pub vram_used_mb: Reading, pub vram_total_mb: f64, pub fan_pct: Reading, pub driver: String, pub throttle_bits: Option<u64> }

#[derive(Clone, Debug, Default, Serialize)]
pub struct DiskInfo { pub power_on_hours: Option<u64>, pub temp_c: Option<f64>, pub wear_pct: Option<u8>, pub link: String, pub mount: String, pub label: String, pub fs: String, pub total_gb: f64, pub free_gb: f64, pub model: String, pub kind: String }

#[derive(Clone, Debug, Default, Serialize)]
pub struct NetInfo { pub name: String, pub kind: String, pub link_mbps: Option<f64>, pub ipv4: String, pub down_bps: f64, pub up_bps: f64 }

#[derive(Clone, Debug, Default, Serialize)]
pub struct BatteryInfo { pub present: bool, pub percent: Reading, pub state: String, pub minutes_left: Option<u32>, pub health_pct: Option<f64> }

/// Device detail that is not part of the shared Snapshot type.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Extras {
    pub arch: &'static str,
    pub base_mhz: Option<u32>,
    pub memory: memory::MemoryInfo,
    pub adapters: Vec<gpu::AdapterInfo>,
    pub net_totals: Vec<net::NetTotal>,
}

impl Snapshot {
    /// The adapter at `index`, or the first one if that index no longer exists.
    pub fn gpu(&self, index: u32) -> Option<&GpuSnapshot> {
        self.gpus.get(index as usize).or_else(|| self.gpus.first())
    }
    /// The adapter with the most dedicated memory.
    pub fn primary_gpu(&self) -> Option<&GpuSnapshot> {
        self.gpus.iter().max_by(|a, b| a.vram_total_mb.total_cmp(&b.vram_total_mb))
    }
}

pub(crate) fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub(crate) fn reg_string(key: PCWSTR, value: PCWSTR) -> String {
    let mut buf = [0u16; 256];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let err = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    if err.0 == 0 { wide_to_string(&buf).trim().to_string() } else { String::new() }
}

pub(crate) fn reg_dword(key: PCWSTR, value: PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut size = 4u32;
    let err = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_DWORD, None, Some((&mut data as *mut u32).cast()), Some(&mut size)) };
    (err.0 == 0).then_some(data)
}

#[derive(Default)]
pub(crate) struct Tracker(HashMap<String, (f64, f64)>);

impl Tracker {
    pub fn read(&mut self, key: &str, value: Option<f64>, unit: &'static str, source: &'static str) -> Reading {
        if let Some(v) = value {
            let e = self.0.entry(key.to_string()).or_insert((v, v));
            e.0 = e.0.min(v);
            e.1 = e.1.max(v);
        }
        let range = self.0.get(key);
        Reading { value, unit, min: range.map(|r| r.0), max: range.map(|r| r.1), source: if value.is_some() { source } else { "" } }
    }
}

struct Shared {
    data: Mutex<(Snapshot, Extras)>,
    interval: Mutex<u64>,
    wake: Condvar,
    reset: AtomicBool,
    fps: Mutex<fps::FpsSampler>,
    /// Who needs ETW: the overlay, the session engine.
    wanted: [AtomicBool; 2],
}

#[derive(Clone)]
pub struct SensorHub {
    shared: Arc<Shared>,
}

impl SensorHub {
    pub fn start(interval_ms: u64) -> SensorHub {
        let shared = Arc::new(Shared {
            data: Mutex::new(Default::default()),
            interval: Mutex::new(interval_ms.clamp(100, 5000)),
            wake: Condvar::new(),
            reset: AtomicBool::new(false),
            fps: Default::default(),
            wanted: Default::default(),
        });
        let s = shared.clone();
        std::thread::spawn(move || {
            let mut sampler = Sampler::new();
            loop {
                if s.reset.swap(false, Ordering::SeqCst) {
                    sampler.track = Tracker::default();
                }
                let (rate, note) = {
                    let mut fps = s.fps.lock();
                    (fps.foreground_fps(), fps.status())
                };
                let mut data = sampler.sample(rate);
                if rate.is_none() {
                    data.0.fps.source = note;
                    data.0.frametime.source = note;
                }
                *s.data.lock() = data;
                let mut interval = s.interval.lock();
                let wait = Duration::from_millis(*interval);
                s.wake.wait_for(&mut interval, wait);
            }
        });
        SensorHub { shared }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.data.lock().0.clone()
    }

    pub fn extras(&self) -> Extras {
        self.shared.data.lock().1.clone()
    }

    pub fn gpu(&self, index: u32) -> Option<GpuSnapshot> {
        self.shared.data.lock().0.gpu(index).cloned()
    }

    /// Runs the ETW session only while something shows FPS.
    pub fn set_fps_active(&self, on: bool) {
        self.want_fps(0, on);
    }

    pub fn set_session_fps(&self, on: bool) {
        self.want_fps(1, on);
    }

    fn want_fps(&self, who: usize, on: bool) {
        let mut fps = self.shared.fps.lock();
        self.shared.wanted[who].store(on, Ordering::SeqCst);
        if self.shared.wanted.iter().any(|w| w.load(Ordering::SeqCst)) { fps.start() } else { fps.stop() }
    }

    pub fn frames_since(&self, pid: u32, after: u64, out: &mut Vec<u64>) {
        self.shared.fps.lock().frames_since(pid, after, out);
    }

    pub fn set_interval(&self, ms: u64) {
        let mut interval = self.shared.interval.lock();
        let ms = ms.clamp(100, 5000);
        if *interval != ms {
            *interval = ms;
            self.shared.wake.notify_all();
        }
    }

    pub fn reset_extremes(&self) {
        self.shared.reset.store(true, Ordering::SeqCst);
        self.shared.wake.notify_all();
    }
}

struct Sampler {
    track: Tracker,
    cpu: cpu::CpuSampler,
    gpu: gpu::GpuSampler,
    modules: (Option<u16>, String),
    disks: disk::DiskSampler,
    net: net::NetSampler,
    battery: battery::BatterySampler,
    extra: extra::ExtraSampler,
}

impl Sampler {
    fn new() -> Self {
        Sampler {
            track: Tracker::default(),
            cpu: cpu::CpuSampler::new(),
            gpu: gpu::GpuSampler::new(),
            modules: memory::modules(),
            disks: Default::default(),
            net: Default::default(),
            battery: Default::default(),
            extra: extra::ExtraSampler::new(),
        }
    }

    fn sample(&mut self, rate: Option<f64>) -> (Snapshot, Extras) {
        let cpu = self.cpu.sample(&mut self.track);
        let gpus = self.gpu.sample(&mut self.track);
        let memory = memory::sample(&self.modules);
        let (nets, net_totals) = self.net.sample();
        let mut snap = Snapshot {
            ts_ms: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
            fps: self.track.read("fps", rate, "fps", "ETW DXGI"),
            frametime: self.track.read("frametime", rate.map(|r| 1000.0 / r), "ms", "ETW DXGI"),
            cpu,
            gpus,
            ram_used_mb: self.track.read("ram", memory.used_mb, "MB", "Windows"),
            ram_total_mb: memory.total_mb,
            disks: self.disks.sample(),
            nets,
            battery: self.battery.sample(&mut self.track),
            ..Default::default()
        };
        if let Some(g) = snap.primary_gpu().cloned() {
            snap.vram_used_mb = g.vram_used_mb;
            snap.vram_total_mb = g.vram_total_mb;
        }
        self.extra.add(&mut snap, &mut self.track);
        let extras = Extras { arch: self.cpu.arch, base_mhz: self.cpu.base_mhz, memory, adapters: self.gpu.adapters(), net_totals };
        (snap, extras)
    }
}
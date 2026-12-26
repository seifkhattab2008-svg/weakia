pub mod fps;

use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;
use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::AF_INET;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Reading { pub value: Option<f64>, pub unit: &'static str, pub min: Option<f64>, pub max: Option<f64>, pub source: &'static str }

#[derive(Clone, Debug, Default, Serialize)]
pub struct Snapshot {
    pub ts_ms: u64,
    pub fps: Reading, pub frametime: Reading,
    pub cpu: CpuSnapshot, pub gpus: Vec<GpuSnapshot>,
    pub ram_used_mb: Reading, pub ram_total_mb: f64,
    pub vram_used_mb: Reading, pub vram_total_mb: f64,
    pub disks: Vec<DiskInfo>, pub nets: Vec<NetInfo>, pub battery: BatteryInfo,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CpuSnapshot { pub name: String, pub cores: u32, pub threads: u32, pub usage: Reading, pub per_core: Vec<f32>, pub temp: Reading, pub power: Reading, pub voltage: Reading, pub clock_mhz: Reading }

#[derive(Clone, Debug, Default, Serialize)]
pub struct GpuSnapshot { pub index: u32, pub name: String, pub vendor: String, pub usage: Reading, pub temp: Reading, pub power: Reading, pub clock_mhz: Reading, pub mem_clock_mhz: Reading, pub vram_used_mb: Reading, pub vram_total_mb: f64, pub fan_pct: Reading, pub driver: String }

#[derive(Clone, Debug, Default, Serialize)]
pub struct DiskInfo { pub mount: String, pub label: String, pub fs: String, pub total_gb: f64, pub free_gb: f64, pub model: String, pub kind: String }

#[derive(Clone, Debug, Default, Serialize)]
pub struct NetInfo { pub name: String, pub kind: String, pub link_mbps: Option<f64>, pub ipv4: String, pub down_bps: f64, pub up_bps: f64 }

#[derive(Clone, Debug, Default, Serialize)]
pub struct BatteryInfo { pub present: bool, pub percent: Reading, pub state: String, pub minutes_left: Option<u32>, pub health_pct: Option<f64> }

struct Shared {
    snap: Mutex<Snapshot>,
    interval: Mutex<u64>,
    wake: Condvar,
}

#[derive(Clone)]
pub struct SensorHub {
    shared: Arc<Shared>,
}

impl SensorHub {
    pub fn start(interval_ms: u64) -> SensorHub {
        let shared = Arc::new(Shared {
            snap: Mutex::new(Snapshot::default()),
            interval: Mutex::new(interval_ms.clamp(100, 5000)),
            wake: Condvar::new(),
        });
        let s = shared.clone();
        std::thread::spawn(move || {
            let mut sampler = Sampler::new();
            loop {
                let snap = sampler.sample();
                *s.snap.lock() = snap;
                let mut interval = s.interval.lock();
                let wait = Duration::from_millis(*interval);
                s.wake.wait_for(&mut interval, wait);
            }
        });
        SensorHub { shared }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.snap.lock().clone()
    }

    pub fn set_interval(&self, ms: u64) {
        let mut interval = self.shared.interval.lock();
        let ms = ms.clamp(100, 5000);
        if *interval != ms {
            *interval = ms;
            self.shared.wake.notify_all();
        }
    }
}

#[derive(Default)]
struct Tracker(HashMap<String, (f64, f64)>);

impl Tracker {
    fn read(&mut self, key: &str, value: Option<f64>, unit: &'static str, source: &'static str) -> Reading {
        if let Some(v) = value {
            let e = self.0.entry(key.to_string()).or_insert((v, v));
            e.0 = e.0.min(v);
            e.1 = e.1.max(v);
        }
        let range = self.0.get(key);
        Reading { value, unit, min: range.map(|r| r.0), max: range.map(|r| r.1), source: if value.is_some() { source } else { "" } }
    }
}

struct Adapter {
    name: String,
    vendor_id: u32,
    vram_mb: f64,
    nvml_index: Option<u32>,
}

struct Sampler {
    track: Tracker,
    cpu_name: String,
    cores: u32,
    threads: u32,
    times: Option<(u64, u64)>,
    nvml: Option<Nvml>,
    adapters: Vec<Adapter>,
    net_prev: HashMap<String, (u64, u64, Instant)>,
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn filetime(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn cpu_name() -> String {
    let mut buf = [0u16; 256];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
            w!("ProcessorNameString"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if err.0 == 0 { wide_to_string(&buf).trim().to_string() } else { String::new() }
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

fn adapters(nvml: Option<&Nvml>) -> Vec<Adapter> {
    let mut out = Vec::new();
    let mut used = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = adapter.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let mut nvml_index = None;
            if let (0x10DE, Some(n)) = (d.VendorId, nvml) {
                for k in 0..n.device_count().unwrap_or(0) {
                    let same = n.device_by_index(k).and_then(|dev| dev.pci_info()).map(|p| p.pci_device_id >> 16 == d.DeviceId).unwrap_or(false);
                    if same && !used.contains(&k) {
                        used.push(k);
                        nvml_index = Some(k);
                        break;
                    }
                }
            }
            out.push(Adapter {
                name: wide_to_string(&d.Description),
                vendor_id: d.VendorId,
                vram_mb: d.DedicatedVideoMemory as f64 / 1_048_576.0,
                nvml_index,
            });
        }
    }
    out
}

fn disks() -> Vec<DiskInfo> {
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let mount = format!("{}:\\", (b'A' + i) as char);
        let root: Vec<u16> = mount.encode_utf16().chain(Some(0)).collect();
        let root = PCWSTR(root.as_ptr());
        unsafe {
            let kind = match GetDriveTypeW(root) {
                2 => "removable",
                3 => "fixed",
                6 => "ramdisk",
                _ => continue,
            };
            let (mut total, mut free) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(root, None, Some(&mut total), Some(&mut free)).is_err() {
                continue;
            }
            let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
            let _ = GetVolumeInformationW(root, Some(&mut label), None, None, None, Some(&mut fs));
            out.push(DiskInfo {
                mount: mount.clone(),
                label: wide_to_string(&label),
                fs: wide_to_string(&fs),
                total_gb: total as f64 / 1_073_741_824.0,
                free_gb: free as f64 / 1_073_741_824.0,
                model: String::new(),
                kind: kind.into(),
            });
        }
    }
    out
}

fn nets(prev: &mut HashMap<String, (u64, u64, Instant)>) -> Vec<NetInfo> {
    let mut out = Vec::new();
    let mut size = 32_768u32;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut buf = vec![0u64; size as usize / 8 + 1];
    unsafe {
        let mut rc = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut size);
        if rc == 111 {
            buf = vec![0u64; size as usize / 8 + 1];
            rc = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut size);
        }
        if rc != 0 {
            return out;
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = &*p;
            p = a.Next;
            // 24 is the loopback interface type; status 1 means up.
            if a.IfType == 24 || a.OperStatus.0 != 1 {
                continue;
            }
            let name = a.FriendlyName.to_string().unwrap_or_default();
            let mut ipv4 = String::new();
            let ua = a.FirstUnicastAddress;
            if !ua.is_null() && !(*ua).Address.lpSockaddr.is_null() {
                let d = (*(*ua).Address.lpSockaddr).sa_data;
                ipv4 = format!("{}.{}.{}.{}", d[2] as u8, d[3] as u8, d[4] as u8, d[5] as u8);
            }
            let mut row: MIB_IF_ROW2 = std::mem::zeroed();
            row.InterfaceLuid = a.Luid;
            let (mut down, mut up) = (0.0, 0.0);
            if GetIfEntry2(&mut row).0 == 0 {
                let now = Instant::now();
                if let Some((i, o, t)) = prev.insert(name.clone(), (row.InOctets, row.OutOctets, now)) {
                    let secs = now.duration_since(t).as_secs_f64().max(0.001);
                    down = row.InOctets.saturating_sub(i) as f64 * 8.0 / secs;
                    up = row.OutOctets.saturating_sub(o) as f64 * 8.0 / secs;
                }
            }
            let speed = a.TransmitLinkSpeed;
            out.push(NetInfo {
                name,
                kind: match a.IfType { 6 => "ethernet", 71 => "wifi", _ => "other" }.into(),
                link_mbps: (speed > 0 && speed != u64::MAX).then(|| speed as f64 / 1e6),
                ipv4,
                down_bps: down,
                up_bps: up,
            });
        }
    }
    out
}

impl Sampler {
    fn new() -> Self {
        let nvml = Nvml::init().ok();
        let adapters = adapters(nvml.as_ref());
        Sampler {
            track: Tracker::default(),
            cpu_name: cpu_name(),
            cores: core_count(),
            threads: std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(0),
            times: None,
            nvml,
            adapters,
            net_prev: HashMap::new(),
        }
    }

    fn cpu_usage(&mut self) -> Option<f64> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
        let now = (filetime(idle), filetime(kernel) + filetime(user));
        let prev = self.times.replace(now)?;
        let total = now.1.checked_sub(prev.1).filter(|&t| t > 0)?;
        let idle = now.0.saturating_sub(prev.0);
        Some((total.saturating_sub(idle) as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
    }

    fn gpus(&mut self) -> Vec<GpuSnapshot> {
        let mut out = Vec::new();
        for (i, a) in self.adapters.iter().enumerate() {
            let dev = match (&self.nvml, a.nvml_index) {
                (Some(n), Some(k)) => n.device_by_index(k).ok(),
                _ => None,
            };
            let d = dev.as_ref();
            let mem = d.and_then(|d| d.memory_info().ok());
            let t = &mut self.track;
            let mut read = |name: &str, v: Option<f64>, unit| t.read(&format!("gpu{i}.{name}"), v, unit, "NVML");
            out.push(GpuSnapshot {
                index: i as u32,
                name: a.name.clone(),
                vendor: match a.vendor_id { 0x10DE => "NVIDIA", 0x1002 => "AMD", 0x8086 => "Intel", _ => "Other" }.into(),
                usage: read("usage", d.and_then(|d| d.utilization_rates().ok()).map(|u| u.gpu as f64), "%"),
                temp: read("temp", d.and_then(|d| d.temperature(TemperatureSensor::Gpu).ok()).map(f64::from), "°C"),
                power: read("power", d.and_then(|d| d.power_usage().ok()).map(|p| p as f64 / 1000.0), "W"),
                clock_mhz: read("clock", d.and_then(|d| d.clock_info(Clock::Graphics).ok()).map(f64::from), "MHz"),
                mem_clock_mhz: read("mclock", d.and_then(|d| d.clock_info(Clock::Memory).ok()).map(f64::from), "MHz"),
                vram_used_mb: read("vram", mem.as_ref().map(|m| m.used as f64 / 1_048_576.0), "MB"),
                vram_total_mb: mem.as_ref().map(|m| m.total as f64 / 1_048_576.0).unwrap_or(a.vram_mb),
                fan_pct: read("fan", d.and_then(|d| d.fan_speed(0).ok()).map(f64::from), "%"),
                driver: d.and(self.nvml.as_ref()).and_then(|n| n.sys_driver_version().ok()).unwrap_or_default(),
            });
        }
        out
    }

    fn sample(&mut self) -> Snapshot {
        let usage = self.cpu_usage();
        let mut mem = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let ok = unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok();
        let ram_used = ok.then(|| (mem.ullTotalPhys - mem.ullAvailPhys) as f64 / 1_048_576.0);

        let mut power = SYSTEM_POWER_STATUS::default();
        let has_power = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
        let present = has_power && power.BatteryFlag != 255 && power.BatteryFlag & 128 == 0;
        let percent = (present && power.BatteryLifePercent <= 100).then(|| power.BatteryLifePercent as f64);
        let battery = BatteryInfo {
            present,
            percent: self.track.read("battery", percent, "%", "Windows"),
            state: if !present { "" } else if power.BatteryFlag & 8 != 0 { "charging" } else if power.ACLineStatus == 1 { "plugged" } else { "discharging" }.into(),
            minutes_left: (present && power.BatteryLifeTime != u32::MAX).then(|| power.BatteryLifeTime / 60),
            health_pct: None,
        };

        let gpus = self.gpus();
        let vram_used = gpus.first().map(|g| g.vram_used_mb.clone()).unwrap_or_default();
        let vram_total = gpus.first().map(|g| g.vram_total_mb).unwrap_or(0.0);
        Snapshot {
            ts_ms: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
            fps: Reading { unit: "fps", ..Default::default() },
            frametime: Reading { unit: "ms", ..Default::default() },
            cpu: CpuSnapshot {
                name: self.cpu_name.clone(),
                cores: self.cores,
                threads: self.threads,
                usage: self.track.read("cpu", usage, "%", "Windows"),
                per_core: Vec::new(),
                temp: Reading { unit: "°C", ..Default::default() },
                power: Reading { unit: "W", ..Default::default() },
                voltage: Reading { unit: "V", ..Default::default() },
                clock_mhz: Reading { unit: "MHz", ..Default::default() },
            },
            gpus,
            ram_used_mb: self.track.read("ram", ram_used, "MB", "Windows"),
            ram_total_mb: if ok { mem.ullTotalPhys as f64 / 1_048_576.0 } else { 0.0 },
            vram_used_mb: vram_used,
            vram_total_mb: vram_total,
            disks: disks(),
            nets: nets(&mut self.net_prev),
            battery,
        }
    }
}
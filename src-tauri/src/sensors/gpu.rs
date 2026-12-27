use super::pdh::Query;
use super::{wide_to_string, GpuSnapshot, Tracker};
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;
use serde::Serialize;
use std::collections::HashMap;
use windows::core::{s, w, Interface};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory6, DXGI_ADAPTER_FLAG_SOFTWARE};

const MB: f64 = 1_048_576.0;

#[derive(Clone, Debug, Default, Serialize)]
pub struct AdapterInfo {
    pub index: u32,
    pub name: String,
    pub vendor: String,
    pub dedicated_mb: f64,
    pub shared_mb: f64,
    pub driver: String,
}

struct Adapter {
    info: AdapterInfo,
    /// Hybrid and MUX laptops list one physical GPU under several LUIDs.
    luids: Vec<String>,
    key: (u32, u32, u32),
    nvml_index: Option<u32>,
}

pub struct GpuSampler {
    nvml: Option<Nvml>,
    adapters: Vec<Adapter>,
    query: Query,
    engines: Option<isize>,
    memory: Option<isize>,
    nvapi: Option<NvApi>,
}

fn enumerate(nvml: Option<&Nvml>) -> Vec<Adapter> {
    let mut out: Vec<Adapter> = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory6>() else { return out };
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(d) = adapter.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let driver = adapter
                .CheckInterfaceSupport(&IDXGIDevice::IID)
                .map(|v| format!("{}.{}.{}.{}", (v >> 48) & 0xFFFF, (v >> 32) & 0xFFFF, (v >> 16) & 0xFFFF, v & 0xFFFF))
                .unwrap_or_default();
            let luid = format!("LUID_0X{:08X}_0X{:08X}", d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart);
            let key = (d.VendorId, d.DeviceId, d.SubSysId);
            // NVML knows how many such cards really exist. Elsewhere identical entries are one GPU.
            let physical = match (d.VendorId, nvml) {
                (0x10DE, Some(n)) => (0..n.device_count().unwrap_or(0))
                    .filter(|&k| n.device_by_index(k).and_then(|dev| dev.pci_info()).is_ok_and(|p| p.pci_device_id >> 16 == d.DeviceId))
                    .count()
                    .max(1),
                _ => 1,
            };
            if out.iter().filter(|a| a.key == key).count() >= physical {
                if let Some(first) = out.iter_mut().find(|a| a.key == key) {
                    first.luids.push(luid);
                    first.info.dedicated_mb = first.info.dedicated_mb.max(d.DedicatedVideoMemory as f64 / MB);
                    if first.info.driver.is_empty() {
                        first.info.driver = driver;
                    }
                }
                continue;
            }
            let mut nvml_index = None;
            if let (0x10DE, Some(n)) = (d.VendorId, nvml) {
                nvml_index = (0..n.device_count().unwrap_or(0)).find(|&k| {
                    !out.iter().any(|a| a.nvml_index == Some(k))
                        && n.device_by_index(k).and_then(|dev| dev.pci_info()).map(|p| p.pci_device_id >> 16 == d.DeviceId).unwrap_or(false)
                });
            }
            out.push(Adapter {
                info: AdapterInfo {
                    index: out.len() as u32,
                    name: wide_to_string(&d.Description),
                    vendor: match d.VendorId { 0x10DE => "NVIDIA", 0x1002 => "AMD", 0x8086 => "Intel", _ => "Other" }.into(),
                    dedicated_mb: d.DedicatedVideoMemory as f64 / MB,
                    shared_mb: d.SharedSystemMemory as f64 / MB,
                    driver,
                },
                luids: vec![luid],
                key,
                nvml_index,
            });
        }
    }
    out
}

/// Busiest engine per adapter, each engine summed over all processes.
/// Names must already be upper case.
fn engine_usage(values: &[(String, f64)], luids: &[String]) -> Option<f64> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (name, v) in values {
        if let Some(at) = luids.iter().find_map(|l| name.find(l.as_str())) {
            *engines.entry(&name[at..]).or_default() += v;
        }
    }
    engines.into_values().reduce(f64::max).map(|v| v.clamp(0.0, 100.0))
}

/// Core voltage is not in NVML. This NvAPI call is undocumented (the one
/// monitoring tools use); if it fails the value is simply absent.
struct NvApi {
    gpus: Vec<(u32, usize)>,
    rails: unsafe extern "C" fn(usize, *mut [u32; 19]) -> i32,
}

impl NvApi {
    fn open() -> Option<NvApi> {
        unsafe {
            let dll = LoadLibraryW(w!("nvapi64.dll")).ok()?;
            let query: unsafe extern "C" fn(u32) -> *const std::ffi::c_void =
                std::mem::transmute(GetProcAddress(dll, s!("nvapi_QueryInterface"))?);
            let find = |id: u32| {
                let p = query(id);
                (!p.is_null()).then_some(p)
            };
            let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(find(0x0150_E828)?);
            let list: unsafe extern "C" fn(*mut [usize; 64], *mut u32) -> i32 = std::mem::transmute(find(0xE5AC_921F)?);
            let bus: unsafe extern "C" fn(usize, *mut u32) -> i32 = std::mem::transmute(find(0x1BE0_B8E5)?);
            let rails = std::mem::transmute(find(0x465F_9BCF)?);
            let (mut handles, mut count) = ([0usize; 64], 0u32);
            if init() != 0 || list(&mut handles, &mut count) != 0 {
                return None;
            }
            let gpus = handles[..(count as usize).min(64)]
                .iter()
                .filter_map(|&h| {
                    let mut id = 0;
                    (bus(h, &mut id) == 0).then_some((id, h))
                })
                .collect();
            Some(NvApi { gpus, rails })
        }
    }

    fn voltage(&self, bus: u32) -> Option<f64> {
        let handle = self.gpus.iter().find(|g| g.0 == bus)?.1;
        // 0x4C bytes, structure version 1; microvolts at offset 0x28.
        let mut status = [0u32; 19];
        status[0] = 0x4C | (1 << 16);
        let ok = unsafe { (self.rails)(handle, &mut status) } == 0;
        (ok && status[10] > 0).then(|| status[10] as f64 / 1_000_000.0)
    }
}

impl GpuSampler {
    pub fn new() -> Self {
        let nvml = Nvml::init().ok();
        let adapters = enumerate(nvml.as_ref());
        let query = Query::new();
        let engines = query.add("\\GPU Engine(*)\\Utilization Percentage");
        // System-wide usage. DXGI QueryVideoMemoryInfo only reports this process.
        let memory = query.add("\\GPU Adapter Memory(*)\\Dedicated Usage");
        query.collect();
        let nvapi = nvml.is_some().then(NvApi::open).flatten();
        GpuSampler { nvml, adapters, query, engines, memory, nvapi }
    }

    pub fn adapters(&self) -> Vec<AdapterInfo> {
        self.adapters.iter().map(|a| a.info.clone()).collect()
    }

    pub fn sample(&mut self, track: &mut Tracker) -> Vec<GpuSnapshot> {
        // The per-process engine counters are costly: skip them when NVML covers every adapter.
        let need_pdh = self.adapters.iter().any(|a| a.nvml_index.is_none());
        let (mut engines, mut memory) = (Vec::new(), Vec::new());
        if need_pdh {
            self.query.collect();
            engines = self.query.values(self.engines);
            memory = self.query.values(self.memory);
            engines.iter_mut().chain(memory.iter_mut()).for_each(|(n, _)| n.make_ascii_uppercase());
        }
        let mut out = Vec::new();
        for a in &self.adapters {
            let i = a.info.index;
            let dev = match (&self.nvml, a.nvml_index) {
                (Some(n), Some(k)) => n.device_by_index(k).ok(),
                _ => None,
            };
            let d = dev.as_ref();
            let mem = d.and_then(|d| d.memory_info().ok());
            let nv_usage = d.and_then(|d| d.utilization_rates().ok()).map(|u| u.gpu as f64);
            let usage_source = if nv_usage.is_some() { "NVML" } else { "PDH" };
            let usage = nv_usage.or_else(|| engine_usage(&engines, &a.luids));
            let nv_vram = mem.as_ref().map(|m| m.used as f64 / MB);
            let vram_source = if nv_vram.is_some() { "NVML" } else { "PDH" };
            let vram = nv_vram.or_else(|| {
                a.luids.iter().filter_map(|l| memory.iter().filter(|(n, _)| n.starts_with(l.as_str())).map(|(_, v)| v / MB).reduce(|x, y| x + y)).reduce(f64::max)
            });
            let volts = d
                .and_then(|d| d.pci_info().ok())
                .and_then(|p| self.nvapi.as_ref()?.voltage(p.bus));
            let mut read = |name: &str, v: Option<f64>, unit, source| track.read(&format!("gpu{i}.{name}"), v, unit, source);
            out.push(GpuSnapshot {
                throttle_bits: d.and_then(|d| d.current_throttle_reasons().ok()).map(|r| r.bits()),
                voltage: read("voltage", volts, "V", "NvAPI"),
                index: i,
                name: d.and_then(|d| d.name().ok()).unwrap_or_else(|| a.info.name.clone()),
                vendor: a.info.vendor.clone(),
                usage: read("usage", usage, "%", usage_source),
                temp: read("temp", d.and_then(|d| d.temperature(TemperatureSensor::Gpu).ok()).map(f64::from), "°C", "NVML"),
                power: read("power", d.and_then(|d| d.power_usage().ok()).map(|p| p as f64 / 1000.0), "W", "NVML"),
                clock_mhz: read("clock", d.and_then(|d| d.clock_info(Clock::Graphics).ok()).map(f64::from), "MHz", "NVML"),
                mem_clock_mhz: read("mclock", d.and_then(|d| d.clock_info(Clock::Memory).ok()).map(f64::from), "MHz", "NVML"),
                vram_used_mb: read("vram", vram, "MB", vram_source),
                vram_total_mb: mem.as_ref().map(|m| m.total as f64 / MB).unwrap_or(a.info.dedicated_mb),
                fan_pct: read("fan", d.and_then(|d| d.fan_speed(0).ok()).map(f64::from), "%", "NVML"),
                driver: d.and(self.nvml.as_ref()).and_then(|n| n.sys_driver_version().ok()).unwrap_or_else(|| a.info.driver.clone()),
            });
        }
        out
    }
}
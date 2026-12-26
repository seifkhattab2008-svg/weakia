use super::pdh::Query;
use super::{wide_to_string, GpuSnapshot, Tracker};
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;
use serde::Serialize;
use std::collections::HashMap;
use windows::core::Interface;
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
    luid: String,
    nvml_index: Option<u32>,
}

pub struct GpuSampler {
    nvml: Option<Nvml>,
    adapters: Vec<Adapter>,
    query: Query,
    engines: Option<isize>,
    memory: Option<isize>,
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
                luid: format!("LUID_0X{:08X}_0X{:08X}", d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart),
                nvml_index,
            });
        }
    }
    out
}

/// Busiest engine per adapter, each engine summed over all processes.
fn engine_usage(values: &[(String, f64)], luid: &str) -> Option<f64> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    let upper: Vec<(String, f64)> = values.iter().map(|(n, v)| (n.to_ascii_uppercase(), *v)).collect();
    for (name, v) in &upper {
        if let Some(at) = name.find(luid) {
            *engines.entry(&name[at..]).or_default() += v;
        }
    }
    engines.into_values().reduce(f64::max).map(|v| v.clamp(0.0, 100.0))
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
        GpuSampler { nvml, adapters, query, engines, memory }
    }

    pub fn adapters(&self) -> Vec<AdapterInfo> {
        self.adapters.iter().map(|a| a.info.clone()).collect()
    }

    pub fn sample(&mut self, track: &mut Tracker) -> Vec<GpuSnapshot> {
        self.query.collect();
        let engines = self.query.values(self.engines);
        let memory = self.query.values(self.memory);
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
            let usage = nv_usage.or_else(|| engine_usage(&engines, &a.luid));
            let nv_vram = mem.as_ref().map(|m| m.used as f64 / MB);
            let vram_source = if nv_vram.is_some() { "NVML" } else { "PDH" };
            let vram = nv_vram.or_else(|| {
                memory.iter().filter(|(n, _)| n.to_ascii_uppercase().starts_with(&a.luid)).map(|(_, v)| v / MB).reduce(|x, y| x + y)
            });
            let mut read = |name: &str, v: Option<f64>, unit, source| track.read(&format!("gpu{i}.{name}"), v, unit, source);
            out.push(GpuSnapshot {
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
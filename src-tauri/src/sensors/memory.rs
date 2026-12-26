use serde::Serialize;
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MB: f64 = 1_048_576.0;

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemFirmwareTable(provider: u32, id: u32, buffer: *mut u8, size: u32) -> u32;
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MemoryInfo {
    pub total_mb: f64,
    pub used_mb: Option<f64>,
    pub available_mb: Option<f64>,
    pub cached_mb: Option<f64>,
    pub commit_mb: Option<f64>,
    pub commit_limit_mb: Option<f64>,
    pub speed_mts: Option<u16>,
    pub kind: String,
}

/// Speed and type come from the SMBIOS "memory device" records (type 17).
pub fn modules() -> (Option<u16>, String) {
    let mut result = (None, String::new());
    const RSMB: u32 = 0x5253_4D42;
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if size < 8 {
        return result;
    }
    let mut buf = vec![0u8; size as usize];
    if unsafe { GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), size) } != size {
        return result;
    }
    let data = &buf[8..];
    let mut at = 0;
    while at + 4 <= data.len() {
        let (kind, len) = (data[at], data[at + 1] as usize);
        if len < 4 || at + len > data.len() || kind == 127 {
            break;
        }
        let record = &data[at..at + len];
        if kind == 17 && len >= 0x17 {
            let installed = u16::from_le_bytes([record[0x0C], record[0x0D]]) != 0;
            let speed = u16::from_le_bytes([record[0x15], record[0x16]]);
            if installed {
                if speed != 0 && speed != 0xFFFF {
                    result.0 = Some(speed);
                }
                result.1 = match record[0x12] {
                    0x18 => "DDR3",
                    0x1A => "DDR4",
                    0x1E => "LPDDR4",
                    0x22 => "DDR5",
                    0x23 => "LPDDR5",
                    _ => "",
                }
                .into();
            }
        }
        // The string area after each record ends with two zero bytes.
        let mut next = at + len;
        while next + 1 < data.len() && !(data[next] == 0 && data[next + 1] == 0) {
            next += 1;
        }
        at = next + 2;
    }
    result
}

pub fn sample(modules: &(Option<u16>, String)) -> MemoryInfo {
    let mut info = MemoryInfo { speed_mts: modules.0, kind: modules.1.clone(), ..Default::default() };
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok() {
        info.total_mb = status.ullTotalPhys as f64 / MB;
        info.available_mb = Some(status.ullAvailPhys as f64 / MB);
        info.used_mb = Some((status.ullTotalPhys - status.ullAvailPhys) as f64 / MB);
    }
    let mut perf = PERFORMANCE_INFORMATION::default();
    let size = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
    if unsafe { GetPerformanceInfo(&mut perf, size) }.is_ok() {
        let pages = |n: usize| Some(n as f64 * perf.PageSize as f64 / MB);
        info.cached_mb = pages(perf.SystemCache);
        info.commit_mb = pages(perf.CommitTotal);
        info.commit_limit_mb = pages(perf.CommitLimit);
    }
    info
}
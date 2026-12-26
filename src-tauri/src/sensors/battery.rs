use super::{BatteryInfo, Tracker};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[repr(C)]
#[derive(Default)]
struct BatteryState {
    flags: [u8; 8],
    max_capacity: u32,
    remaining_capacity: u32,
    rate: u32,
    estimated_time: u32,
    alerts: [u32; 2],
}

#[link(name = "powrprof")]
extern "system" {
    fn CallNtPowerInformation(level: i32, input: *const c_void, input_len: u32, output: *mut c_void, output_len: u32) -> i32;
}

#[derive(Default)]
pub struct BatterySampler {
    health: Option<Option<f64>>,
}

fn xml_sum(xml: &str, tag: &str) -> f64 {
    let open = format!("<{tag}>");
    xml.split(&open).skip(1).filter_map(|part| part.split('<').next()?.trim().parse::<f64>().ok()).sum()
}

/// SystemBatteryState has no design capacity, so it is read once from the
/// Windows battery report.
fn health() -> Option<f64> {
    let path = std::env::temp_dir().join("weakia-battery.xml");
    let status = std::process::Command::new("powercfg")
        .args(["/batteryreport", "/xml", "/output"])
        .arg(&path)
        .creation_flags(0x0800_0000) // no console window
        .output()
        .ok()?
        .status;
    if !status.success() {
        return None;
    }
    let xml = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let (design, full) = (xml_sum(&xml, "DesignCapacity"), xml_sum(&xml, "FullChargeCapacity"));
    (design > 0.0 && full > 0.0).then(|| (full / design * 100.0).min(100.0))
}

impl BatterySampler {
    pub fn sample(&mut self, track: &mut Tracker) -> BatteryInfo {
        let mut power = SYSTEM_POWER_STATUS::default();
        let ok = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
        let present = ok && power.BatteryFlag != 255 && power.BatteryFlag & 128 == 0;
        if !present {
            return BatteryInfo { percent: track.read("battery", None, "%", ""), ..Default::default() };
        }
        let percent = (power.BatteryLifePercent <= 100).then(|| power.BatteryLifePercent as f64);
        let state = if power.BatteryFlag & 8 != 0 {
            "charging"
        } else if power.ACLineStatus == 1 {
            "plugged"
        } else {
            "discharging"
        };
        let mut nt = BatteryState::default();
        // 5 = SystemBatteryState
        let rc = unsafe {
            CallNtPowerInformation(5, std::ptr::null(), 0, (&mut nt as *mut BatteryState).cast(), std::mem::size_of::<BatteryState>() as u32)
        };
        let seconds = if rc == 0 && nt.estimated_time != u32::MAX { nt.estimated_time } else { power.BatteryLifeTime };
        BatteryInfo {
            present,
            percent: track.read("battery", percent, "%", "Windows"),
            state: state.into(),
            minutes_left: (state == "discharging" && seconds != u32::MAX).then(|| seconds / 60),
            health_pct: *self.health.get_or_insert_with(health),
        }
    }
}
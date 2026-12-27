//! Metrics derived from, or added on top of, the hardware samplers.
//! A value that cannot be read stays `None` and shows as a dash.

use super::pdh::Query;
use super::{Snapshot, Tracker};
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, MonitorFromWindow, DEVMODEW, ENUM_CURRENT_SETTINGS, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const PROCESS_EVERY: Duration = Duration::from_secs(2);
const DISPLAY_EVERY: Duration = Duration::from_secs(5);
/// Samples the bottleneck verdict is based on.
const VERDICTS: usize = 10;

// NVML clock throttle reason bits.
const GPU_POWER: u64 = 0x4 | 0x80; // software power cap, power brake
const GPU_HEAT: u64 = 0x20 | 0x40; // software and hardware thermal slowdown

/// (width, height, refresh Hz, HDR on) of the monitor with the foreground window.
type Display = (u32, u32, u32, Option<bool>);
type Top = Vec<(String, f64)>;

pub struct ExtraSampler {
    disk: Query,
    read: Option<isize>,
    write: Option<isize>,
    processes: Query,
    working_set: Option<isize>,
    cpu_time: Option<isize>,
    processed: Option<Instant>,
    top_ram: Top,
    top_cpu: Top,
    display: Option<(Instant, Option<Display>)>,
    verdicts: VecDeque<&'static str>,
    throttled: HashMap<&'static str, &'static str>,
}

/// The five largest totals per program name.
fn top(values: Vec<(String, f64)>, scale: f64) -> Top {
    let mut sum: HashMap<String, f64> = HashMap::new();
    for (name, v) in values {
        let name = name.split('#').next().unwrap_or_default();
        if name != "_Total" && name != "Idle" {
            *sum.entry(name.to_string()).or_default() += v * scale;
        }
    }
    let mut list: Top = sum.into_iter().filter(|(_, v)| *v > 0.0).collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1));
    list.truncate(5);
    list
}

fn display() -> Option<Display> {
    unsafe {
        let wanted = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        // A new factory each time, so that an HDR switch is seen.
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                let Ok(desc) = output.GetDesc() else { continue };
                if desc.Monitor != wanted {
                    continue;
                }
                let hdr = output.cast::<IDXGIOutput6>().ok()
                    .and_then(|o| o.GetDesc1().ok())
                    .map(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
                let mut mode = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
                if !EnumDisplaySettingsW(PCWSTR(desc.DeviceName.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool() {
                    return None;
                }
                return Some((mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency, hdr));
            }
        }
        None
    }
}

fn throttle_word(heat: bool, power: bool) -> &'static str {
    match (heat, power) {
        (true, true) => "heat+power",
        (true, false) => "heat",
        (false, true) => "power",
        _ => "no",
    }
}

impl ExtraSampler {
    pub fn new() -> Self {
        let disk = Query::new();
        let read = disk.add("\\PhysicalDisk(*)\\Disk Read Bytes/sec");
        let write = disk.add("\\PhysicalDisk(*)\\Disk Write Bytes/sec");
        disk.collect();
        let processes = Query::new();
        let working_set = processes.add("\\Process(*)\\Working Set - Private");
        let cpu_time = processes.add("\\Process(*)\\% Processor Time");
        processes.collect();
        ExtraSampler {
            disk, read, write, processes, working_set, cpu_time,
            processed: None, top_ram: Vec::new(), top_cpu: Vec::new(),
            display: None, verdicts: VecDeque::new(), throttled: HashMap::new(),
        }
    }

    pub fn add(&mut self, snap: &mut Snapshot, track: &mut Tracker) {
        let gpu = snap.primary_gpu().cloned().unwrap_or_default();
        let cpu = snap.cpu.clone();
        let mut put = |snap: &mut Snapshot, id: &'static str, v: Option<f64>, unit, source| {
            let reading = track.read(id, v, unit, source);
            snap.extra.insert(id, reading);
        };

        // Power: only a complete sum, never one part passed off as the total.
        let power = cpu.power.value.zip(gpu.power.value).map(|(c, g)| c + g);
        put(snap, "power_total", power, "W", "CPU package + GPU board");

        let hours = unsafe { GetTickCount64() } as f64 / 3_600_000.0;
        put(snap, "uptime", Some(hours), "h", "Since Windows started");
        let minutes = (hours * 60.0) as u64;
        snap.texts.insert("uptime", format!("{}d {:02}:{:02}", minutes / 1440, minutes / 60 % 24, minutes % 60));
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let worn = snap.disks.iter().find(|d| d.mount.starts_with(&system)).and_then(|d| d.power_on_hours);
        put(snap, "drive_hours", worn.map(|h| h as f64), "h", "System drive SMART");

        self.disk.collect();
        for (id, counter) in [("disk_read", self.read), ("disk_write", self.write)] {
            let v = self.disk.values(counter).into_iter().find(|(n, _)| n == "_Total").map(|(_, v)| v / 1_048_576.0);
            put(snap, id, v, "MB/s", "PDH");
        }

        if self.processed.is_none_or(|t| t.elapsed() >= PROCESS_EVERY) {
            self.processed = Some(Instant::now());
            self.processes.collect();
            self.top_ram = top(self.processes.values(self.working_set), 1.0 / 1_048_576.0);
            self.top_cpu = top(self.processes.values(self.cpu_time), 1.0 / cpu.threads.max(1) as f64);
        }
        put(snap, "top_ram", self.top_ram.first().map(|p| p.1), "MB", "PDH");
        put(snap, "top_cpu", self.top_cpu.first().map(|p| p.1), "%", "PDH");
        if let Some((name, mb)) = self.top_ram.first() {
            snap.texts.insert("top_ram", format!("{name} {:.1} GB", mb / 1024.0));
        }
        if let Some((name, pct)) = self.top_cpu.first() {
            snap.texts.insert("top_cpu", format!("{name} {pct:.0}%"));
        }
        snap.top_ram = self.top_ram.clone();
        snap.top_cpu = self.top_cpu.clone();

        // Bottleneck, judged only while a game presents frames:
        // GPU: GPU usage 95% or more. CPU: GPU under 80% while the CPU, or its
        // busiest logical processor, is at 90% or more. Otherwise neither.
        // Confidence: share of the last samples that agree.
        match (snap.fps.value, gpu.usage.value, cpu.usage.value) {
            (Some(_), Some(g), Some(c)) => {
                let busiest = cpu.per_core.iter().fold(0.0f32, |a, &b| a.max(b)) as f64;
                let verdict = if g >= 95.0 { "GPU" } else if g < 80.0 && (c >= 90.0 || busiest >= 90.0) { "CPU" } else { "neither" };
                self.verdicts.push_back(verdict);
                if self.verdicts.len() > VERDICTS {
                    self.verdicts.pop_front();
                }
            }
            _ => self.verdicts.clear(),
        }
        let verdict = (self.verdicts.len() >= VERDICTS / 2).then(|| {
            ["GPU", "CPU", "neither"].into_iter()
                .map(|side| (side, self.verdicts.iter().filter(|&&v| v == side).count()))
                .max_by_key(|x| x.1)
                .map(|(side, n)| (side, n as f64 / self.verdicts.len() as f64 * 100.0))
        }).flatten();
        put(snap, "bottleneck", verdict.map(|v| v.1), "%", "Usage rule");
        if let Some((side, confidence)) = verdict {
            snap.texts.insert("bottleneck", format!("{side} {confidence:.0}%"));
        }

        // The hottest of the three, as a summary of the machine.
        let hottest = [cpu.temp.value, gpu.temp.value].into_iter().flatten()
            .chain(snap.disks.iter().filter_map(|d| d.temp_c))
            .reduce(f64::max);
        put(snap, "device_temp", hottest, "°C", "Hottest of CPU, GPU, drives");

        put(snap, "gpu_fan", gpu.fan_pct.value, "%", "NVML");

        let cpu_state = cpu.throttle.map(|(heat, power)| throttle_word(heat, power));
        let gpu_state = gpu.throttle_bits.map(|b| throttle_word(b & GPU_HEAT != 0, b & GPU_POWER != 0));
        for (id, part, state, clock) in [
            ("throttle_cpu", "CPU", cpu_state, cpu.clock_mhz.value),
            ("throttle_gpu", "GPU", gpu_state, gpu.clock_mhz.value),
        ] {
            put(snap, id, state.map(|s| f64::from(s != "no")), "", "Hardware flags");
            let Some(state) = state else { continue };
            snap.texts.insert(id, state.to_string());
            if self.throttled.insert(part, state) != Some(state) && state != "no" {
                crate::logs::throttled(snap.ts_ms, part, state, clock);
            }
        }

        // Sitting on a limit: package power within 5% of it.
        let limit = cpu.limits.zip(cpu.power.value).map(|((pl1, pl2), w)| {
            let word = if w >= pl2 * 0.95 { "PL2" } else if w >= pl1 * 0.95 { "PL1" } else { "no" };
            (word, w / pl1 * 100.0)
        });
        put(snap, "power_limit", limit.map(|l| l.1), "%", "MSR 0x610");
        if let Some((word, _)) = limit {
            snap.texts.insert("power_limit", word.to_string());
        }

        if self.display.is_none_or(|(at, _)| at.elapsed() >= DISPLAY_EVERY) {
            self.display = Some((Instant::now(), display()));
        }
        let shown = self.display.and_then(|d| d.1);
        put(snap, "resolution", shown.map(|d| d.0 as f64 * d.1 as f64), "px", "Windows");
        put(snap, "refresh", shown.map(|d| d.2 as f64), "Hz", "Windows");
        put(snap, "hdr", shown.and_then(|d| d.3).map(f64::from), "", "DXGI");
        if let Some((w, h, _, hdr)) = shown {
            snap.texts.insert("resolution", format!("{w}×{h}"));
            if let Some(hdr) = hdr {
                snap.texts.insert("hdr", if hdr { "on" } else { "off" }.into());
            }
        }

        let (down, up) = crate::logs::speed();
        put(snap, "speed_down", down, "Mbps", "Last speed test");
        put(snap, "speed_up", up, "Mbps", "Last speed test");
        put(snap, "crashes", Some(crate::logs::crash_count() as f64), "", "weakia log");

        // No source on this build: see the notes on the Items page.
        put(snap, "gpu_latency", None, "ms", "");
        put(snap, "charger", None, "W", "");
    }
}

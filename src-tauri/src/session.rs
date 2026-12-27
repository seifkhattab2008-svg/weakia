//! Game session: timer and frame statistics over a rolling window.
//!
//! 1% / 0.1% low: frame times are sorted, the 99th / 99.9th percentile
//! (nearest rank) is taken and inverted to FPS.
//! Jitter: standard deviation of frame times (overall unevenness), plus the
//! number of frames longer than 2x the median (visible stutters).
//! Min / max FPS come from the single slowest / fastest frame in the window.

use crate::{sensors::{Reading, SensorHub, Snapshot}, settings};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, RECT};
use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};

const SECOND: u64 = 10_000_000; // 100 ns units, as ETW reports.
const CAPACITY: usize = 1 << 17; // About 9 minutes at 240 FPS.
const IDLE_END: Duration = Duration::from_secs(10);

/// A finished session, newest first in sessions.json.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub ended_ms: u64,
    pub game: String,
    pub elapsed_s: u64,
    pub avg_fps: Option<f64>,
    pub low_1_fps: Option<f64>,
    pub low_01_fps: Option<f64>,
    pub frame_worst_ms: Option<f64>,
    pub stutters: usize,
    pub cpu_temp_max: Option<f64>,
    pub gpu_temp_max: Option<f64>,
}

/// Shorter sessions are not worth comparing.
const MIN_SAVED_S: u64 = 30;

fn exe_name(pid: u32) -> String {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        if !found {
            return String::new();
        }
        let path = String::from_utf16_lossy(&path[..len as usize]);
        path.rsplit('\\').next().unwrap_or_default().to_string()
    }
}

impl SessionEngine {
    pub fn game(&self) -> String {
        self.lock().stats.game.clone()
    }
}

/// Share card picture, saved next to the history.
#[tauri::command]
pub async fn save_card(png: Vec<u8>) -> Result<String, String> {
    let dir = history_path().parent().ok_or("Folder not found.")?.to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("card.png"), png).map_err(|e| e.to_string())?;
    crate::maintenance::notify("export", "card.png");
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn clear_history() -> Result<(), String> {
    match std::fs::remove_file(history_path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn history_path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join("sessions.json")
}

fn history() -> Vec<Record> {
    std::fs::read(history_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_record(record: Record, keep: usize) {
    let mut list = history();
    list.insert(0, record);
    list.truncate(keep.max(1));
    let path = history_path();
    let tmp = path.with_extension("json.tmp");
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_vec(&list) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

#[tauri::command]
pub async fn get_history() -> Result<Vec<Record>, String> {
    Ok(history())
}

/// Writes the report next to the history and returns that folder.
#[tauri::command]
pub async fn export_report(html: String, health: Option<bool>) -> Result<String, String> {
    let dir = history_path().parent().ok_or("Folder not found.")?.to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = if health == Some(true) { "health.html" } else { "report.html" };
    std::fs::write(dir.join(name), html).map_err(|e| e.to_string())?;
    crate::maintenance::notify("export", name);
    Ok(dir.to_string_lossy().into_owned())
}

/// `None` shows as a dash. Frame values are in milliseconds.
#[derive(Clone, Default, Serialize)]
pub struct Stats {
    pub running: bool,
    pub manual: bool,
    /// Executable name, empty until a game is adopted.
    pub game: String,
    pub elapsed_s: u64,
    pub avg_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub low_1_fps: Option<f64>,
    pub low_01_fps: Option<f64>,
    pub frame_avg_ms: Option<f64>,
    pub frame_worst_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub stutters: usize,
    /// CPU package plus GPU energy so far, in watt-hours.
    pub energy_wh: Option<f64>,
    /// Average FPS of each finished minute, oldest first.
    pub minute_fps: Vec<f64>,
    /// Pearson correlation of temperature and FPS over the rolling window.
    pub temp_fps: Option<f64>,
    pub metrics: Vec<Metric>,
}

#[derive(Clone, Default, Serialize)]
pub struct Metric {
    pub name: &'static str,
    pub unit: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub avg: Option<f64>,
    #[serde(skip)]
    count: u32,
}

/// Adds one sensor sample. The list is built once per session, then updated in place.
/// Missing values are left out, so they never count as zero.
fn record(metrics: &mut Vec<Metric>, snap: &Snapshot) {
    let gpu = snap.primary_gpu();
    let readings = [
        ("cpu usage", Some(&snap.cpu.usage)),
        ("cpu temp", Some(&snap.cpu.temp)),
        ("cpu power", Some(&snap.cpu.power)),
        ("cpu voltage", Some(&snap.cpu.voltage)),
        ("cpu clock", Some(&snap.cpu.clock_mhz)),
        ("gpu usage", gpu.map(|g| &g.usage)),
        ("gpu temp", gpu.map(|g| &g.temp)),
        ("gpu power", gpu.map(|g| &g.power)),
        ("gpu voltage", gpu.map(|g| &g.voltage)),
        ("gpu clock", gpu.map(|g| &g.clock_mhz)),
        ("memory clock", gpu.map(|g| &g.mem_clock_mhz)),
        ("vram", gpu.map(|g| &g.vram_used_mb)),
        ("fan", gpu.map(|g| &g.fan_pct)),
        ("ram", Some(&snap.ram_used_mb)),
        ("charge", Some(&snap.battery.percent)),
    ];
    if metrics.is_empty() {
        metrics.extend(readings.iter().map(|&(name, _)| Metric { name, ..Default::default() }));
    }
    for (m, (_, reading)) in metrics.iter_mut().zip(readings) {
        let Some((r, v)) = reading.and_then(|r| r.value.map(|v| (r, v))) else { continue };
        m.unit = r.unit;
        m.count += 1;
        m.min = Some(m.min.map_or(v, |x| x.min(v)));
        m.max = Some(m.max.map_or(v, |x| x.max(v)));
        let avg = m.avg.unwrap_or(0.0);
        m.avg = Some(avg + (v - avg) / m.count as f64);
    }
}

/// Running totals behind the session metrics.
#[derive(Default)]
struct Totals {
    ts_ms: u64,
    /// Start of the current minute, with its frame count and frame time.
    minute: Option<(Instant, u32, u64)>,
    /// (time, temperature, FPS)
    pairs: VecDeque<(u64, f64, f64)>,
}

impl Totals {
    fn sample(&mut self, snap: &Snapshot, window_s: u32, out: &mut Stats) {
        // Long gaps (sleep) are not counted.
        let dt = if self.ts_ms == 0 { 0 } else { snap.ts_ms.saturating_sub(self.ts_ms).min(10_000) };
        self.ts_ms = snap.ts_ms;
        if let Some(watts) = snap.extra.get("power_total").and_then(|r| r.value) {
            *out.energy_wh.get_or_insert(0.0) += watts * dt as f64 / 3_600_000.0;
        }
        let temp = snap.primary_gpu().and_then(|g| g.temp.value).or(snap.cpu.temp.value);
        if let (Some(t), Some(f)) = (temp, snap.fps.value) {
            self.pairs.push_back((snap.ts_ms, t, f));
        }
        while self.pairs.front().is_some_and(|p| p.0 + window_s as u64 * 1000 < snap.ts_ms) {
            self.pairs.pop_front();
        }
        out.temp_fps = pearson(&self.pairs);
    }

    fn frame(&mut self, gap: u64) {
        let minute = self.minute.get_or_insert((Instant::now(), 0, 0));
        minute.1 += 1;
        minute.2 += gap;
    }

    fn close_minute(&mut self, out: &mut Stats) {
        let Some((at, count, time)) = self.minute else { return };
        if at.elapsed() < Duration::from_secs(60) {
            return;
        }
        self.minute = None;
        if time > 0 {
            out.minute_fps.push(count as f64 * SECOND as f64 / time as f64);
            if out.minute_fps.len() > 120 {
                out.minute_fps.remove(0);
            }
        }
    }
}

/// Needs 30 samples and at least 3 degrees of change, or the number means nothing.
fn pearson(pairs: &VecDeque<(u64, f64, f64)>) -> Option<f64> {
    let n = pairs.len() as f64;
    if n < 30.0 {
        return None;
    }
    let (min, max) = pairs.iter().fold((f64::MAX, f64::MIN), |r, p| (r.0.min(p.1), r.1.max(p.1)));
    let (mt, mf) = (pairs.iter().map(|p| p.1).sum::<f64>() / n, pairs.iter().map(|p| p.2).sum::<f64>() / n);
    let (mut cov, mut vt, mut vf) = (0.0, 0.0, 0.0);
    for p in pairs {
        let (t, f) = (p.1 - mt, p.2 - mf);
        cov += t * f;
        vt += t * t;
        vf += f * f;
    }
    (max - min >= 3.0 && vf > 0.0).then(|| cov / (vt * vf).sqrt())
}

/// Watches the adopted game, to log it if it ends with a crash status.
struct Watch(HANDLE, String);

impl Watch {
    fn open(pid: u32, name: String) -> Option<Watch> {
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(|h| Watch(h, name))
    }

    /// True while the process runs.
    fn check(&self) -> bool {
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(self.0, &mut code) }.is_err() {
            return false;
        }
        if code == 259 {
            return true;
        }
        // NTSTATUS errors (access violation and the like, or a hung window closed by
        // Windows) and breakpoints. 0xC000013A is a normal Ctrl+C.
        if (code >= 0xC000_0000 && code != 0xC000_013A) || code == 0x8000_0003 {
            crate::logs::crashed(self.1.clone(), Some(code));
        }
        false
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Default)]
struct State {
    stats: Stats,
    started: Option<Instant>,
    stopped_by_user: bool,
    /// How many watched game processes have exited.
    exits: u64,
}

#[derive(Clone, Default)]
pub struct SessionEngine(Arc<Mutex<State>>);

impl SessionEngine {
    pub fn elapsed_s(&self) -> Option<u64> {
        self.lock().started.map(|t| t.elapsed().as_secs())
    }

    /// Adds the metrics that only a session can know.
    pub fn fill(&self, snap: &mut Snapshot) {
        let s = self.lock();
        let st = &s.stats;
        for (id, value, unit) in [
            ("low_1", st.low_1_fps, "fps"),
            ("low_01", st.low_01_fps, "fps"),
            ("session_wh", st.energy_wh, "Wh"),
            ("fps_minute", st.minute_fps.last().copied(), "fps"),
            ("temp_fps", st.temp_fps, "r"),
        ] {
            snap.extra.insert(id, Reading { value, unit, source: "Session", ..Default::default() });
        }
    }

    pub fn exits(&self) -> u64 {
        self.lock().exits
    }

    pub fn running(&self) -> bool {
        self.lock().stats.running
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[tauri::command]
pub async fn get_session(engine: tauri::State<'_, SessionEngine>) -> Result<Stats, String> {
    Ok(engine.lock().stats.clone())
}

#[tauri::command]
pub async fn session_start(engine: tauri::State<'_, SessionEngine>) -> Result<(), String> {
    let mut s = engine.lock();
    s.stats = Stats { running: true, manual: true, ..Default::default() };
    s.started = Some(Instant::now());
    Ok(())
}

#[tauri::command]
pub async fn session_stop(engine: tauri::State<'_, SessionEngine>) -> Result<(), String> {
    let mut s = engine.lock();
    s.stats.running = false;
    s.started = None;
    s.stopped_by_user = true;
    Ok(())
}

/// The foreground process, and whether its window covers its whole monitor.
fn foreground() -> (u32, bool) {
    unsafe {
        let window = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let mut rect = RECT::default();
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let full = GetWindowRect(window, &mut rect).is_ok()
            && GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
            && rect.left <= info.rcMonitor.left && rect.top <= info.rcMonitor.top
            && rect.right >= info.rcMonitor.right && rect.bottom >= info.rcMonitor.bottom;
        (pid, full)
    }
}

/// Fills the frame statistics. `scratch` is reused, so nothing is allocated.
fn measure(frames: &VecDeque<u32>, scratch: &mut Vec<u32>, out: &mut Stats) {
    scratch.clear();
    scratch.extend(frames.iter().copied());
    scratch.sort_unstable();
    let n = scratch.len();
    if n == 0 {
        return;
    }
    let ms = |t: u32| t as f64 / 10_000.0;
    let avg = scratch.iter().map(|&t| ms(t)).sum::<f64>() / n as f64;
    let rank = |p: usize| ms(scratch[(n * p).div_ceil(1000) - 1]);
    let median = scratch[n / 2];
    out.avg_fps = Some(1000.0 / avg);
    out.min_fps = Some(1000.0 / ms(scratch[n - 1]));
    out.max_fps = Some(1000.0 / ms(scratch[0]));
    // A low needs enough frames to mean anything.
    out.low_1_fps = (n >= 100).then(|| 1000.0 / rank(990));
    out.low_01_fps = (n >= 1000).then(|| 1000.0 / rank(999));
    out.frame_avg_ms = Some(avg);
    out.frame_worst_ms = Some(ms(scratch[n - 1]));
    out.jitter_ms = Some((scratch.iter().map(|&t| (ms(t) - avg).powi(2)).sum::<f64>() / n as f64).sqrt());
    out.stutters = scratch.iter().filter(|&&t| t > median.saturating_mul(2)).count();
}

pub fn start(hub: Arc<SensorHub>) -> SessionEngine {
    let engine = SessionEngine::default();
    let shared = engine.clone();
    std::thread::spawn(move || {
        let mut frames: VecDeque<u32> = VecDeque::with_capacity(CAPACITY);
        let mut scratch = Vec::with_capacity(CAPACITY);
        let mut new = Vec::with_capacity(8192);
        let (mut pid, mut last, mut sum) = (0u32, 0u64, 0u64);
        let mut seen = Instant::now();
        let mut begun = None;
        let mut sampled = 0u64;
        let mut ignored = 0u32;
        let mut pending: Option<Record> = None;
        let mut totals = Totals::default();
        let mut watch: Option<Watch> = None;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let config = settings::load().session;
            let running = shared.lock().stats.running;
            // Watched past the end of the session: a crashed game stops presenting first.
            if watch.as_ref().is_some_and(|w| !w.check()) {
                watch = None;
                shared.lock().exits += 1;
            }
            hub.set_session_fps(running || config.auto_detect);

            // A different start time means a new session.
            let started = {
                let mut s = shared.lock();
                if std::mem::take(&mut s.stopped_by_user) {
                    ignored = pid;
                }
                s.started
            };
            if started != begun {
                // The previous session is over.
                if let Some(record) = pending.take() {
                    save_record(record, config.retain_sessions as usize);
                }
                begun = started;
                totals = Totals::default();
                frames.clear();
                (pid, last, sum) = (0, 0, 0);
                seen = Instant::now();
            }

            let (front, full) = foreground();
            let manual = shared.lock().stats.manual && running;
            let eligible = front != std::process::id() && (manual || (full && front != ignored));
            let candidate = if pid != 0 { pid } else if eligible { front } else { 0 };
            new.clear();
            if candidate != 0 {
                hub.frames_since(candidate, last, &mut new);
            }

            let snap = hub.snapshot();

            let mut s = shared.lock();
            if s.started != begun {
                continue;
            }
            if !s.stats.running {
                // Auto start: a full-screen window presenting steadily.
                if config.auto_detect && new.len() >= 20 {
                    s.stats = Stats { running: true, ..Default::default() };
                    s.started = Some(Instant::now());
                    begun = s.started;
                    totals = Totals::default();
                    watch = Watch::open(candidate, exe_name(candidate));
                    pid = candidate;
                    seen = Instant::now();
                } else {
                    continue;
                }
            } else if pid == 0 && new.len() >= 20 {
                pid = candidate;
                watch = Watch::open(pid, exe_name(pid));
            }

            if pid == 0 {
                new.clear();
            }
            if pid != 0 && !new.is_empty() {
                seen = Instant::now();
            }
            if pid != 0 && s.stats.game.is_empty() {
                s.stats.game = exe_name(pid);
            }
            let window = config.window_s.clamp(10, 600) as u64 * SECOND;
            for &t in &new {
                let gap = t.saturating_sub(last);
                // Gaps over a second are pauses or loading, not frames.
                if last != 0 && gap > 0 && gap <= SECOND {
                    if frames.len() == CAPACITY {
                        sum -= frames.pop_front().unwrap_or(0) as u64;
                    }
                    frames.push_back(gap as u32);
                    totals.frame(gap);
                    sum += gap;
                }
                last = t;
            }
            while sum > window {
                let Some(old) = frames.pop_front() else { break };
                sum -= old as u64;
            }

            if !s.stats.manual && seen.elapsed() > IDLE_END {
                // The game left; keep its last numbers on screen.
                s.stats.running = false;
                s.started = None;
                continue;
            }
            s.stats.elapsed_s = s.started.map_or(0, |t| t.elapsed().as_secs());
            measure(&frames, &mut scratch, &mut s.stats);
            if !config.keep_lows {
                (s.stats.low_1_fps, s.stats.low_01_fps) = (None, None);
            }
            totals.close_minute(&mut s.stats);
            let now = &s.stats;
            if now.elapsed_s >= MIN_SAVED_S && now.avg_fps.is_some() {
                pending = Some(Record {
                    ended_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64),
                    game: now.game.clone(),
                    elapsed_s: now.elapsed_s,
                    avg_fps: now.avg_fps,
                    low_1_fps: now.low_1_fps,
                    low_01_fps: now.low_01_fps,
                    frame_worst_ms: now.frame_worst_ms,
                    stutters: now.stutters,
                    cpu_temp_max: now.metrics.iter().find(|m| m.name == "cpu temp").and_then(|m| m.max),
                    gpu_temp_max: now.metrics.iter().find(|m| m.name == "gpu temp").and_then(|m| m.max),
                });
            }
            // The sensors may refresh more slowly than this loop.
            if snap.ts_ms != sampled {
                sampled = snap.ts_ms;
                record(&mut s.stats.metrics, &snap);
                totals.sample(&snap, config.window_s.clamp(10, 600), &mut s.stats);
            }
        }
    });
    engine
}

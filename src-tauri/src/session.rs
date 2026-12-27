//! Game session: timer and frame statistics over a rolling window.
//!
//! 1% / 0.1% low: frame times are sorted, the 99th / 99.9th percentile
//! (nearest rank) is taken and inverted to FPS.
//! Jitter: standard deviation of frame times (overall unevenness), plus the
//! number of frames longer than 2x the median (visible stutters).
//! Min / max FPS come from the single slowest / fastest frame in the window.

use crate::{sensors::SensorHub, settings};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};

const SECOND: u64 = 10_000_000; // 100 ns units, as ETW reports.
const CAPACITY: usize = 1 << 17; // About 9 minutes at 240 FPS.
const IDLE_END: Duration = Duration::from_secs(10);

/// `None` shows as a dash. Frame values are in milliseconds.
#[derive(Clone, Default, Serialize)]
pub struct Stats {
    pub running: bool,
    pub manual: bool,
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
}

#[derive(Default)]
struct State {
    stats: Stats,
    started: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct SessionEngine(Arc<Mutex<State>>);

impl SessionEngine {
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
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let config = settings::load().session;
            let running = shared.lock().stats.running;
            hub.set_session_fps(running || config.auto_detect);

            // A different start time means a new session.
            let started = shared.lock().started;
            if started != begun {
                begun = started;
                frames.clear();
                (pid, last, sum) = (0, 0, 0);
                seen = Instant::now();
            }

            let (front, full) = foreground();
            let candidate = if pid != 0 { pid } else if full && front != std::process::id() { front } else { 0 };
            new.clear();
            if candidate != 0 {
                hub.frames_since(candidate, last, &mut new);
            }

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
                    pid = candidate;
                    seen = Instant::now();
                } else {
                    continue;
                }
            } else if pid == 0 && new.len() >= 20 {
                pid = candidate;
            }

            if pid != 0 && !new.is_empty() {
                seen = Instant::now();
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
        }
    });
    engine
}

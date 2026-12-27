//! Alert rules fed by the sensor snapshot, with a per-rule cooldown.
//! Emits `weakia://alert`; the last few are kept for the Performance page.

use crate::{sensors::SensorHub, session::SessionEngine, settings};
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::Win32::NetworkManagement::IpHelper::{IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY};

const KEEP: usize = 5;
const PING_HOST: [u8; 4] = [1, 1, 1, 1];

#[derive(Clone, Serialize)]
pub struct Alert {
    pub ts_ms: u64,
    pub severity: &'static str,
    pub source: &'static str,
    pub value: f64,
    pub limit: f64,
    pub message: String,
}

#[derive(Clone, Default)]
pub struct AlertLog(Arc<Mutex<VecDeque<Alert>>>);

impl AlertLog {
    /// The source of an alert fired in the 10 seconds before `now_ms`.
    pub fn recent(&self, now_ms: u64) -> Option<&'static str> {
        let list = self.0.lock().ok()?;
        list.front().filter(|a| now_ms.saturating_sub(a.ts_ms) < 10_000).map(|a| a.source)
    }
}

#[tauri::command]
pub async fn get_alerts(log: tauri::State<'_, AlertLog>) -> Result<Vec<Alert>, String> {
    Ok(log.0.lock().map_err(|e| e.to_string())?.iter().cloned().collect())
}

/// Round trip in milliseconds, or None on failure.
pub fn ping() -> Option<f64> {
    unsafe {
        let handle = IcmpCreateFile().ok()?;
        let data = [0u8; 32];
        // u64 words keep the reply buffer aligned.
        let mut reply = [0u64; 32];
        let count = IcmpSendEcho(handle, u32::from_ne_bytes(PING_HOST), data.as_ptr().cast(), data.len() as u16,
            None, reply.as_mut_ptr().cast(), std::mem::size_of_val(&reply) as u32, 1000);
        let _ = IcmpCloseHandle(handle);
        let echo = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        (count > 0 && echo.Status == 0).then_some(echo.RoundTripTime as f64)
    }
}

pub fn start(app: AppHandle, hub: Arc<SensorHub>, session: SessionEngine) -> AlertLog {
    let log = AlertLog::default();
    let shared = log.clone();
    std::thread::spawn(move || {
        // CPU, GPU, disk, FPS, ping.
        let mut fired: [Option<Instant>; 5] = [None; 5];
        let mut low_since: Option<Instant> = None;
        let mut pinged = Instant::now();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let a = settings::load().alerts;
            let snap = hub.snapshot();

            let fps = snap.fps.value.filter(|&v| a.fps_on && session.running() && v < a.fps_floor);
            low_since = fps.map(|_| low_since.unwrap_or_else(Instant::now));
            let held = low_since.is_some_and(|t| t.elapsed().as_secs() >= a.fps_seconds);

            // Pings only while the rule is on, every 5 seconds.
            let rtt = if a.ping_on && pinged.elapsed().as_secs() >= 5 {
                pinged = Instant::now();
                ping()
            } else {
                None
            };

            let gpu = snap.primary_gpu().and_then(|g| g.temp.value);
            let disk = snap.disks.iter().filter_map(|d| d.temp_c).reduce(f64::max);
            let rules = [
                ("CPU temperature", a.cpu_temp_on, snap.cpu.temp.value.filter(|&v| v > a.cpu_temp_limit), a.cpu_temp_limit),
                ("GPU temperature", a.gpu_temp_on, gpu.filter(|&v| v > a.gpu_temp_limit), a.gpu_temp_limit),
                ("Disk temperature", a.disk_temp_on, disk.filter(|&v| v > a.disk_temp_limit), a.disk_temp_limit),
                ("Low FPS", a.fps_on, fps.filter(|_| held), a.fps_floor),
                ("High ping", a.ping_on, rtt.filter(|&v| v > a.ping_limit), a.ping_limit),
            ];
            for (i, (source, on, value, limit)) in rules.into_iter().enumerate() {
                let Some(value) = value.filter(|_| on) else { continue };
                if fired[i].is_some_and(|t| t.elapsed().as_secs() < a.cooldown_s) {
                    continue;
                }
                fired[i] = Some(Instant::now());
                let alert = Alert {
                    ts_ms: snap.ts_ms,
                    // Temperatures 10 degrees over the limit are critical.
                    severity: if i < 3 && value >= limit + 10.0 { "critical" } else { "warning" },
                    source,
                    value,
                    limit,
                    message: format!("{source}: {value:.0} (limit {limit:.0})"),
                };
                let _ = app.emit("weakia://alert", alert.clone());
                if let Ok(mut list) = shared.0.lock() {
                    list.push_front(alert);
                    list.truncate(KEEP);
                }
            }
        }
    });
    log
}

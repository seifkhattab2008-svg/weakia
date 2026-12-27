//! Notifications, run log, safe mode and the update check.

use crate::settings::{self, Settings};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;
use windows::core::w;
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_TIP,
    NIIF_INFO, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, LoadIconW, HWND_MESSAGE,
    IDI_APPLICATION, WINDOW_EX_STYLE, WINDOW_STYLE};

const RELEASES: &str = "https://github.com/seifkhattab2008-svg/weakia";
static SAFE: AtomicBool = AtomicBool::new(false);

fn file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("weakia").join(name)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Written only in developer mode. Rotates at 256 KB, keeping one older file.
pub fn log(line: &str) {
    if !settings::load().general.developer_mode { return; }
    let path = file("run.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, file("run.log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        // Unix seconds (UTC); the viewer turns them into local time.
        let _ = writeln!(f, "{} {line}", now());
    }
}

#[tauri::command]
pub async fn run_log() -> Result<(String, String), String> {
    if !settings::load().general.developer_mode { return Err("Developer mode is off.".into()); }
    let path = file("run.log");
    Ok((path.display().to_string(), std::fs::read_to_string(path).unwrap_or_default()))
}

/// A balloon from a short-lived second tray icon, so no new crate or plugin is needed.
fn balloon(text: String) {
    std::thread::spawn(move || unsafe {
        let Ok(window) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("weakia"), WINDOW_STYLE(0),
            0, 0, 0, 0, HWND_MESSAGE, None, None, None) else { return };
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_INFO,
            hIcon: LoadIconW(HINSTANCE::default(), IDI_APPLICATION).unwrap_or_default(),
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        for (to, from) in [(&mut data.szInfo[..], text.as_str()), (&mut data.szInfoTitle[..], "weakia"), (&mut data.szTip[..], "weakia")] {
            let room = to.len() - 1;
            for (slot, c) in to.iter_mut().take(room).zip(from.encode_utf16()) { *slot = c; }
        }
        if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            std::thread::sleep(std::time::Duration::from_secs(8));
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
        let _ = DestroyWindow(window);
    });
}

/// kind: "record_start", "record_stop", "alert" or "export".
pub fn notify(kind: &str, detail: &str) {
    log(&format!("{kind} {detail}"));
    let s = settings::load();
    let m = &s.maintenance;
    let ar = s.general.language == "ar";
    let (on, en_text, ar_text) = match kind {
        "record_start" => (m.notify_record_start, "Recording started", "بدأ التسجيل"),
        "record_stop" => (m.notify_record_stop, "Recording stopped", "توقف التسجيل"),
        "alert" => (m.notify_alert, "Alert", "تنبيه"),
        _ => (m.notify_export, "Export finished", "اكتمل التصدير"),
    };
    if !on { return; }
    if !m.notify_fullscreen && unsafe { SHQueryUserNotificationState() }.is_ok_and(|q| q == QUNS_RUNNING_D3D_FULL_SCREEN) {
        return;
    }
    let text = if ar { ar_text } else { en_text };
    balloon(if detail.is_empty() { text.into() } else { format!("{text}: {detail}") });
}

/// Call once at start, after the single-instance check. A marker left over means the
/// previous start never became healthy. Returns the defaults to use instead, once.
pub fn safe_start() -> Option<Settings> {
    let current = settings::load();
    if !current.maintenance.safe_mode { return None; }
    let marker = file("starting");
    let failed = marker.exists();
    let _ = std::fs::write(&marker, b"1");
    if !failed { return None; }
    // Nothing is replaced unless the backup was written.
    std::fs::copy(file("settings.json"), file(&format!("settings.safe-backup-{}.json", now()))).ok()?;
    let mut fresh = Settings::default();
    fresh.general.language = current.general.language;
    fresh.maintenance.safe_mode = true;
    settings::save(&fresh).ok()?;
    SAFE.store(true, Ordering::SeqCst);
    log("safe mode");
    Some(fresh)
}

/// The UI is up, or the app is exiting normally.
pub fn healthy() {
    let _ = std::fs::remove_file(file("starting"));
}

/// The folder holding the backup, when this start is in safe mode.
#[tauri::command]
pub async fn safe_notice() -> Result<Option<String>, String> {
    Ok(SAFE.load(Ordering::SeqCst).then(|| file("").display().to_string()))
}

fn version(text: &str) -> (Vec<u32>, bool) {
    let text = text.trim().trim_start_matches('v');
    let (numbers, pre) = text.split_once('-').map_or((text, false), |(n, _)| (n, true));
    // A release sorts above its own pre-release.
    (numbers.split('.').map(|n| n.parse().unwrap_or(0)).collect(), !pre)
}

/// Asks GitHub for the latest release. Never downloads or installs it.
#[tauri::command]
pub async fn update_check(app: tauri::AppHandle) -> Result<Option<(String, String)>, String> {
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let root = std::env::var_os("SystemRoot").ok_or("The update check failed.")?;
        let out = std::process::Command::new(PathBuf::from(root).join("System32").join("curl.exe"))
            .args(["-s", "--max-time", "15", "-H", "User-Agent: weakia", "-w", "\n%{http_code}",
                "https://api.github.com/repos/seifkhattab2008-svg/weakia/releases/latest"])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let (body, code) = text.rsplit_once('\n').ok_or("The update check failed.")?;
        // 404: nothing has been published yet.
        if code == "404" { return Err("No published release was found.".to_string()); }
        if code != "200" { return Err("The update check failed.".into()); }
        let json: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        let tag = json["tag_name"].as_str().ok_or("The update check failed.")?;
        let link = json["html_url"].as_str().unwrap_or(RELEASES);
        Ok((version(tag) > version(&current)).then(|| (tag.to_string(), link.to_string())))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_release(url: String) -> Result<(), String> {
    if !url.starts_with(RELEASES) { return Err("The update check failed.".into()); }
    std::process::Command::new("explorer").arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{App, AppHandle, Manager, WebviewWindow};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
    SW_MAXIMIZE, WM_CLOSE,
};
use crate::overlay::{self, OverlayHandle};

const PAGES: [(&str, &str, &str); 17] = [
    ("01-device.png", "device", "en"), ("02-styles.png", "styles", "en"),
    ("03-items.png", "items", "en"), ("04-overlay.png", "overlay", "en"),
    ("05-recording.png", "recording", "en"), ("06-screenshots.png", "screenshots", "en"),

    ("07-filters.png", "filters", "en"), ("08-general.png", "general", "en"),
    ("09-about.png", "about", "en"), ("10-about-ar.png", "device", "ar"),
    ("11-items-ar.png", "items", "ar"), ("12-overlay-ar.png", "overlay", "ar"),
    ("13-performance.png", "performance", "en"), ("14-performance-ar.png", "performance", "ar"),
    ("15-system.png", "system", "en"), ("16-system-ar.png", "system", "ar"),
    ("17-library.png", "library", "en"),
];

/// A capture mode requested on the command line, with its output folder.
pub struct Job {
    overlay: bool,
    dir: PathBuf,
}

pub fn arg() -> Option<Job> {
    let mut args = std::env::args_os();
    let flag = args.find(|a| a == "--capture-pages" || a == "--capture-overlay")?;
    let dir = PathBuf::from(args.next()?);
    Some(Job { overlay: flag == "--capture-overlay", dir })

}

pub fn start(app: &App, job: Job) {
    let app = app.handle().clone();
    std::thread::spawn(move || {
        let code = if job.overlay { run_overlay(&app, &job.dir) } else { run(&app, &job.dir) };
        std::process::exit(code);
    });
}

fn log(dir: &Path, message: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "[capture] {message}");
    let _ = out.flush();
    let file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("capture-log.txt"));
    if let Ok(mut file) = file {

        let _ = writeln!(file, "{message}");
    }
}

fn find_window(app: &AppHandle) -> Option<WebviewWindow> {
    for _ in 0..600 {
        let window = app.get_webview_window("panel")
            .or_else(|| app.webview_windows().into_values().next());
        if window.is_some() { return window; }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// Uses the app's switch function, or clicks the sidebar button if it is missing.
fn switch_script(page: &str, lang: &str) -> String {

    let dir = if lang == "ar" { "rtl" } else { "ltr" };
    format!(
        "(function go(n) {{ \
           if (window.weakiaShow) {{ window.weakiaShow('{page}', '{lang}'); return; }} \
           if (n > 0) {{ setTimeout(function () {{ go(n - 1); }}, 100); return; }} \
           document.documentElement.dir = '{dir}'; \
           var tab = document.querySelector('[data-page=\"{page}\"]'); \
           if (tab) tab.click(); \
         }})(3);"
    )
}

/// Returns the exit code: 1 only if not a single PNG could be written.
fn run(app: &AppHandle, dir: &Path) -> i32 {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log(dir, &format!("cannot create {}: {e}", dir.display()));

        return 1;
    }
    log(dir, "waiting for the panel window");
    let Some(window) = find_window(app) else {
        log(dir, "no window appeared within 60 s");
        return 1;
    };
    log(dir, &format!("found window '{}'", window.label()));

    for (step, result) in [
        ("show", window.show()),
        ("unminimize", window.unminimize()),
        ("maximize", window.maximize()),
        ("always on top", window.set_always_on_top(true)),
        ("focus", window.set_focus()),
    ] {

        if let Err(e) = result { log(dir, &format!("{step} failed: {e}")); }
    }

    log(dir, "letting the UI load for 5 s");
    std::thread::sleep(Duration::from_secs(5));

    let mut written = 0;
    for (file, page, lang) in PAGES {
        log(dir, &format!("{file}: switching to {page} ({lang})"));
        if let Err(e) = window.eval(&switch_script(page, lang)) {
            log(dir, &format!("{file}: switch failed: {e}"));
        }
        std::thread::sleep(Duration::from_millis(700));
        match super::shot::capture_png(&dir.join(file)) {
            Ok(()) => {
                written += 1;

                log(dir, &format!("{file}: written"));
            }
            Err(e) => log(dir, &format!("{file}: capture failed: {e}")),
        }
    }

    log(dir, &format!("done: {written} of {} written", PAGES.len()));
    i32::from(written == 0)
}

unsafe extern "system" fn collect_window(window: HWND, data: LPARAM) -> BOOL {
    (*(data.0 as *mut Vec<HWND>)).push(window);
    true.into()
}

/// Visible top-level windows of other processes, front to back.

fn other_windows() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(collect_window), LPARAM(&mut all as *mut _ as isize)) };
    all.retain(|&window| {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        pid != std::process::id() && unsafe { IsWindowVisible(window) }.as_bool()
    });
    all
}

fn is_notepad(window: HWND) -> bool {
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..len]) == "Notepad"
}


/// Puts a maximised window behind the overlay. Returns it if this run opened it,
/// so that it can be closed afterwards.
fn open_background(dir: &Path) -> Option<HWND> {
    let before: Vec<HWND> = other_windows().into_iter().filter(|&w| is_notepad(w)).collect();
    let mut opened = None;
    // The window is matched by class: on Windows 11 it belongs to another process
    // than the one started here.
    match std::process::Command::new("notepad").spawn() {
        Ok(_) => {
            log(dir, "notepad started");
            for _ in 0..100 {
                std::thread::sleep(Duration::from_millis(100));
                opened = other_windows().into_iter().find(|&w| is_notepad(w) && !before.contains(&w));
                if opened.is_some() { break; }
            }

        }
        Err(e) => log(dir, &format!("cannot start notepad: {e}")),
    }

    let target = opened
        .or_else(|| other_windows().into_iter().find(|&w| is_notepad(w)))
        .or_else(|| {
            log(dir, "notepad window not found, looking for any maximised window");
            other_windows().into_iter().find(|&w| unsafe { IsZoomed(w) }.as_bool())
        });
    let Some(window) = target else {
        log(dir, "no background window found, capturing over the desktop");
        return None;
    };

    unsafe {

        let _ = ShowWindow(window, SW_MAXIMIZE);
        // Raise it even if Windows refuses the focus change. The overlay puts
        // itself back on top at its next redraw.
        let _ = SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let _ = SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let _ = SetForegroundWindow(window);
    }
    log(dir, "background window maximised");
    opened
}

fn shoot(dir: &Path, file: &str) -> bool {
    match super::shot::capture_png(&dir.join(file)) {
        Ok(()) => {
            log(dir, &format!("{file}: written"));
            true

        }
        Err(e) => {
            log(dir, &format!("{file}: capture failed: {e}"));
            false
        }
    }
}

/// Screenshots the live overlay over another window, in two styles.
/// Returns the exit code: 1 only if not a single PNG could be written.
fn run_overlay(app: &AppHandle, dir: &Path) -> i32 {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log(dir, &format!("cannot create {}: {e}", dir.display()));
        return 1;
    }
    log(dir, "waiting for the panel window");

    let Some(window) = find_window(app) else {
        log(dir, "no window appeared within 60 s");
        return 1;
    };
    log(dir, "letting the UI load for 5 s");
    std::thread::sleep(Duration::from_secs(5));
    if let Err(e) = window.hide() {
        log(dir, &format!("hide failed: {e}"));
    }
    log(dir, "panel hidden");

    // The commands below save to settings.json, so keep a copy to put back.
    let original = crate::settings::load().overlay;
    let mut written = 0;
    let mut background = None;


    let enabled = tauri::async_runtime::block_on(overlay::commands::overlay_set_enabled(
        app.state::<OverlayHandle>(),
        true,
    ));
    match enabled {
        Ok(()) => {
            log(dir, "overlay turned on");
            background = open_background(dir);
            log(dir, "letting the sensors settle for 4 s");
            std::thread::sleep(Duration::from_secs(4));
            written += i32::from(shoot(dir, "overlay-live.png"));

            if let Some(style) = overlay::styles::all_styles().into_iter().find(|s| s.id != original.style) {
                let changed = tauri::async_runtime::block_on(overlay::commands::overlay_set_style(
                    app.state::<OverlayHandle>(),
                    style.id.to_string(),

                ));
                match changed {
                    Ok(()) => {
                        log(dir, &format!("style switched to {}", style.id));
                        std::thread::sleep(Duration::from_secs(2));
                        written += i32::from(shoot(dir, "overlay-live-2.png"));
                    }
                    Err(e) => log(dir, &format!("style switch failed: {e}")),
                }
            }
        }
        Err(e) => log(dir, &format!("cannot turn the overlay on: {e}")),
    }

    // process::exit skips the normal exit handler, so clean up here.
    super::commands::stop_now();

    app.state::<OverlayHandle>().shutdown();
    log(dir, "overlay shut down");
    if let Err(e) = crate::settings::update(|s| s.overlay = original) {
        log(dir, &format!("cannot restore the overlay settings: {e}"));
    }
    if let Some(notepad) = background {
        let _ = unsafe { PostMessageW(notepad, WM_CLOSE, WPARAM(0), LPARAM(0)) };
        log(dir, "notepad closed");
    }

    log(dir, &format!("done: {written} of 2 written"));
    i32::from(written == 0)
}

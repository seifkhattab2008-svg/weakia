use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{App, AppHandle, Manager, WebviewWindow};

const PAGES: [(&str, &str, &str); 10] = [
    ("01-device.png", "device", "en"), ("02-styles.png", "styles", "en"),
    ("03-items.png", "items", "en"), ("04-overlay.png", "overlay", "en"),
    ("05-recording.png", "recording", "en"), ("06-screenshots.png", "screenshots", "en"),
    ("07-filters.png", "filters", "en"), ("08-general.png", "general", "en"),
    ("09-about.png", "about", "en"), ("10-about-ar.png", "device", "ar"),
];

pub fn arg() -> Option<PathBuf> {
    let mut args = std::env::args_os();
    args.find(|a| a == "--capture-pages")?;
    args.next().map(PathBuf::from)
}

pub fn start(app: &App, dir: PathBuf) {
    let app = app.handle().clone();
    std::thread::spawn(move || {
        let code = run(&app, &dir);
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
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use tauri::{App, AppHandle, Listener, Manager};
use crate::overlay::OverlayHandle;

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
    let (tx, ready) = mpsc::channel();
    app.listen_any("weakia://ready", move |_| { let _ = tx.send(()); });
    let app = app.handle().clone();
    std::thread::spawn(move || {
        let code = match run(&app, &dir, ready) {
            Ok(()) => 0,
            Err(e) => {
                let _ = std::fs::write(dir.join("capture-error.txt"), e);
                1
            }
        };
        if let Some(overlay) = app.try_state::<OverlayHandle>() { overlay.shutdown(); }
        std::process::exit(code);
    });
}

fn run(app: &AppHandle, dir: &Path, ready: Receiver<()>) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    ready.recv_timeout(Duration::from_secs(60)).map_err(|_| "The panel never became ready.")?;
    let window = app.get_webview_window("main").ok_or("No panel window.")?;
    window.show()
        .and_then(|_| window.unminimize())
        .and_then(|_| window.maximize())
        .and_then(|_| window.set_always_on_top(true))
        .and_then(|_| window.set_focus())
        .map_err(|e| e.to_string())?;

    for (file, page, lang) in PAGES {
        window.eval(&format!("window.weakiaShow('{page}', '{lang}')")).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(700));
        super::shot::capture_png(&dir.join(file))?;
    }
    Ok(())
}
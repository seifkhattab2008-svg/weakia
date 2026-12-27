//! File names from a pattern: {game} {title} {date} {time} {counter} {ts}.

use std::path::PathBuf;
use std::sync::Mutex;
use windows::Win32::System::SystemInformation::GetLocalTime;

static GAME: Mutex<String> = Mutex::new(String::new());

/// The game of the running session, or empty.
pub fn set_game(exe: &str) {
    *GAME.lock().unwrap_or_else(|e| e.into_inner()) = exe.to_string();
}

pub fn has_game() -> bool {
    !GAME.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// The detected game, else the program in front, else "desktop".
fn game() -> String {
    let mut name = GAME.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if name.is_empty() { name = super::sources::foreground_exe(); }
    let stem = name.len().checked_sub(4).filter(|&n| name.get(n..).is_some_and(|x| x.eq_ignore_ascii_case(".exe")));
    if let Some(n) = stem { name.truncate(n); }
    if name.is_empty() { "desktop".into() } else { name }
}

/// The title of the window in front, else the program's name.
fn title() -> String {
    let title = super::sources::foreground_title();
    if title.is_empty() { game() } else { title.chars().take(60).collect() }
}

/// Removes what Windows does not allow in a file name.
pub fn sanitize(name: &str) -> String {
    let clean: String = name.chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .take(150)
        .collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']).to_string();
    if clean.is_empty() { "weakia".into() } else { clean }
}

/// A path in `dir` that no file has yet.
pub fn unused_path(dir: &str, pattern: &str, ext: &str, ts: u128) -> PathBuf {
    unused_path_also(dir, pattern, ext, &[], ts)
}

/// The same, also free under each of the `also` extensions.
pub fn unused_path_also(dir: &str, pattern: &str, ext: &str, also: &[&str], ts: u128) -> PathBuf {
    let t = unsafe { GetLocalTime() };
    let base = pattern
        .replace("{ts}", &ts.to_string())
        .replace("{date}", &format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay))
        .replace("{time}", &format!("{:02}-{:02}-{:02}", t.wHour, t.wMinute, t.wSecond))
        .replace("{game}", &game())
        .replace("{title}", &title());
    let counted = base.contains("{counter}");
    let mut n = 1u32;
    loop {
        let name = if counted { base.replace("{counter}", &n.to_string()) }
            else if n == 1 { base.clone() }
            else { format!("{base}_{n}") };
        let path = PathBuf::from(dir).join(format!("{}.{ext}", sanitize(&name)));
        if !path.exists() && also.iter().all(|e| !path.with_extension(e).exists()) { return path; }
        n += 1;
    }
}

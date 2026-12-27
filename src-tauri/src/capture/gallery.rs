//! The screenshots in the screenshot folder: list, view, edit, read text, share.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use base64::Engine;
use serde::Serialize;
use windows::core::HSTRING;
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

type R<T = ()> = Result<T, String>;

#[derive(Serialize)]
pub struct Shot { name: String, modified_ms: u64 }

pub fn folder() -> R<String> {
    let chosen = crate::settings::load().screenshots.folder;
    if !chosen.is_empty() { return Ok(chosen); }
    Ok(format!("{}\\Pictures\\weakia", std::env::var("USERPROFILE").map_err(|e| e.to_string())?))
}

fn is_image(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".png") || name.ends_with(".jpg")
}

/// Accepts a bare image name only, so the page cannot reach other files.
fn shot_path(name: &str) -> R<PathBuf> {
    let plain = !name.contains(['\\', '/', ':']) && is_image(name);
    let path = Path::new(&folder()?).join(name);
    if !plain || !path.is_file() { return Err("Screenshot not found.".into()); }
    Ok(path)
}

/// The newest screenshots, at most 60.
#[tauri::command]
pub async fn shot_list() -> R<Vec<Shot>> {
    let entries = match std::fs::read_dir(folder()?) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut shots: Vec<Shot> = entries.flatten().filter_map(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().ok()?;
        if !meta.is_file() || !is_image(&name) { return None; }
        let modified_ms = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
        Some(Shot { name, modified_ms })
    }).collect();
    shots.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
    shots.truncate(60);
    Ok(shots)
}

#[tauri::command]
pub async fn shot_thumbnail(name: String) -> R<Option<String>> {
    let path = shot_path(&name)?;
    tauri::async_runtime::spawn_blocking(move || unsafe { super::library::thumbnail(&path) })
        .await.map_err(|e| e.to_string())
}

/// The whole file as a data URL, for the editor and the compare view.
#[tauri::command]
pub async fn shot_data(name: String) -> R<String> {
    let path = shot_path(&name)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let kind = if name.to_ascii_lowercase().ends_with(".png") { "png" } else { "jpeg" };
    Ok(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// Saves an edited picture (base64 PNG) as a new file next to the original.
#[tauri::command]
pub async fn shot_save_copy(name: String, data: String) -> R<String> {
    let source = shot_path(&name)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return Err("The edited picture is not valid.".into()); }
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut n = 1;
    let path = loop {
        let path = source.with_file_name(format!("{stem}_edit{n}.png"));
        if !path.exists() { break path; }
        n += 1;
    };
    let temp = path.with_extension("png.tmp");
    std::fs::write(&temp, bytes).and_then(|_| std::fs::rename(&temp, &path)).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        e.to_string()
    })?;
    Ok(path.to_string_lossy().into_owned())
}

/// Text in the picture, using the OCR built into Windows.
fn read_text(path: &Path) -> windows::core::Result<Option<String>> {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
    let bitmap = BitmapDecoder::CreateAsync(&stream)?.get()?.GetSoftwareBitmapAsync()?.get()?;
    // None of the user's languages has OCR installed.
    let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else { return Ok(None) };
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        lines.push(line.Text()?.to_string());
    }
    Ok(Some(lines.join("\n")))
}

#[tauri::command]
pub async fn shot_text(name: String) -> R<String> {
    let path = shot_path(&name)?;
    let text = tauri::async_runtime::spawn_blocking(move || read_text(&path))
        .await.map_err(|e| e.to_string())?
        .map_err(|_| "Windows could not read this picture. Very large pictures are not supported.".to_string())?
        .ok_or("Windows has no OCR language installed. Add one in Windows language settings.")?;
    if text.trim().is_empty() { return Err("No text was found.".into()); }
    Ok(text)
}

/// The full path, for copying.
#[tauri::command]
pub async fn shot_full_path(name: String) -> R<String> {
    Ok(shot_path(&name)?.to_string_lossy().into_owned())
}

/// Uploads to catbox.moe (no account) with the curl that ships with Windows.
/// The page asks for confirmation first: the link is public.
#[tauri::command]
pub async fn shot_upload(name: String) -> R<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let path = shot_path(&name)?;
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let kind = if name.to_ascii_lowercase().ends_with(".png") { "png" } else { "jpg" };
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        // The file goes through stdin, so its name never reaches the command line.
        let mut child = std::process::Command::new(format!("{system}\\System32\\curl.exe"))
            .args(["--silent", "--fail", "--max-time", "60", "-F", "reqtype=fileupload", "-F"])
            .arg(format!("fileToUpload=@-;filename=shot.{kind}"))
            .arg("https://catbox.moe/user/api.php")
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW).spawn().map_err(|_| "The upload failed.")?;
        use std::io::Write;
        child.stdin.take().ok_or("The upload failed.")?.write_all(&bytes).map_err(|_| "The upload failed.")?;
        let out = child.wait_with_output().map_err(|_| "The upload failed.")?;
        let link = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || !link.starts_with("https://") { return Err("The upload failed.".into()); }
        Ok(link)
    }).await.map_err(|e| e.to_string())?
}

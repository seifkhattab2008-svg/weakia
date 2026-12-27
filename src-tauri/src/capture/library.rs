//! The recordings in the recording folder.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use base64::Engine;
use serde::Serialize;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::MoveFileW;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

type R<T = ()> = Result<T, String>;

#[derive(Serialize)]
pub struct Clip { name: String, bytes: u64, modified_ms: u64, duration_s: Option<u64> }

pub fn folder() -> R<String> {
    let chosen = crate::settings::load().recording.folder;
    if !chosen.is_empty() { return Ok(chosen); }
    Ok(format!("{}\\Videos\\weakia", std::env::var("USERPROFILE").map_err(|e| e.to_string())?))
}

/// MP4 or MKV, and not a file that is still being put together.
fn is_clip(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    (name.ends_with(".mp4") || name.ends_with(".mkv")) && !name.contains(".partial.")
}

/// Accepts a bare video name only, so the page cannot reach other files.
fn clip_path(name: &str) -> R<PathBuf> {
    let plain = !name.contains(['\\', '/', ':']) && is_clip(name);
    let path = Path::new(&folder()?).join(name);
    if !plain || !path.is_file() { return Err("Recording not found.".into()); }
    Ok(path)
}

/// The same, refusing the file that is being written.
fn finished_clip(name: &str) -> R<PathBuf> {
    let path = clip_path(name)?;
    if is_active(&path) { return Err("This recording is still in progress.".into()); }
    Ok(path)
}

fn is_active(path: &Path) -> bool {
    let status = super::commands::current();
    // The MKV made from a recording shares its stem until the conversion ends.
    status.state != "idle" && Path::new(&status.path).file_stem() == path.file_stem()
}

/// Reads the length from the MP4 movie header, or from our MKV header.
fn duration_s(path: &Path) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mkv")) {
        let mut head = Vec::new();
        file.take(4096).read_to_end(&mut head).ok()?;
        return super::mkv::duration_s(&head);
    }
    let mut end = file.metadata().ok()?.len();
    let mut at = 0u64;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 8];
        file.read_exact(&mut head).ok()?;
        let mut size = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
        let mut header = 8;
        if size == 1 {
            let mut long = [0u8; 8];
            file.read_exact(&mut long).ok()?;
            size = u64::from_be_bytes(long);
            header = 16;
        } else if size == 0 {
            size = end - at;
        }
        if size < header || size > end - at { return None; }
        match &head[4..] {
            b"moov" => { end = at + size; at += header; }
            b"mvhd" => {
                let mut body = [0u8; 32];
                file.read_exact(&mut body).ok()?;
                let be32 = |i: usize| u32::from_be_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]) as u64;
                let (scale, length) = if body[0] == 1 { (be32(20), be32(24) << 32 | be32(28)) } else { (be32(12), be32(16)) };
                return length.checked_div(scale);
            }
            _ => at += size,
        }
    }
    None
}

#[tauri::command]
pub async fn library_list() -> R<Vec<Clip>> {
    let entries = match std::fs::read_dir(folder()?) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut clips: Vec<Clip> = entries.flatten().filter_map(|entry| {
        let path = entry.path();
        let meta = entry.metadata().ok()?;
        if !meta.is_file() || !is_clip(&entry.file_name().to_string_lossy()) || is_active(&path) { return None; }
        Some(Clip {
            name: entry.file_name().to_string_lossy().into_owned(),
            bytes: meta.len(),
            modified_ms: meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64,
            duration_s: duration_s(&path),
        })
    }).collect();
    clips.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms));
    Ok(clips)
}

/// The Explorer thumbnail as base64 PNG, or None if Windows has none.
#[tauri::command]
pub async fn library_thumbnail(name: String) -> R<Option<String>> {
    let path = finished_clip(&name)?;
    tauri::async_runtime::spawn_blocking(move || unsafe { thumbnail(&path) }).await.map_err(|e| e.to_string())
}

pub(super) unsafe fn thumbnail(path: &Path) -> Option<String> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
    let bitmap = item.GetImage(SIZE { cx: 320, cy: 180 }, SIIGBF_THUMBNAILONLY).ok()?;
    let mut size = BITMAP::default();
    let got = GetObjectW(bitmap, std::mem::size_of::<BITMAP>() as i32, Some((&mut size as *mut BITMAP).cast()));
    let (w, h) = (size.bmWidth, size.bmHeight.abs());
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut px = vec![0u8; (w.max(0) * h * 4) as usize];
    let dc = GetDC(HWND::default());
    let lines = if got > 0 && !px.is_empty() {
        GetDIBits(dc, bitmap, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS)
    } else { 0 };
    ReleaseDC(HWND::default(), dc);
    let _ = DeleteObject(bitmap);
    if lines != h { return None; }
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut writer| writer.write_image_data(&px)).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(out))
}

/// Opens the recording in the default video player.
#[tauri::command]
pub async fn library_play(name: String) -> R {
    let path = HSTRING::from(finished_clip(&name)?.as_os_str());
    let result = unsafe {
        ShellExecuteW(HWND::default(), windows::core::w!("open"), &path, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    // Values of 32 or less are errors.
    if result.0 as isize <= 32 { return Err("Could not open the video player.".into()); }
    Ok(())
}

#[tauri::command]
pub async fn library_rename(name: String, new_name: String) -> R {
    let from = finished_clip(&name)?;
    let ext = from.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let stem = new_name.trim();
    let stem = stem.strip_suffix(".mp4").or_else(|| stem.strip_suffix(".mkv")).unwrap_or(stem);
    if stem.is_empty() { return Err("Enter a name.".into()); }
    let to = from.with_file_name(format!("{}.{ext}", super::naming::sanitize(stem)));
    // MoveFileW never replaces an existing file.
    unsafe { MoveFileW(&HSTRING::from(from.as_os_str()), &HSTRING::from(to.as_os_str())) }
        .map_err(|_| "Could not rename. A file with that name may already exist.".to_string())?;
    // A separate microphone track keeps the same name as its video.
    let mic = from.with_extension("mic.m4a");
    if mic.is_file() {
        let target = to.with_extension("mic.m4a");
        let _ = unsafe { MoveFileW(&HSTRING::from(mic.as_os_str()), &HSTRING::from(target.as_os_str())) };
    }
    Ok(())
}

/// Saves the part between two times as a new file. The cut starts on a keyframe,
/// so it can begin a little before `start_s`. The original is not touched.
#[tauri::command]
pub async fn library_trim(name: String, start_s: f64, end_s: f64) -> R<String> {
    let path = finished_clip(&name)?;
    if !(start_s >= 0.0 && end_s > start_s) { return Err("The end must be after the start.".into()); }
    tauri::async_runtime::spawn_blocking(move || {
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let mut n = 1;
        let out = loop {
            let out = path.with_file_name(format!("{stem}_trim{n}.{ext}"));
            if !out.exists() { break out; }
            n += 1;
        };
        let at = |s: f64| (s * 10_000_000.0) as i64;
        let part = super::remux::Part { path: path.clone(), offset: 0 };
        super::remux::save(&[part], &out, at(start_s), Some(at(end_s)))?;
        let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        crate::maintenance::notify("export", &name);
        Ok(name)
    }).await.map_err(|e| e.to_string())?
}

/// Moves the recording to the Recycle Bin.
#[tauri::command]
pub async fn library_delete(name: String) -> R {
    let path = finished_clip(&name)?;
    // The list of files ends with two zeros.
    let from: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    if unsafe { SHFileOperationW(&mut op) } != 0 || path.exists() {
        return Err("Could not delete the recording.".into());
    }
    Ok(())
}

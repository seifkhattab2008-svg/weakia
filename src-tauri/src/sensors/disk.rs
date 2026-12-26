use super::{wide_to_string, DiskInfo};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;

const QUERY_PROPERTY: u32 = 0x002D_1400;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn property(handle: HANDLE, id: u32, out: &mut [u8]) -> bool {
    let input = [id, 0u32, 0u32];
    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            QUERY_PROPERTY,
            Some(input.as_ptr() as *const c_void),
            std::mem::size_of_val(&input) as u32,
            Some(out.as_mut_ptr().cast()),
            out.len() as u32,
            Some(&mut returned),
            None,
        )
    }
    .is_ok()
}

/// Returns (model, media type) of the physical drive behind a volume.
fn hardware(letter: char) -> (String, String) {
    let path = wide(&format!("\\\\.\\{letter}:"));
    let opened = unsafe {
        CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), HANDLE::default())
    };
    let Ok(handle) = opened else { return Default::default() };
    let (mut model, mut media) = (String::new(), String::new());
    let mut desc = [0u8; 1024];
    if property(handle, 0, &mut desc) {
        let offset = u32::from_le_bytes([desc[16], desc[17], desc[18], desc[19]]) as usize;
        if offset > 0 && offset < desc.len() {
            let end = desc[offset..].iter().position(|&b| b == 0).map_or(desc.len(), |n| offset + n);
            model = String::from_utf8_lossy(&desc[offset..end]).trim().to_string();
        }
        match u32::from_le_bytes([desc[28], desc[29], desc[30], desc[31]]) {
            7 => media = "USB".into(),
            17 => media = "NVMe SSD".into(),
            _ => {
                let mut seek = [0u8; 12];
                if property(handle, 7, &mut seek) {
                    media = if seek[8] != 0 { "HDD" } else { "SSD" }.into();
                }
            }
        }
    }
    unsafe {
        let _ = CloseHandle(handle);
    }
    (model, media)
}

pub fn sample(cache: &mut HashMap<char, (String, String)>) -> Vec<DiskInfo> {
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u8 {
        let letter = (b'A' + i) as char;
        if mask & (1 << i) == 0 {
            cache.remove(&letter);
            continue;
        }
        let mount = format!("{letter}:\\");
        let root = wide(&mount);
        let root = PCWSTR(root.as_ptr());
        unsafe {
            let drive = GetDriveTypeW(root);
            // removable, fixed, network, optical, RAM disk
            if !(2..=6).contains(&drive) {
                continue;
            }
            let (mut total, mut free) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(root, None, Some(&mut total), Some(&mut free)).is_err() {
                continue;
            }
            let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
            let _ = GetVolumeInformationW(root, Some(&mut label), None, None, None, Some(&mut fs));
            let (model, media) = if drive == 2 || drive == 3 {
                cache.entry(letter).or_insert_with(|| hardware(letter)).clone()
            } else {
                Default::default()
            };
            let fallback = match drive { 2 => "Removable", 3 => "Fixed", 4 => "Network", 5 => "Optical", _ => "RAM disk" };
            out.push(DiskInfo {
                mount,
                label: wide_to_string(&label),
                fs: wide_to_string(&fs),
                total_gb: total as f64 / 1_073_741_824.0,
                free_gb: free as f64 / 1_073_741_824.0,
                model,
                kind: if media.is_empty() { fallback.into() } else { media },
            });
        }
    }
    out
}
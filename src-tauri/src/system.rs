//! Startup entries, processes, DNS flush, ping sample and the HWiNFO reader.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::ProcessStatus::{K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, SetPriorityClass,
    TerminateProcess, HIGH_PRIORITY_CLASS, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_TERMINATE};

type R<T = ()> = Result<T, String>;

fn run(program: &str, args: &[&str], env: &[(&str, &str)]) -> R<String> {
    let out = Command::new(program).args(args).envs(env.iter().copied())
        .creation_flags(0x0800_0000).output().map_err(|e| e.to_string())?;
    if out.status.success() { return Ok(String::from_utf8_lossy(&out.stdout).into_owned()); }
    let why = if out.stderr.is_empty() { &out.stdout } else { &out.stderr };
    Err(String::from_utf8_lossy(why).trim().to_string())
}

// Disabled state lives in StartupApproved, as Task Manager does it: the entry itself is never touched.
const STARTUP: &str = r#"$ErrorActionPreference='Stop';[Console]::OutputEncoding=[Text.Encoding]::UTF8
$a='Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved'
if($env:WK_ID){$p,$n=$env:WK_ID -split '\|',2;if(!(Test-Path $p)){New-Item $p -Force|Out-Null}
$b=[byte[]](,0*12);$b[0]=if($env:WK_ON -eq '1'){2}else{3};New-ItemProperty $p -Name $n -Value $b -PropertyType Binary -Force|Out-Null;exit}
$o=@();foreach($h in 'HKCU:','HKLM:'){
foreach($s in @(@('Software\Microsoft\Windows\CurrentVersion\Run','Run'),@('Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run','Run32'))){
$k=Get-Item "$h\$($s[0])" -ErrorAction SilentlyContinue;if($k){foreach($n in $k.GetValueNames()){if($n){$o+=,@("$h\$a\$($s[1])",$n,[string]$k.GetValue($n))}}}}
$d=if($h -eq 'HKCU:'){[Environment]::GetFolderPath('Startup')}else{[Environment]::GetFolderPath('CommonStartup')}
Get-ChildItem $d -File -ErrorAction SilentlyContinue|Where-Object Name -ne 'desktop.ini'|ForEach-Object{$o+=,@("$h\$a\StartupFolder",$_.Name,$_.FullName)}}
ConvertTo-Json -Compress -Depth 3 @($o|ForEach-Object{$v=(Get-ItemProperty $_[0] -ErrorAction SilentlyContinue).($_[1])
@{id="$($_[0])|$($_[1])";name=$_[1];command=$_[2];on=!($v -and ($v[0] -band 1))}})"#;

fn startup(env: &[(&str, &str)]) -> R<String> {
    run("powershell", &["-NoProfile", "-NonInteractive", "-Command", STARTUP], env)
}

#[tauri::command]
pub async fn startup_list() -> R<serde_json::Value> {
    serde_json::from_str(&startup(&[])?).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn startup_set(id: String, on: bool) -> R {
    startup(&[("WK_ID", &id), ("WK_ON", if on { "1" } else { "0" })]).map(|_| ())
}

fn with<T>(pid: u32, access: PROCESS_ACCESS_RIGHTS, f: impl FnOnce(HANDLE) -> R<T>) -> R<T> {
    let handle = unsafe { OpenProcess(access, false, pid) }.map_err(|e| e.message())?;
    let result = f(handle);
    let _ = unsafe { CloseHandle(handle) };
    result
}

fn name_of(handle: HANDLE) -> R<String> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) }.map_err(|e| e.message())?;
    let path = String::from_utf16_lossy(&path[..len as usize]);
    Ok(path.rsplit('\\').next().unwrap_or_default().to_string())
}

fn cpu_time(handle: HANDLE) -> u64 {
    let mut t = [FILETIME::default(); 4];
    let [a, b, c, d] = &mut t;
    if unsafe { GetProcessTimes(handle, a, b, c, d) }.is_err() { return 0; }
    t[2..].iter().map(|x| ((x.dwHighDateTime as u64) << 32) | x.dwLowDateTime as u64).sum()
}

#[derive(Serialize)]
pub struct Process { pid: u32, name: String, cpu: f64, ram_mb: f64 }

/// CPU is measured over half a second. Processes Windows will not open are left out.
#[tauri::command]
pub async fn process_list() -> R<Vec<Process>> {
    let mut ids = [0u32; 4096];
    let mut bytes = 0;
    if !unsafe { K32EnumProcesses(ids.as_mut_ptr(), std::mem::size_of_val(&ids) as u32, &mut bytes) }.as_bool() {
        return Err("Windows did not return the process list.".into());
    }
    let ids = &ids[..bytes as usize / 4];
    let read = |pid| with(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| {
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        let _ = unsafe { K32GetProcessMemoryInfo(h, &mut memory, std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32) };
        Ok((name_of(h)?, cpu_time(h), memory.WorkingSetSize as f64 / 1_048_576.0))
    }).ok();
    let started = std::time::Instant::now();
    let before: std::collections::HashMap<u32, u64> = ids.iter().filter_map(|&p| read(p).map(|r| (p, r.1))).collect();
    std::thread::sleep(std::time::Duration::from_millis(500));
    // Times are in 100 ns units, shared over every logical processor.
    let total = started.elapsed().as_secs_f64() * 1e7 * std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    Ok(ids.iter().filter_map(|&pid| {
        let (name, time, ram_mb) = read(pid)?;
        let cpu = time.saturating_sub(*before.get(&pid)?) as f64 / total * 100.0;
        Some(Process { pid, name, cpu, ram_mb })
    }).collect())
}

/// The name is checked again, because Windows reuses process ids.
#[tauri::command]
pub async fn process_end(pid: u32, name: String) -> R {
    if pid == std::process::id() { return Err("weakia cannot end itself here.".into()); }
    with(pid, PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, |h| {
        if name_of(h)? != name { return Err("That process is no longer running.".into()); }
        unsafe { TerminateProcess(h, 1) }.map_err(|e| e.message())
    })
}

/// True when raised; false when refused and Task Manager was opened instead.
#[tauri::command]
pub async fn process_boost(pid: u32) -> R<bool> {
    let raised = with(pid, PROCESS_SET_INFORMATION, |h| unsafe { SetPriorityClass(h, HIGH_PRIORITY_CLASS) }.map_err(|e| e.message()));
    if raised.is_ok() { return Ok(true); }
    run("cmd", &["/C", "start", "", "taskmgr"], &[]).map(|_| false)
}

#[tauri::command]
pub async fn dns_flush() -> R {
    run("ipconfig", &["/flushdns"], &[]).map(|_| ())
}

/// Ten pings: how many were lost, and the worst round trip in milliseconds.
#[tauri::command]
pub async fn ping_sample() -> R<(u32, f64)> {
    tauri::async_runtime::spawn_blocking(|| {
        let (mut lost, mut worst) = (0, 0f64);
        for _ in 0..10 {
            match crate::alerts::ping() { Some(ms) => worst = worst.max(ms), None => lost += 1 }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        (lost, worst)
    }).await.map_err(|e| e.to_string())
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> isize;
    fn MapViewOfFile(mapping: isize, access: u32, high: u32, low: u32, bytes: usize) -> *const u8;
    fn UnmapViewOfFile(view: *const u8) -> i32;
}

/// (label, value, unit) from HWiNFO's shared memory. None when HWiNFO is not sharing.
#[tauri::command]
pub async fn hwinfo_read() -> R<Option<Vec<(String, f64, String)>>> {
    if !crate::settings::load().system_ui.hwinfo { return Ok(None); }
    let name: Vec<u16> = "Global\\HWiNFO_SENS_SM2".encode_utf16().chain(Some(0)).collect();
    unsafe {
        // 4 = FILE_MAP_READ
        let mapping = OpenFileMappingW(4, 0, name.as_ptr());
        if mapping == 0 { return Ok(None); }
        let view = MapViewOfFile(mapping, 4, 0, 0, 0);
        let mut found = None;
        if !view.is_null() {
            let word = |at: usize| (view.add(at) as *const u32).read_unaligned() as usize;
            let (offset, size, count) = (word(32), word(36), word(40));
            // "SiWH"; anything else means sharing has stopped.
            if word(0) == 0x5369_5748 && size >= 292 && size < 1024 && count <= 2000 {
                found = Some((0..count).map(|i| {
                    let at = view.add(offset + i * size);
                    let text = |from: usize, len: usize| {
                        let raw = std::slice::from_raw_parts(at.add(from), len);
                        let end = raw.iter().position(|&c| c == 0).unwrap_or(len);
                        // HWiNFO writes the ANSI code page; bytes are read as Latin-1.
                        raw[..end].iter().map(|&c| c as char).collect::<String>()
                    };
                    (text(140, 128), (at.add(284) as *const f64).read_unaligned(), text(268, 16))
                }).collect());
            }
            UnmapViewOfFile(view);
        }
        let _ = CloseHandle(HANDLE(mapping as *mut _));
        Ok(found)
    }
}

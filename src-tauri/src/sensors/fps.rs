//! Counts DXGI presents of the foreground process with an ETW real-time session.
//! Needs administrator rights (or Performance Log Users); otherwise no value is
//! reported and the overlay shows N/A. Direct3D 9, OpenGL and Vulkan programs
//! that do not present through DXGI also show N/A.
//! Not yet verified on real hardware.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const PRESENT_START: u16 = 42;
const PRESENT_MPO_START: u16 = 55;
const PRESENT_TEST: u32 = 1;
const NAME: PCWSTR = w!("weakia-fps");
const SECOND: u64 = 10_000_000; // ETW time stamps are in 100 ns units.

/// Process id, then swap chain, then recent present times.
type Presents = Mutex<HashMap<u32, HashMap<u64, VecDeque<u64>>>>;

#[repr(C)]
struct Properties {
    base: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

fn properties() -> Box<Properties> {
    let mut p = Box::new(Properties { base: Default::default(), name: [0; 64] });
    p.base.Wnode.BufferSize = std::mem::size_of::<Properties>() as u32;
    p.base.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.base.Wnode.ClientContext = 1; // QueryPerformanceCounter clock
    p.base.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    p.base.FlushTimer = 1;
    p.base.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    p
}

unsafe fn stop_session(handle: CONTROLTRACE_HANDLE, name: PCWSTR) {
    let mut p = properties();
    let _ = ControlTraceW(handle, name, &mut p.base, EVENT_TRACE_CONTROL_STOP);
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let r = &*record;
    let id = r.EventHeader.EventDescriptor.Id;
    if r.EventHeader.ProviderId != DXGI || (id != PRESENT_START && id != PRESENT_MPO_START) {
        return;
    }
    // Payload: swap chain pointer, then present flags.
    let pointer = if r.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0 { 4 } else { 8 };
    if r.UserData.is_null() || (r.UserDataLength as usize) < pointer + 4 {
        return;
    }
    let data = std::slice::from_raw_parts(r.UserData as *const u8, pointer + 4);
    let mut chain = [0u8; 8];
    chain[..pointer].copy_from_slice(&data[..pointer]);
    let flags = u32::from_le_bytes([data[pointer], data[pointer + 1], data[pointer + 2], data[pointer + 3]]);
    if flags & PRESENT_TEST != 0 {
        return;
    }
    let presents = &*(r.UserContext as *const Presents);
    let Ok(mut map) = presents.lock() else { return };
    let times = map.entry(r.EventHeader.ProcessId).or_default().entry(u64::from_le_bytes(chain)).or_default();
    let now = r.EventHeader.TimeStamp as u64;
    times.push_back(now);
    while times.front().is_some_and(|&t| t + 2 * SECOND < now) {
        times.pop_front();
    }
}

struct Session {
    control: CONTROLTRACE_HANDLE,
    trace: PROCESSTRACE_HANDLE,
    thread: std::thread::JoinHandle<()>,
    presents: Arc<Presents>,
}

unsafe fn open() -> Option<Session> {
    let mut control = CONTROLTRACE_HANDLE::default();
    let mut p = properties();
    let mut status = StartTraceW(&mut control, NAME, &mut p.base);
    if status == ERROR_ALREADY_EXISTS {
        // Left over from a crash.
        stop_session(CONTROLTRACE_HANDLE::default(), NAME);
        p = properties();
        status = StartTraceW(&mut control, NAME, &mut p.base);
    }
    if status != ERROR_SUCCESS {
        return None;
    }
    let enabled = EnableTraceEx2(control, &DXGI, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_VERBOSE as u8, 0, 0, 0, None);
    if enabled != ERROR_SUCCESS {
        stop_session(control, PCWSTR::null());
        return None;
    }

    let presents: Arc<Presents> = Default::default();
    let mut log = EVENT_TRACE_LOGFILEW::default();
    log.LoggerName = PWSTR(NAME.0 as *mut u16);
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(on_event);
    log.Context = Arc::as_ptr(&presents) as *mut _;
    let trace = OpenTraceW(&mut log);
    if trace.Value == u64::MAX {
        stop_session(control, PCWSTR::null());
        return None;
    }
    // The thread owns a reference, so the callback context outlives ProcessTrace.
    let keep = presents.clone();
    let thread = std::thread::spawn(move || {
        let _ = ProcessTrace(&[trace], None, None);
        drop(keep);
    });
    Some(Session { control, trace, thread, presents })
}

#[derive(Default)]
pub struct FpsSampler {
    session: Option<Session>,
}

impl FpsSampler {
    pub fn start(&mut self) {
        if self.session.is_none() {
            self.session = unsafe { open() };
        }
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.session.take() {
            unsafe {
                stop_session(s.control, PCWSTR::null());
                let _ = CloseTrace(s.trace);
            }
            let _ = s.thread.join();
        }
    }

    pub fn foreground_fps(&self) -> Option<f64> {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        self.fps_for(pid)
    }

    /// Presents per second over the latest second, for the busiest swap chain.
    pub fn fps_for(&self, pid: u32) -> Option<f64> {
        let session = self.session.as_ref()?;
        let ft = unsafe { GetSystemTimeAsFileTime() };
        let now = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
        let mut map = session.presents.lock().ok()?;
        // Events arrive in batches about a second late, so allow for that.
        map.retain(|_, chains| {
            chains.retain(|_, times| times.back().is_some_and(|&t| t + 3 * SECOND > now));
            !chains.is_empty()
        });
        map.get(&pid)?
            .values()
            .filter_map(|times| {
                let last = *times.back()?;
                let recent: Vec<u64> = times.iter().copied().filter(|&t| t + SECOND >= last).collect();
                let span = last.saturating_sub(*recent.first()?);
                (span > 0).then(|| (recent.len() - 1) as f64 * SECOND as f64 / span as f64)
            })
            .reduce(f64::max)
    }
}
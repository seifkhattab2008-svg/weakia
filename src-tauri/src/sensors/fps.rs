//! Counts presents of the foreground process with an ETW real-time session.
//! DXGI and Direct3D 9 events are counted where the program emits them; the
//! graphics kernel's present event covers OpenGL and Vulkan.
//! Needs administrator rights (or Performance Log Users).
//! Not yet verified on real hardware.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const PRESENT_START: u16 = 42;
const PRESENT_MPO_START: u16 = 55;
const PRESENT_TEST: u32 = 1;
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
const D3D9_PRESENT_START: u16 = 1;
const KERNEL: GUID = GUID::from_u128(0x802EC45A_1E99_4B83_9920_87C98277BA9D);
const KERNEL_PRESENT: u16 = 184;
/// Limits the very busy kernel provider to present events.
const KERNEL_PRESENT_KEYWORD: u64 = 0x800_0000;
const NAME: PCWSTR = w!("weakia-fps");
const SECOND: u64 = 10_000_000; // ETW time stamps are in 100 ns units.

/// Process id, then (from the kernel, swap chain), then recent present times.
type Presents = Mutex<HashMap<u32, HashMap<(bool, u64), VecDeque<u64>>>>;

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

/// The swap chain of a DXGI or Direct3D 9 present, or None to ignore the event.
unsafe fn swap_chain(r: &EVENT_RECORD) -> Option<u64> {
    // Payload: swap chain pointer, then present flags.
    let pointer = if r.EventHeader.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0 { 4 } else { 8 };
    if r.UserData.is_null() || (r.UserDataLength as usize) < pointer + 4 {
        return None;
    }
    let data = std::slice::from_raw_parts(r.UserData as *const u8, pointer + 4);
    let mut chain = [0u8; 8];
    chain[..pointer].copy_from_slice(&data[..pointer]);
    let flags = u32::from_le_bytes([data[pointer], data[pointer + 1], data[pointer + 2], data[pointer + 3]]);
    (r.EventHeader.ProviderId != DXGI || flags & PRESENT_TEST == 0).then(|| u64::from_le_bytes(chain))
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let r = &*record;
    let (provider, id) = (r.EventHeader.ProviderId, r.EventHeader.EventDescriptor.Id);
    let key = if (provider == DXGI && (id == PRESENT_START || id == PRESENT_MPO_START)) || (provider == D3D9 && id == D3D9_PRESENT_START) {
        let Some(chain) = swap_chain(r) else { return };
        (false, chain)
    } else if provider == KERNEL && id == KERNEL_PRESENT {
        (true, 0)
    } else {
        return;
    };
    let presents = &*(r.UserContext as *const Presents);
    let Ok(mut map) = presents.lock() else { return };
    let times = map.entry(r.EventHeader.ProcessId).or_default().entry(key).or_default();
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

unsafe fn open() -> Result<Session, &'static str> {
    let mut control = CONTROLTRACE_HANDLE::default();
    let mut p = properties();
    let mut status = StartTraceW(&mut control, NAME, &mut p.base);
    if status == ERROR_ALREADY_EXISTS {
        // Left over from a crash.
        stop_session(CONTROLTRACE_HANDLE::default(), NAME);
        p = properties();
        status = StartTraceW(&mut control, NAME, &mut p.base);
    }
    if status == ERROR_ACCESS_DENIED {
        return Err("requires admin");
    }
    if status != ERROR_SUCCESS {
        return Err("FPS capture unavailable");
    }
    let enabled = EnableTraceEx2(control, &DXGI, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_VERBOSE as u8, 0, 0, 0, None);
    if enabled != ERROR_SUCCESS {
        stop_session(control, PCWSTR::null());
        return Err("FPS capture unavailable");
    }
    // Fallbacks. A failure here only loses the games they cover.
    let _ = EnableTraceEx2(control, &D3D9, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_VERBOSE as u8, 0, 0, 0, None);
    let _ = EnableTraceEx2(control, &KERNEL, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_VERBOSE as u8, KERNEL_PRESENT_KEYWORD, 0, 0, None);

    let presents: Arc<Presents> = Default::default();
    let mut log = EVENT_TRACE_LOGFILEW::default();
    log.LoggerName = PWSTR(NAME.0 as *mut u16);
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    log.Anonymous2.EventRecordCallback = Some(on_event);
    log.Context = Arc::as_ptr(&presents) as *mut _;
    let trace = OpenTraceW(&mut log);
    if trace.Value == u64::MAX {
        stop_session(control, PCWSTR::null());
        return Err("FPS capture unavailable");
    }
    // The thread owns a reference, so the callback context outlives ProcessTrace.
    let keep = presents.clone();
    let thread = std::thread::spawn(move || {
        let _ = ProcessTrace(&[trace], None, None);
        drop(keep);
    });
    Ok(Session { control, trace, thread, presents })
}

#[derive(Default)]
pub struct FpsSampler {
    session: Option<Session>,
    error: &'static str,
    /// The last foreground process that was not weakia itself.
    target: u32,
}

impl FpsSampler {
    pub fn start(&mut self) {
        if self.session.is_none() {
            match unsafe { open() } {
                Ok(session) => (self.session, self.error) = (Some(session), ""),
                Err(e) => self.error = e,
            }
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

    /// While weakia's own panel has focus, the game behind it is still measured.
    pub fn foreground_fps(&mut self) -> Option<f64> {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        if pid != std::process::id() {
            self.target = pid;
        }
        self.fps_for(self.target)
    }

    /// Appends `pid`'s present times newer than `after`, from its swap chain with the most frames.
    pub fn frames_since(&self, pid: u32, after: u64, out: &mut Vec<u64>) {
        let Some(Ok(map)) = self.session.as_ref().map(|s| s.presents.lock()) else { return };
        let Some(chains) = map.get(&pid) else { return };
        let runtime = chains.keys().any(|k| !k.0);
        if let Some((_, times)) = chains.iter().filter(|(k, _)| k.0 != runtime).max_by_key(|(_, t)| t.len()) {
            out.extend(times.iter().copied().filter(|&t| t > after));
        }
    }

    /// Why there is no value.
    pub fn status(&self) -> &'static str {
        match self.session {
            Some(_) => "no game detected",
            None => self.error,
        }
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
        let chains = map.get(&pid)?;
        // Kernel presents duplicate the runtime ones, so they only count when there are no others.
        let runtime = chains.keys().any(|k| !k.0);
        chains
            .iter()
            .filter(|(k, _)| k.0 != runtime)
            .filter_map(|(_, times)| {
                let last = *times.back()?;
                let recent: Vec<u64> = times.iter().copied().filter(|&t| t + SECOND >= last).collect();
                let span = last.saturating_sub(*recent.first()?);
                (span > 0).then(|| (recent.len() - 1) as f64 * SECOND as f64 / span as f64)
            })
            .reduce(f64::max)
    }
}
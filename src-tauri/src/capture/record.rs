use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};

#[path = "audio.rs"]
mod audio;
use windows::core::{factory, Error, IInspectable, Interface, Result as WinResult, GUID, HSTRING, VARIANT};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Foundation::{BOOL, E_FAIL};
use windows::Win32::Graphics::{Direct3D11::*, Dxgi::IDXGIDevice};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

#[derive(Clone, Default, Serialize)]
pub struct RecordingStatus {
    pub state: String, pub elapsed_s: u64, pub bytes: u64, pub dropped: u64,
    pub encoder: String, pub path: String, pub error: Option<String>,
    /// Percent, or None when that source is not being recorded.
    pub system_level: Option<u32>, pub mic_level: Option<u32>, pub mic_muted: bool,
}

#[derive(Clone, Deserialize)]
#[serde(default)]
struct Config {
    resolution: String, custom_width: u32, custom_height: u32, fps: u32, bitrate_mbps: f64,
    codec: String, folder: String, filename: String, use_igpu: bool,
    quality: String, system_audio: bool, mic: bool,
    target: String, monitor: u32, window_exe: String, window_title: String,
    region_x: u32, region_y: u32, region_width: u32, region_height: u32,
    stop_after_s: u64, max_size_mb: u64, min_free_mb: u64,
    hide_cursor: bool, watermark: bool, watermark_text: String,
    container: String, separate_mic: bool, auto_bitrate: bool, encoder: String, gpu_adapter: i32,
    camera: bool, camera_size: u32, camera_position: String, camera_round: bool,
    replay_seconds: u64, replay_max_mb: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self { resolution: "source".into(), custom_width: 1920, custom_height: 1080, fps: 60, bitrate_mbps: 20.0,
            codec: "h264".into(), folder: String::new(), filename: "weakia_{ts}".into(), use_igpu: false,
            quality: "high".into(), system_audio: false, mic: false,
            target: "monitor".into(), monitor: 0, window_exe: String::new(), window_title: String::new(),
            region_x: 0, region_y: 0, region_width: 0, region_height: 0,
            stop_after_s: 0, max_size_mb: 0, min_free_mb: 0,
            hide_cursor: false, watermark: false, watermark_text: "weakia".into(),
            container: "mp4".into(), separate_mic: false, auto_bitrate: false, encoder: "gpu".into(), gpu_adapter: -1,
            camera: false, camera_size: 20, camera_position: "bottom-left".into(), camera_round: true,
            replay_seconds: 30, replay_max_mb: 1024 }
    }
}

type Shared = Arc<Mutex<RecordingStatus>>;

/// Flips the microphone mute of the running recording.
pub fn toggle_mic_mute() { audio::MIC_MUTED.fetch_xor(true, Ordering::Relaxed); }
pub fn mic_muted() -> bool { audio::MIC_MUTED.load(Ordering::Relaxed) }

type SaveReply = mpsc::Sender<Result<String, String>>;

pub struct Recorder {
    stop: Arc<AtomicBool>, status: Shared, thread: Option<std::thread::JoinHandle<()>>,
    save: mpsc::Sender<SaveReply>,
}

impl Recorder {
    pub fn start<T: Serialize>(cfg: &T) -> Result<Recorder, String> { Self::launch(cfg, false) }

    /// Keeps only the last seconds, in short temporary files, until `save_replay`.
    pub fn replay<T: Serialize>(cfg: &T) -> Result<Recorder, String> { Self::launch(cfg, true) }

    fn launch<T: Serialize>(cfg: &T, replay: bool) -> Result<Recorder, String> {
        let cfg: Config = serde_json::to_value(cfg).and_then(serde_json::from_value).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let status = Shared::default();
        let (tx, rx) = mpsc::channel();
        let (save, saves) = mpsc::channel();
        let (stop2, status2) = (stop.clone(), status.clone());
        let thread = std::thread::spawn(move || {
            let result = run(&cfg, replay.then_some(&saves), &stop2, &status2, &tx);
            let mut s = status2.lock().unwrap();
            s.state = "idle".into();
            if let Err(e) = result {
                s.error = Some(e.message());
                let _ = tx.send(Err(e.message()));
            }
        });
        rx.recv().map_err(|e| e.to_string())??;
        Ok(Recorder { stop, status, thread: Some(thread), save })
    }

    /// Asks the thread to finish without waiting for it.
    pub fn signal_stop(&self) { self.stop.store(true, Ordering::Relaxed); }

    pub fn finished(&self) -> bool { self.thread.as_ref().is_none_or(|t| t.is_finished()) }

    /// The answer arrives once the file is written.
    pub fn save_replay(&self) -> Result<mpsc::Receiver<Result<String, String>>, String> {
        let (tx, rx) = mpsc::channel();
        self.save.send(tx).map_err(|_| "Instant replay is not running.".to_string())?;
        Ok(rx)
    }

    pub fn status(&self) -> RecordingStatus {
        let mut status = self.status.lock().unwrap().clone();
        status.mic_muted = mic_muted();
        status
    }
}

fn recording_dir(cfg: &Config) -> WinResult<String> {
    let dir = if cfg.folder.is_empty() {
        format!("{}\\Videos\\weakia", std::env::var("USERPROFILE").unwrap_or_default())
    } else { cfg.folder.clone() };
    std::fs::create_dir_all(&dir).map_err(|e| fail(format!("Cannot create the recording folder: {e}")))?;
    if cfg.min_free_mb > 0 && free_mb(&dir)? < cfg.min_free_mb {
        return Err(fail("Not enough free disk space to start recording."));
    }
    Ok(dir)
}

/// A name that is free both as the MP4 being written and as the final container.
fn output_path(cfg: &Config, dir: &str) -> PathBuf {
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let other = if cfg.container == "mkv" { "mkv" } else { "mp4" };
    super::naming::unused_path_also(dir, &cfg.filename, "mp4", &[other], ts.into())
}

fn fail(message: impl AsRef<str>) -> Error { Error::new(E_FAIL, message.as_ref()) }

/// Space this user can still write in the folder.
fn free_mb(dir: &str) -> WinResult<u64> {
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir), Some(&mut free), None, None)? };
    Ok(free / 1_048_576)
}

unsafe fn media_type(subtype: &windows::core::GUID, w: u32, h: u32, fps: u32) -> WinResult<IMFMediaType> {
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    t.SetUINT64(&MF_MT_FRAME_SIZE, (w as u64) << 32 | h as u64)?;
    t.SetUINT64(&MF_MT_FRAME_RATE, (fps as u64) << 32 | 1)?;
    Ok(t)
}

/// What every output file of one recording shares.
struct Video { attrs: IMFAttributes, codec: GUID, w: u32, h: u32, fps: u32 }

/// One file being written.
struct Output {
    writer: IMFSinkWriter, video: u32, audio: Option<u32>,
    /// The microphone on its own, next to the video.
    mic: Option<(IMFSinkWriter, u32, PathBuf)>,
    path: PathBuf,
    /// Where this file starts on the recording clock.
    start: Duration,
    frames: u64,
}

impl Video {
    unsafe fn open(&self, path: PathBuf, bitrate: u32, sound: bool, split: bool, start: Duration) -> WinResult<Output> {
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None::<&IMFByteStream>, &self.attrs)?;
        let result = (|| -> WinResult<(u32, Option<u32>)> {
            let output = media_type(&self.codec, self.w, self.h, self.fps)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            let video = writer.AddStream(&output)?;
            let input = media_type(&MFVideoFormat_RGB32, self.w, self.h, self.fps)?;
            input.SetUINT32(&MF_MT_DEFAULT_STRIDE, self.w * 4)?;
            writer.SetInputMediaType(video, &input, None::<&IMFAttributes>)?;
            let audio = if sound { Some(audio::add_stream(&writer)?) } else { None };
            writer.BeginWriting()?;
            Ok((video, audio))
        })();
        let (video, audio) = match result {
            Ok(streams) => streams,
            Err(e) => {
                drop(writer);
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        };
        // Without a second file the microphone stays in the mix.
        let mic = if split { open_mic(path.with_extension("mic.m4a")).ok() } else { None };
        Ok(Output { writer, video, audio, mic, path, start, frames: 0 })
    }
}

unsafe fn open_mic(path: PathBuf) -> WinResult<(IMFSinkWriter, u32, PathBuf)> {
    if path.exists() { return Err(fail("A file with that name already exists.")); }
    let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None::<&IMFByteStream>, None::<&IMFAttributes>)?;
    let stream = audio::add_stream(&writer).and_then(|s| writer.BeginWriting().map(|_| s));
    match stream {
        Ok(stream) => Ok((writer, stream, path)),
        Err(e) => {
            drop(writer);
            let _ = std::fs::remove_file(&path);
            Err(e)
        }
    }
}

impl Output {
    fn start_frames(&self) -> u64 { (self.start.as_secs_f64() * 48_000.0) as u64 }

    /// Writes the part of a chunk that lies between `self.start` and `until` (audio frames).
    unsafe fn put(&self, chunk: &audio::Chunk, until: u64) -> WinResult<()> {
        let Some(stream) = self.audio else { return Ok(()) };
        let base = self.start_frames();
        let from = base.max(chunk.start);
        let to = until.min(chunk.start + chunk.main.len() as u64 / 2);
        if to <= from { return Ok(()); }
        let range = (from - chunk.start) as usize * 2..(to - chunk.start) as usize * 2;
        match (&self.mic, &chunk.mic) {
            (Some((writer, id, _)), Some(mic)) => audio::put(writer, *id, from - base, &mic[range.clone()])?,
            // There is no second file, so both go into the video.
            (None, Some(mic)) => {
                let mixed: Vec<i16> = chunk.main[range.clone()].iter().zip(&mic[range.clone()])
                    .map(|(a, b)| a.saturating_add(*b)).collect();
                return audio::put(&self.writer, stream, from - base, &mixed);
            }
            _ => {}
        }
        audio::put(&self.writer, stream, from - base, &chunk.main[range])
    }

    /// Closes the files. A file without any frame is removed, and one that cannot
    /// be finished keeps its data under a name that is not a video.
    unsafe fn finish(self) -> WinResult<()> {
        let Output { writer, mic, path, frames, .. } = self;
        if let Some((mic, _, mic_path)) = mic {
            let done = mic.Finalize();
            drop(mic);
            if done.is_err() || frames == 0 { let _ = std::fs::remove_file(mic_path); }
        }
        let finished = writer.Finalize();
        drop(writer);
        if frames == 0 {
            let _ = std::fs::remove_file(&path);
        } else if finished.is_err() {
            let mut partial = path.clone().into_os_string();
            partial.push(".partial");
            let _ = std::fs::rename(&path, partial);
        }
        finished
    }
}

/// A finished piece of the replay buffer. The file goes away with its last user.
struct Segment { path: PathBuf, start: Duration, length: Duration, bytes: u64 }

impl Drop for Segment {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); }
}

type Ring = Arc<Mutex<VecDeque<Arc<Segment>>>>;

const SEGMENT: Duration = Duration::from_secs(10);

/// Writer objects are free-threaded in the multithreaded apartment used here.
struct Finishing(Output);
unsafe impl Send for Finishing {}

/// Finishes a replay segment away from the capture thread, then trims the buffer.
fn retire(output: Output, end: Duration, ring: Ring, keep: Duration, max_bytes: u64) -> std::thread::JoinHandle<()> {
    let output = Finishing(output);
    std::thread::spawn(move || unsafe {
        let output = output;
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let (path, start, frames) = (output.0.path.clone(), output.0.start, output.0.frames);
        if output.0.finish().is_err() || frames == 0 { return; }
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let segment = Arc::new(Segment { path, start, length: end.saturating_sub(start), bytes });
        let mut ring = ring.lock().unwrap_or_else(|e| e.into_inner());
        let at = ring.partition_point(|s| s.start < start);
        ring.insert(at, segment);
        loop {
            let bytes: u64 = ring.iter().map(|s| s.bytes).sum();
            let length: Duration = ring.iter().map(|s| s.length).sum();
            let Some(oldest) = ring.front() else { break };
            if ring.len() > 1 && (bytes > max_bytes || length.saturating_sub(oldest.length) >= keep) {
                ring.pop_front();
            } else {
                break;
            }
        }
    })
}

/// Joins the buffered segments into one clip of about `replay_seconds`.
fn save_replay(segments: Vec<Arc<Segment>>, keep: Duration, cfg: Config, dir: String, reply: SaveReply) {
    /// One save at a time, so two quick presses cannot pick the same name.
    static SAVING: Mutex<()> = Mutex::new(());
    std::thread::spawn(move || {
        let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner());
        let out = output_path(&cfg, &dir).with_extension(if cfg.container == "mkv" { "mkv" } else { "mp4" });
        let mut offset = Duration::ZERO;
        let parts: Vec<_> = segments.iter().map(|s| {
            let part = super::remux::Part { path: s.path.clone(), offset: (offset.as_nanos() / 100) as i64 };
            offset += s.length;
            part
        }).collect();
        let from = (offset.saturating_sub(keep).as_nanos() / 100) as i64;
        let result = super::remux::save(&parts, &out, from, None).map(|_| out.to_string_lossy().into_owned());
        let _ = reply.send(result);
        drop(segments);
    });
}

/// Lowers or raises the encoder's bitrate while it runs. False if it cannot.
unsafe fn set_bitrate(output: &Output, bitrate: u32) -> bool {
    let mut raw = std::ptr::null_mut();
    if output.writer.GetServiceForStream(output.video, &GUID::zeroed(), &ICodecAPI::IID, &mut raw).is_err() || raw.is_null() {
        return false;
    }
    let api = ICodecAPI::from_raw(raw);
    api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &VARIANT::from(bitrate)).is_ok()
}

fn replay_dir() -> PathBuf { std::env::temp_dir().join("weakia-replay") }

fn run(cfg: &Config, replay: Option<&mpsc::Receiver<SaveReply>>, stop: &AtomicBool, status: &Shared,
    ready: &mpsc::Sender<Result<(), String>>) -> WinResult<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let (device, gpu) = if cfg.gpu_adapter >= 0 { super::igpu::adapter_device(cfg.gpu_adapter as u32) }
            else { super::igpu::device(cfg.use_igpu) }.map_err(fail)?;
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(BOOL::from(true));
        let context = device.GetImmediateContext()?;

        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let window = if cfg.target == "window" {
            Some(super::sources::window(&cfg.window_exe, &cfg.window_title).map_err(fail)?)
        } else { None };
        let item: GraphicsCaptureItem = match window {
            Some(window) => interop.CreateForWindow(window)?,
            None => interop.CreateForMonitor(super::sources::monitor(cfg.monitor).map_err(fail)?.handle)?,
        };
        let size = item.Size()?;
        // The part of each frame to record: x, y, width, height.
        let region = (cfg.target == "region").then_some((cfg.region_x, cfg.region_y, cfg.region_width, cfg.region_height));
        if let Some((x, y, rw, rh)) = region {
            if rw == 0 || rh == 0 { return Err(fail("Set the region width and height first.")); }
            if x.saturating_add(rw) > size.Width as u32 || y.saturating_add(rh) > size.Height as u32 {
                return Err(fail("The region does not fit on the chosen monitor."));
            }
        }
        let source = region.map_or((size.Width as u32, size.Height as u32), |r| (r.2, r.3));
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        item.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
            flag.store(true, Ordering::Relaxed);
            Ok(())
        }))?;
        let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;

        let (w, h) = match cfg.resolution.as_str() {
            "custom" => (cfg.custom_width, cfg.custom_height),
            r => r.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
                .unwrap_or(source),
        };
        let (w, h, fps) = ((w & !1).max(320), (h & !1).max(240), cfg.fps.clamp(1, 240));

        let cpu = cfg.encoder == "cpu";
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, u32::from(!cpu))?;
        if !cpu {
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.unwrap();
            manager.ResetDevice(&device, token)?;
            attrs.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;
        }
        let codec = if cfg.codec == "hevc" { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
        let video = Video { attrs, codec, w, h, fps };
        // Quality scales the chosen bitrate: high keeps it as entered.
        let scale = match cfg.quality.as_str() { "low" => 0.4, "medium" => 0.7, _ => 1.0 };
        let mut auto = super::bitrate::Auto::new((cfg.bitrate_mbps.clamp(1.0, 200.0) * scale * 1e6) as u32);

        let dir = recording_dir(cfg)?;
        let replaying = replay.is_some();
        // One folder per start: a save from the previous buffer may still be reading its files.
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let temp = replay_dir().join(format!("{}-{stamp}", std::process::id()));
        let mut number = 0u32;
        let path = if replaying {
            // Left over from a run that did not close cleanly.
            let own = format!("{}-", std::process::id());
            for old in std::fs::read_dir(replay_dir()).into_iter().flatten().flatten() {
                if !old.file_name().to_string_lossy().starts_with(&own) { let _ = std::fs::remove_dir_all(old.path()); }
            }
            std::fs::create_dir_all(&temp).map_err(|e| fail(e.to_string()))?;
            temp.join("0.mp4")
        } else {
            output_path(cfg, &dir)
        };
        let (mut sound, sound_failed) = audio::Audio::open(cfg.system_audio, cfg.mic)?;
        let split = !replaying && cfg.separate_mic && sound.as_ref().is_some_and(|s| s.has_both());
        let has_sound = sound.is_some();
        let mut output = video.open(path.clone(), auto.current, has_sound, split, Duration::ZERO)?;
        let split_failed = split && output.mic.is_none();
        if !replaying { audio::MIC_MUTED.store(false, Ordering::Relaxed); }
        for peak in &audio::PEAKS { peak.store(0, Ordering::Relaxed); }
        // Windows 10 2004 or newer is needed to leave the cursor out.
        let cursor_stays = cfg.hide_cursor && session.SetIsCursorCaptureEnabled(false).is_err();
        let mark = if cfg.watermark { super::watermark::Watermark::new(&cfg.watermark_text, h) } else { None };
        let mut camera = cfg.camera.then(super::camera::Camera::start);
        if let Err(e) = session.StartCapture() {
            // No empty file is left behind.
            let _ = output.finish();
            return Err(e);
        }

        {
            let mut s = status.lock().unwrap();
            s.state = "recording".into();
            s.encoder = format!("{} on {}", cfg.codec, if cpu { "CPU" } else { gpu.as_str() });
            s.path = if replaying { String::new() } else { path.to_string_lossy().into_owned() };
            if sound_failed {
                s.error = Some("An audio device is unavailable; recording without it.".into());
            }
            if split_failed {
                s.error = Some("A separate microphone file could not be created; the sound is mixed.".into());
            }
            if cursor_stays {
                s.error = Some("This Windows version cannot hide the cursor.".into());
            }
        }
        let _ = ready.send(Ok(()));

        let ring = Ring::default();
        let keep = Duration::from_secs(cfg.replay_seconds.clamp(10, 600));
        let max_bytes = cfg.replay_max_mb.clamp(64, 16384) * 1_048_576;
        // The previous segment stays open until the sound has caught up with its end.
        let mut ending: Option<(Output, Duration)> = None;
        let mut retiring: Vec<std::thread::JoinHandle<()>> = Vec::new();

        let mut capture = || -> WinResult<Option<&str>> {
            let period = Duration::from_secs_f64(1.0 / fps as f64);
            let (started, mut next) = (Instant::now(), Instant::now());
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
            let mut pool_size = size;
            let mut checked = Instant::now();
            let mut metered = Instant::now();
            let (mut measured, mut due, mut dropped) = (Instant::now(), 0u64, 0u64);
            let mut auto_on = cfg.auto_bitrate;
            let mut saving: Vec<SaveReply> = Vec::new();
            while !stop.load(Ordering::Relaxed) {
                if let Ok(frame) = pool.TryGetNextFrame() {
                    let tex: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                    let mut d = D3D11_TEXTURE2D_DESC::default();
                    tex.GetDesc(&mut d);
                    if staging.as_ref().map(|s| (s.1, s.2)) != Some((d.Width, d.Height)) {
                        d.Usage = D3D11_USAGE_STAGING;
                        d.BindFlags = 0;
                        d.MiscFlags = 0;
                        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                        let mut t = None;
                        device.CreateTexture2D(&d, None, Some(&mut t))?;
                        staging = Some((t.unwrap(), d.Width, d.Height));
                    }
                    let (st, tw, th) = staging.as_ref().unwrap();
                    // A resized window reports its new size before the pool is resized.
                    let content = frame.ContentSize()?;
                    let (sx, sy, sw, sh) = match region {
                        Some((x, y, rw, rh)) => {
                            let (x, y) = (x.min(tw - 1), y.min(th - 1));
                            (x, y, rw.min(tw - x), rh.min(th - y))
                        }
                        None => (0, 0, (content.Width.max(1) as u32).min(*tw), (content.Height.max(1) as u32).min(*th)),
                    };
                    context.CopyResource(st, &tex);
                    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                    context.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                    // Unscaled frames are copied a row at a time.
                    let same_size = ((sw & !1), (sh & !1)) == (w, h);
                    if same_size {
                        for y in 0..h as usize {
                            let row = (map.pData as *const u8).add((sy as usize + y) * map.RowPitch as usize + sx as usize * 4);
                            std::ptr::copy_nonoverlapping(row, pixels.as_mut_ptr().add(y * w as usize * 4), w as usize * 4);
                        }
                    }
                    for y in 0..if same_size { 0 } else { h } {
                        let row = (map.pData as *const u8).add((sy + y * sh / h) as usize * map.RowPitch as usize) as *const u32;
                        for x in 0..w {
                            let p = row.add((sx + x * sw / w) as usize).read_unaligned();
                            let o = ((y * w + x) * 4) as usize;
                            pixels[o..o + 4].copy_from_slice(&p.to_le_bytes());
                        }
                    }
                    context.Unmap(st, 0);
                    frame.Close()?;
                    if window.is_some() && content != pool_size && content.Width > 0 && content.Height > 0 {
                        pool.Recreate(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, content)?;
                        pool_size = content;
                    }
                }
                if closed.load(Ordering::Relaxed) || window.is_some_and(|w| !IsWindow(w).as_bool()) {
                    return Err(Error::new(E_FAIL, "The captured window or display was closed; recording stopped."));
                }
                // Frames only arrive when the screen changes, so only a missing first frame is fatal.
                // Later gaps repeat the last frame.
                if staging.is_none() && started.elapsed() > Duration::from_secs(5) {
                    return Err(Error::new(E_FAIL, "No frame arrived; a minimised window cannot be recorded."));
                }

                if let Some(saves) = replay {
                    while let Ok(reply) = saves.try_recv() { saving.push(reply); }
                    let age = started.elapsed().saturating_sub(output.start);
                    let big = std::fs::metadata(&output.path).is_ok_and(|m| m.len() > max_bytes / 2);
                    // A save closes the current segment so the newest seconds are in it.
                    let wanted = !saving.is_empty() && output.frames > 0;
                    if ending.is_none() && (age >= SEGMENT || big || wanted) {
                        number += 1;
                        let now = started.elapsed();
                        let fresh = video.open(temp.join(format!("{number}.mp4")), auto.current, has_sound, false, now)?;
                        ending = Some((std::mem::replace(&mut output, fresh), now));
                        if !has_sound {
                            let (old, end) = ending.take().unwrap();
                            retiring.push(retire(old, end, ring.clone(), keep, max_bytes));
                        }
                    }
                }

                if staging.is_some() {
                    let buf = MFCreateMemoryBuffer(pixels.len() as u32)?;
                    let mut ptr = std::ptr::null_mut();
                    buf.Lock(&mut ptr, None, None)?;
                    std::ptr::copy_nonoverlapping(pixels.as_ptr(), ptr, pixels.len());
                    // Drawn on the copy, so a repeated frame is not blended twice.
                    let out = std::slice::from_raw_parts_mut(ptr, pixels.len());
                    if let Some(camera) = &camera {
                        camera.apply(out, w as usize, h as usize, cfg.camera_size, &cfg.camera_position, cfg.camera_round);
                    }
                    if let Some(mark) = &mark {
                        mark.apply(out, w as usize, h as usize);
                    }
                    buf.Unlock()?;
                    buf.SetCurrentLength(pixels.len() as u32)?;
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buf)?;
                    sample.SetSampleTime((started.elapsed().saturating_sub(output.start).as_nanos() / 100) as i64)?;
                    sample.SetSampleDuration(10_000_000 / fps as i64)?;
                    output.writer.WriteSample(output.video, &sample)?;
                    output.frames += 1;
                }
                if camera.as_ref().is_some_and(|c| c.failed()) {
                    camera = None;
                    status.lock().unwrap().error = Some("The camera is unavailable; recording without it.".into());
                }
                if let Some(sound) = sound.as_mut() {
                    if let Some(chunk) = sound.pull(started.elapsed(), split)? {
                        let boundary = output.start_frames();
                        if let Some((old, _)) = &ending { old.put(&chunk, boundary)?; }
                        output.put(&chunk, u64::MAX)?;
                        if chunk.start + chunk.main.len() as u64 / 2 >= boundary {
                            if let Some((old, end)) = ending.take() {
                                retiring.push(retire(old, end, ring.clone(), keep, max_bytes));
                            }
                        }
                    }
                }
                if ending.is_none() && !saving.is_empty() {
                    for thread in retiring.drain(..) { let _ = thread.join(); }
                    let segments: Vec<_> = ring.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
                    for reply in saving.drain(..) {
                        if segments.is_empty() {
                            let _ = reply.send(Err("Nothing to save.".into()));
                        } else {
                            save_replay(segments.clone(), keep, cfg.clone(), dir.clone(), reply);
                        }
                    }
                }
                {
                    let mut s = status.lock().unwrap();
                    s.elapsed_s = started.elapsed().as_secs();
                    s.bytes = std::fs::metadata(&output.path).map(|m| m.len()).unwrap_or(0)
                        + ring.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|s| s.bytes).sum::<u64>();
                    next += period;
                    due += 1;
                    while next < Instant::now() { next += period; s.dropped += 1; due += 1; dropped += 1; }
                }
                if measured.elapsed() >= Duration::from_secs(2) {
                    measured = Instant::now();
                    if auto_on {
                        if let Some(rate) = auto.step(due, dropped) {
                            if !set_bitrate(&output, rate) {
                                auto_on = false;
                                status.lock().unwrap().error =
                                    Some("This encoder cannot change bitrate while recording; it stays fixed.".into());
                            }
                        }
                    }
                    (due, dropped) = (0, 0);
                }
                if metered.elapsed() >= Duration::from_millis(500) {
                    metered = Instant::now();
                    let [system, mic] = [0, 1].map(|i| audio::PEAKS[i].swap(0, Ordering::Relaxed));
                    let mut s = status.lock().unwrap();
                    s.system_level = (cfg.system_audio && !sound_failed).then_some(system);
                    s.mic_level = (cfg.mic && !sound_failed).then_some(mic);
                }
                if !replaying && cfg.stop_after_s > 0 && started.elapsed().as_secs() >= cfg.stop_after_s {
                    return Ok(Some("Stopped: the time limit was reached."));
                }
                if checked.elapsed() >= Duration::from_secs(1) {
                    checked = Instant::now();
                    if !replaying && cfg.max_size_mb > 0 && status.lock().unwrap().bytes / 1_048_576 >= cfg.max_size_mb {
                        return Ok(Some("Stopped: the size limit was reached."));
                    }
                    let folder = output.path.parent().and_then(Path::to_str).unwrap_or_default();
                    if cfg.min_free_mb > 0 && free_mb(folder)? < cfg.min_free_mb {
                        return Ok(Some("Stopped: the disk is almost full."));
                    }
                }
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            Ok(None)
        };
        let result = capture();
        drop(sound);
        drop(camera);
        let _ = session.Close();
        let _ = pool.Close();
        if let Some((old, end)) = ending.take() {
            retiring.push(retire(old, end, ring.clone(), keep, max_bytes));
        }
        let frames = output.frames;
        let finished = output.finish();
        for thread in retiring { let _ = thread.join(); }
        if replaying {
            // Segments still being saved remove themselves when that is done.
            ring.lock().unwrap_or_else(|e| e.into_inner()).clear();
            // Succeeds only once the folder is empty.
            let _ = std::fs::remove_dir(&temp);
        }
        if let Some(reason) = result? {
            status.lock().unwrap().error = Some(reason.into());
        }
        finished?;
        if !replaying && cfg.container == "mkv" && frames > 0 {
            status.lock().unwrap().state = "saving".into();
            let mkv = path.with_extension("mkv");
            match super::remux::to_mkv(&path, &mkv) {
                Ok(()) => status.lock().unwrap().path = mkv.to_string_lossy().into_owned(),
                Err(_) => status.lock().unwrap().error = Some("MKV conversion failed; the recording was kept as MP4.".into()),
            }
        }
        Ok(())
    }
}

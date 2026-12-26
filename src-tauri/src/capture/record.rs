use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};

#[path = "audio.rs"]
mod audio;
use windows::core::{factory, Error, IInspectable, Interface, Result as WinResult, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Foundation::{BOOL, E_FAIL, POINT};
use windows::Win32::Graphics::{Direct3D11::*, Dxgi::IDXGIDevice, Gdi::*};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

#[derive(Clone, Default, Serialize)]
pub struct RecordingStatus {
    pub state: String, pub elapsed_s: u64, pub bytes: u64, pub dropped: u64,
    pub encoder: String, pub path: String, pub error: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(default)]
struct Config {
    resolution: String, custom_width: u32, custom_height: u32, fps: u32, bitrate_mbps: f64,
    codec: String, folder: String, filename: String, use_igpu: bool,
    quality: String, system_audio: bool, mic: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { resolution: "source".into(), custom_width: 1920, custom_height: 1080, fps: 60, bitrate_mbps: 20.0,
            codec: "h264".into(), folder: String::new(), filename: "weakia_{ts}".into(), use_igpu: false,
            quality: "high".into(), system_audio: false, mic: false }
    }
}

type Shared = Arc<Mutex<RecordingStatus>>;

pub struct Recorder { stop: Arc<AtomicBool>, status: Shared, thread: Option<std::thread::JoinHandle<()>> }

impl Recorder {
    pub fn start<T: Serialize>(cfg: &T) -> Result<Recorder, String> {
        let cfg: Config = serde_json::to_value(cfg).and_then(serde_json::from_value).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let status = Shared::default();
        let (tx, rx) = mpsc::channel();
        let (stop2, status2) = (stop.clone(), status.clone());
        let thread = std::thread::spawn(move || {
            let result = run(&cfg, &stop2, &status2, &tx);
            let mut s = status2.lock().unwrap();
            s.state = "idle".into();
            if let Err(e) = result {
                s.error = Some(e.message());
                let _ = tx.send(Err(e.message()));
            }
        });
        rx.recv().map_err(|e| e.to_string())??;
        Ok(Recorder { stop, status, thread: Some(thread) })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }

    pub fn status(&self) -> RecordingStatus { self.status.lock().unwrap().clone() }
}

fn output_path(cfg: &Config) -> String {
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let dir = if cfg.folder.is_empty() {
        format!("{}\\Videos\\weakia", std::env::var("USERPROFILE").unwrap_or_default())
    } else { cfg.folder.clone() };
    let _ = std::fs::create_dir_all(&dir);
    let name = cfg.filename.replace("{ts}", &ts.to_string());
    let path = format!("{dir}\\{name}.mp4");
    if std::path::Path::new(&path).exists() { format!("{dir}\\{name}_{ts}.mp4") } else { path }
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

fn run(cfg: &Config, stop: &AtomicBool, status: &Shared, ready: &mpsc::Sender<Result<(), String>>) -> WinResult<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
        let (device, gpu) = super::igpu::device(cfg.use_igpu).map_err(|e| Error::new(E_FAIL, e))?;
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(BOOL::from(true));
        let context = device.GetImmediateContext()?;

        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = interop.CreateForMonitor(monitor)?;
        let size = item.Size()?;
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
                .unwrap_or((size.Width as u32, size.Height as u32)),
        };
        let (w, h, fps) = ((w & !1).max(320), (h & !1).max(240), cfg.fps.clamp(1, 240));

        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.unwrap();
        manager.ResetDevice(&device, token)?;
        attrs.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;

        let path = output_path(cfg);
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_str()), None::<&IMFByteStream>, &attrs)?;
        let codec = if cfg.codec == "hevc" { MFVideoFormat_HEVC } else { MFVideoFormat_H264 };
        let output = media_type(&codec, w, h, fps)?;
        // Quality scales the chosen bitrate: high keeps it as entered.
        let scale = match cfg.quality.as_str() { "low" => 0.4, "medium" => 0.7, _ => 1.0 };
        output.SetUINT32(&MF_MT_AVG_BITRATE, (cfg.bitrate_mbps.clamp(1.0, 200.0) * scale * 1e6) as u32)?;
        let stream = writer.AddStream(&output)?;
        let input = media_type(&MFVideoFormat_RGB32, w, h, fps)?;
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
        writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>)?;
        let (mut sound, sound_failed) = audio::Audio::open(&writer, cfg.system_audio, cfg.mic)?;
        writer.BeginWriting()?;
        session.StartCapture()?;

        {
            let mut s = status.lock().unwrap();
            s.state = "recording".into();
            s.encoder = format!("{} on {gpu}", cfg.codec);
            s.path = path.clone();
            if sound_failed {
                s.error = Some("An audio device is unavailable; recording without it.".into());
            }
        }
        let _ = ready.send(Ok(()));

        let mut capture = || -> WinResult<()> {
            let period = Duration::from_secs_f64(1.0 / fps as f64);
            let (started, mut next) = (Instant::now(), Instant::now());
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let mut staging: Option<(ID3D11Texture2D, u32, u32)> = None;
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
                    let (st, sw, sh) = staging.as_ref().unwrap();
                    context.CopyResource(st, &tex);
                    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                    context.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                    // Unscaled frames are copied a row at a time.
                    let same_size = (*sw, *sh) == (w, h);
                    if same_size {
                        for y in 0..h as usize {
                            let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
                            std::ptr::copy_nonoverlapping(row, pixels.as_mut_ptr().add(y * w as usize * 4), w as usize * 4);
                        }
                    }
                    for y in 0..if same_size { 0 } else { h } {
                        let row = (map.pData as *const u8).add((y * *sh / h) as usize * map.RowPitch as usize) as *const u32;
                        for x in 0..w {
                            let p = row.add((x * *sw / w) as usize).read_unaligned();
                            let o = ((y * w + x) * 4) as usize;
                            pixels[o..o + 4].copy_from_slice(&p.to_le_bytes());
                        }
                    }
                    context.Unmap(st, 0);
                    frame.Close()?;
                }
                if closed.load(Ordering::Relaxed) {
                    return Err(Error::new(E_FAIL, "The captured display was closed; recording stopped."));
                }
                // Frames only arrive when the screen changes, so only a missing first frame is fatal.
                // Later gaps repeat the last frame.
                if staging.is_none() && started.elapsed() > Duration::from_secs(5) {
                    return Err(Error::new(E_FAIL, "No frame arrived from the display; recording stopped."));
                }
                if staging.is_some() {
                    let buf = MFCreateMemoryBuffer(pixels.len() as u32)?;
                    let mut ptr = std::ptr::null_mut();
                    buf.Lock(&mut ptr, None, None)?;
                    std::ptr::copy_nonoverlapping(pixels.as_ptr(), ptr, pixels.len());
                    buf.Unlock()?;
                    buf.SetCurrentLength(pixels.len() as u32)?;
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buf)?;
                    sample.SetSampleTime((started.elapsed().as_nanos() / 100) as i64)?;
                    sample.SetSampleDuration(10_000_000 / fps as i64)?;
                    writer.WriteSample(stream, &sample)?;
                }
                if let Some(sound) = sound.as_mut() {
                    sound.write(&writer, started.elapsed())?;
                }
                {
                    let mut s = status.lock().unwrap();
                    s.elapsed_s = started.elapsed().as_secs();
                    s.bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    next += period;
                    while next < Instant::now() { next += period; s.dropped += 1; }
                }
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            Ok(())
        };
        let result = capture();
        drop(sound);
        let _ = session.Close();
        let _ = pool.Close();
        let finished = writer.Finalize();
        result.and(finished)
    }
}
//! The webcam bubble. Frames are read on their own thread; the recorder blends in the latest one.

use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use windows::core::Result as WinResult;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

#[derive(Default)]
struct Frame { width: usize, height: usize, pixels: Vec<u8> }

pub struct Camera { stop: Arc<AtomicBool>, frame: Arc<Mutex<Frame>>, failed: Arc<AtomicBool> }

impl Camera {
    /// Opens the first webcam. Failure shows up later in `failed`, so recording never waits.
    pub fn start() -> Camera {
        let camera = Camera { stop: Arc::default(), frame: Arc::default(), failed: Arc::default() };
        let (stop, frame, failed) = (camera.stop.clone(), camera.frame.clone(), camera.failed.clone());
        std::thread::spawn(move || {
            if unsafe { read(&stop, &frame) }.is_err() { failed.store(true, Ordering::Relaxed); }
        });
        camera
    }

    pub fn failed(&self) -> bool { self.failed.load(Ordering::Relaxed) }

    /// Blends into a top-down BGRA frame. `size` is the bubble width in percent of the frame width.
    pub fn apply(&self, out: &mut [u8], w: usize, h: usize, size: u32, position: &str, round: bool) {
        let frame = self.frame.lock().unwrap_or_else(|e| e.into_inner());
        if frame.pixels.is_empty() { return; }
        let bw = (w * size.clamp(8, 50) as usize / 100).max(32);
        // A round bubble is square; otherwise the camera's shape is kept.
        let bh = if round { bw } else { bw * frame.height / frame.width.max(1) };
        let (bw, bh) = (bw.min(w), bh.min(h));
        let margin = h / 50;
        let left = if position.ends_with("left") { margin } else { w.saturating_sub(bw + margin) };
        let top = if position.starts_with("top") { margin } else { h.saturating_sub(bh + margin) };
        // The centre part of the camera picture with the bubble's shape.
        let cw = frame.width.min(frame.height * bw / bh);
        let ch = frame.height.min(frame.width * bh / bw);
        let (cx, cy) = ((frame.width - cw) / 2, (frame.height - ch) / 2);
        let r = bw as i64 / 2;
        for y in 0..bh.min(h - top) {
            for x in 0..bw.min(w - left) {
                if round {
                    let (dx, dy) = (x as i64 - r, y as i64 - r);
                    if dx * dx + dy * dy > r * r { continue; }
                }
                let from = ((cy + y * ch / bh) * frame.width + cx + x * cw / bw) * 4;
                let to = ((top + y) * w + left + x) * 4;
                out[to..to + 3].copy_from_slice(&frame.pixels[from..from + 3]);
            }
        }
    }
}

impl Drop for Camera {
    // The thread is not joined: a stuck driver must not hold up saving the recording.
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

unsafe fn device() -> WinResult<IMFMediaSource> {
    let mut attrs = None;
    MFCreateAttributes(&mut attrs, 1)?;
    let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
    attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
    let (mut list, mut count) = (std::ptr::null_mut::<Option<IMFActivate>>(), 0u32);
    MFEnumDeviceSources(&attrs, &mut list, &mut count)?;
    // Every entry is taken so that each one is released.
    let devices: Vec<IMFActivate> = (0..count as usize).filter_map(|i| std::ptr::read(list.add(i))).collect();
    CoTaskMemFree(Some(list as *const _));
    devices.first().ok_or_else(windows::core::Error::empty)?.ActivateObject()
}

unsafe fn read(stop: &AtomicBool, shared: &Mutex<Frame>) -> WinResult<()> {
    CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    let source = device()?;
    let mut attrs = None;
    MFCreateAttributes(&mut attrs, 1)?;
    let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
    attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
    let reader = MFCreateSourceReaderFromMediaSource(&source, &attrs)?;
    // MF_SOURCE_READER_FIRST_VIDEO_STREAM
    const VIDEO: u32 = 0xFFFF_FFFC;
    let wanted = MFCreateMediaType()?;
    wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    reader.SetCurrentMediaType(VIDEO, None, &wanted)?;
    let actual = reader.GetCurrentMediaType(VIDEO)?;
    let size = actual.GetUINT64(&MF_MT_FRAME_SIZE)?;
    let (width, height) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
    // A negative stride means the rows run bottom-up.
    let flipped = actual.GetUINT32(&MF_MT_DEFAULT_STRIDE).is_ok_and(|s| (s as i32) < 0);
    let result = (|| -> WinResult<()> {
        while !stop.load(Ordering::Relaxed) {
            let (mut flags, mut sample) = (0u32, None);
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { break; }
            let Some(sample) = sample else { continue };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut ptr, None, Some(&mut len))?;
            if len as usize >= width * height * 4 && width > 0 && height > 0 {
                let data = std::slice::from_raw_parts(ptr, width * height * 4);
                let mut frame = shared.lock().unwrap_or_else(|e| e.into_inner());
                (frame.width, frame.height) = (width, height);
                frame.pixels.clear();
                if flipped {
                    for row in data.chunks_exact(width * 4).rev() { frame.pixels.extend_from_slice(row); }
                } else {
                    frame.pixels.extend_from_slice(data);
                }
            }
            buffer.Unlock()?;
        }
        Ok(())
    })();
    let _ = source.Shutdown();
    result
}

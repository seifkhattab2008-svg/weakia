//! System sound (WASAPI loopback) and microphone as 48 kHz 16-bit stereo,
//! mixed into one stream or kept apart.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::core::Result;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// Audio is written this far behind the clock, so late packets still make it in.
const DELAY: u64 = RATE as u64 / 10;

/// Silences the microphone while the recording goes on.
pub static MIC_MUTED: AtomicBool = AtomicBool::new(false);
/// Loudest sample since last read, in percent: system sound, microphone.
pub static PEAKS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

struct Source {
    loopback: bool,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    queue: VecDeque<i16>,
}

impl Source {
    unsafe fn open(devices: &IMMDeviceEnumerator, loopback: bool) -> Result<Source> {
        let device = devices.GetDefaultAudioEndpoint(if loopback { eRender } else { eCapture }, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if loopback {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok(Source { loopback, client, capture, queue: VecDeque::new() })
    }

    unsafe fn drain(&mut self) -> Result<()> {
        while self.capture.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
            self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let count = frames as usize * CHANNELS;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                self.queue.extend(std::iter::repeat(0).take(count));
            } else {
                self.queue.extend(std::slice::from_raw_parts(data as *const i16, count));
            }
            self.capture.ReleaseBuffer(frames)?;
        }
        // Bounds drift between the device clock and ours.
        let limit = RATE as usize / 2 * CHANNELS;
        if self.queue.len() > limit {
            self.queue.drain(..self.queue.len() - limit);
        }
        Ok(())
    }
}

pub struct Audio {
    sources: Vec<Source>,
    taken: u64,
}

/// Sound that is due: its position on the recording clock, in audio frames.
pub struct Chunk {
    pub start: u64,
    /// The mix, or the system sound alone when the microphone is kept apart.
    pub main: Vec<i16>,
    pub mic: Option<Vec<i16>>,
}

unsafe fn audio_type(subtype: &windows::core::GUID, bytes_per_second: u32) -> Result<IMFMediaType> {
    let t = MFCreateMediaType()?;
    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
    t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
    Ok(t)
}

/// Adds an AAC stream to a writer (before BeginWriting).
pub unsafe fn add_stream(writer: &IMFSinkWriter) -> Result<u32> {
    let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, 24_000)?)?;
    let input = audio_type(&MFAudioFormat_PCM, RATE * 4)?;
    input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
    writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>)?;
    Ok(stream)
}

/// Writes PCM that starts `start` audio frames into the file.
pub unsafe fn put(writer: &IMFSinkWriter, stream: u32, start: u64, pcm: &[i16]) -> Result<()> {
    if pcm.is_empty() { return Ok(()); }
    let bytes = (pcm.len() * 2) as u32;
    let buf = MFCreateMemoryBuffer(bytes)?;
    let mut ptr = std::ptr::null_mut();
    buf.Lock(&mut ptr, None, None)?;
    std::ptr::copy_nonoverlapping(pcm.as_ptr(), ptr as *mut i16, pcm.len());
    buf.Unlock()?;
    buf.SetCurrentLength(bytes)?;
    let sample = MFCreateSample()?;
    sample.AddBuffer(&buf)?;
    sample.SetSampleTime((start * 10_000_000 / RATE as u64) as i64)?;
    sample.SetSampleDuration(((pcm.len() / CHANNELS) as u64 * 10_000_000 / RATE as u64) as i64)?;
    writer.WriteSample(stream, &sample)
}

impl Audio {
    /// The flag is true if a wanted device could not be opened; recording continues without it.
    pub unsafe fn open(system: bool, mic: bool) -> Result<(Option<Audio>, bool)> {
        if !system && !mic {
            return Ok((None, false));
        }
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let mut sources = Vec::new();
        let mut failed = false;
        for (wanted, loopback) in [(system, true), (mic, false)] {
            if wanted {
                match Source::open(&devices, loopback) {
                    Ok(s) => sources.push(s),
                    Err(_) => failed = true,
                }
            }
        }
        if sources.is_empty() {
            return Ok((None, failed));
        }
        Ok((Some(Audio { sources, taken: 0 }), failed))
    }

    /// True when there is both system sound and a microphone to separate.
    pub fn has_both(&self) -> bool { self.sources.len() == 2 }

    /// Everything due by `elapsed`. Silence fills gaps, because loopback
    /// delivers nothing while nothing plays.
    pub unsafe fn pull(&mut self, elapsed: std::time::Duration, split: bool) -> Result<Option<Chunk>> {
        for s in &mut self.sources {
            s.drain()?;
        }
        let due = (elapsed.as_secs_f64() * RATE as f64) as u64;
        let frames = due.saturating_sub(DELAY).saturating_sub(self.taken);
        if frames == 0 {
            return Ok(None);
        }
        let count = frames as usize * CHANNELS;
        let split = split && self.has_both();
        let mut mix = vec![0i32; count];
        let mut apart = split.then(|| vec![0i16; count]);
        for s in &mut self.sources {
            let take = count.min(s.queue.len());
            let muted = !s.loopback && MIC_MUTED.load(Ordering::Relaxed);
            let mut peak = 0u32;
            for (i, sample) in s.queue.drain(..take).enumerate() {
                if muted { continue; }
                match apart.as_mut() {
                    Some(mic) if !s.loopback => mic[i] = sample,
                    _ => mix[i] += sample as i32,
                }
                peak = peak.max(sample.unsigned_abs() as u32);
            }
            PEAKS[usize::from(!s.loopback)].fetch_max(peak * 100 / 32768, Ordering::Relaxed);
        }
        let start = self.taken;
        self.taken += frames;
        let main = mix.into_iter().map(|v| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16).collect();
        Ok(Some(Chunk { start, main, mic: apart }))
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        for s in &self.sources {
            unsafe {
                let _ = s.client.Stop();
            }
        }
    }
}

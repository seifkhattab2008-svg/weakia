//! System sound (WASAPI loopback) and microphone, mixed to 48 kHz 16-bit stereo.

use std::collections::VecDeque;
use windows::core::Result;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// Audio is written this far behind the clock, so late packets still make it in.
const DELAY: u64 = RATE as u64 / 10;

struct Source {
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
        Ok(Source { client, capture, queue: VecDeque::new() })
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
    written: u64,
    mix: Vec<i32>,
    stream: u32,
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

impl Audio {
    /// Adds an AAC stream to the writer (before BeginWriting). The flag is true
    /// if a wanted device could not be opened; recording continues without it.
    pub unsafe fn open(writer: &IMFSinkWriter, system: bool, mic: bool) -> Result<(Option<Audio>, bool)> {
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
        let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, 24_000)?)?;
        let input = audio_type(&MFAudioFormat_PCM, RATE * 4)?;
        input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        writer.SetInputMediaType(stream, &input, None::<&IMFAttributes>)?;
        Ok((Some(Audio { sources, written: 0, mix: Vec::new(), stream }), failed))
    }

    /// Writes everything due by `elapsed`. Silence fills gaps, because loopback
    /// delivers nothing while nothing plays.
    pub unsafe fn write(&mut self, writer: &IMFSinkWriter, elapsed: std::time::Duration) -> Result<()> {
        for s in &mut self.sources {
            s.drain()?;
        }
        let due = (elapsed.as_secs_f64() * RATE as f64) as u64;
        let frames = due.saturating_sub(DELAY).saturating_sub(self.written);
        if frames == 0 {
            return Ok(());
        }
        let count = frames as usize * CHANNELS;
        self.mix.clear();
        self.mix.resize(count, 0);
        for s in &mut self.sources {
            let take = count.min(s.queue.len());
            for (out, sample) in self.mix.iter_mut().zip(s.queue.drain(..take)) {
                *out += sample as i32;
            }
        }
        let bytes = (count * 2) as u32;
        let buf = MFCreateMemoryBuffer(bytes)?;
        let mut ptr = std::ptr::null_mut();
        buf.Lock(&mut ptr, None, None)?;
        let out = std::slice::from_raw_parts_mut(ptr as *mut i16, count);
        for (o, v) in out.iter_mut().zip(&self.mix) {
            *o = (*v).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
        buf.Unlock()?;
        buf.SetCurrentLength(bytes)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buf)?;
        sample.SetSampleTime((self.written * 10_000_000 / RATE as u64) as i64)?;
        sample.SetSampleDuration((frames * 10_000_000 / RATE as u64) as i64)?;
        writer.WriteSample(self.stream, &sample)?;
        self.written += frames;
        Ok(())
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

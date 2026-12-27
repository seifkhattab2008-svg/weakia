//! Copies encoded samples from finished files into a new one without re-encoding.
//! Trimming, instant replay and the MKV container all go through here.

use std::io::BufWriter;
use std::path::{Path, PathBuf};
use windows::core::{Error, GUID, HSTRING, PROPVARIANT, Result as WinResult};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use super::mkv;

fn fail(message: &str) -> Error { Error::new(E_FAIL, message) }

struct Stream { kind: IMFMediaType, video: bool }

unsafe fn open(path: &Path) -> WinResult<(IMFSourceReader, Vec<Stream>)> {
    let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None::<&IMFAttributes>)?;
    let mut streams = Vec::new();
    // The native type is never replaced, so samples stay encoded.
    while let Ok(kind) = reader.GetNativeMediaType(streams.len() as u32, 0) {
        let video = kind.GetGUID(&MF_MT_MAJOR_TYPE)? == MFMediaType_Video;
        reader.SetStreamSelection(streams.len() as u32, true)?;
        streams.push(Stream { kind, video });
    }
    if !streams.iter().any(|s| s.video) { return Err(fail("The file has no video.")); }
    Ok((reader, streams))
}

/// The next sample in file order, or None at the end of every stream.
unsafe fn next(reader: &IMFSourceReader, ended: &mut [bool]) -> WinResult<Option<(usize, IMFSample)>> {
    while ended.iter().any(|e| !e) {
        let (mut index, mut flags, mut time, mut sample) = (0u32, 0u32, 0i64, None);
        // MF_SOURCE_READER_ANY_STREAM
        reader.ReadSample(0xFFFF_FFFE, 0, Some(&mut index), Some(&mut flags), Some(&mut time), Some(&mut sample))?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if let Some(e) = ended.get_mut(index as usize) { *e = true; }
        }
        if let Some(sample) = sample { return Ok(Some((index as usize, sample))); }
    }
    Ok(None)
}

fn keyframe(sample: &IMFSample) -> bool {
    unsafe { sample.GetUINT32(&MFSampleExtension_CleanPoint) }.is_ok_and(|v| v != 0)
}

/// The parts of the output in order: a file and where it starts on the output clock.
pub struct Part { pub path: PathBuf, pub offset: i64 }

struct Output { writer: IMFSinkWriter, streams: Vec<u32> }

unsafe fn mp4_writer(path: &Path, streams: &[Stream]) -> WinResult<Output> {
    let mut attrs = None;
    MFCreateAttributes(&mut attrs, 1)?;
    let attrs = attrs.ok_or_else(|| fail("No attributes."))?;
    attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
    let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None::<&IMFByteStream>, &attrs)?;
    let mut ids = Vec::new();
    for s in streams {
        let id = writer.AddStream(&s.kind)?;
        writer.SetInputMediaType(id, &s.kind, None::<&IMFAttributes>)?;
        ids.push(id);
    }
    writer.BeginWriting()?;
    Ok(Output { writer, streams: ids })
}

/// Writes `parts` to a new MP4. `from` and `to` (100 ns) cut the first part; the cut
/// starts on the keyframe at or before `from`.
unsafe fn copy(parts: &[Part], out: &Path, from: i64, to: Option<i64>) -> WinResult<()> {
    let mut output: Option<Output> = None;
    let mut written = 0u64;
    // Where the first part was actually cut; later parts move back by the same amount.
    let mut cut = 0;
    for (number, part) in parts.iter().enumerate() {
        let (reader, streams) = open(&part.path)?;
        if output.is_none() { output = Some(mp4_writer(out, &streams)?); }
        let output = output.as_ref().ok_or_else(|| fail("No writer."))?;
        if from > 0 && number == 0 {
            reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(from))?;
        }
        // In the first part the first video sample becomes zero; later parts follow on.
        let mut base = (number > 0).then_some(0);
        let offset = if number > 0 { part.offset - cut } else { 0 };
        let mut ended = vec![false; streams.len()];
        let mut early: Vec<(usize, IMFSample)> = Vec::new();
        let mut put = |i: usize, sample: &IMFSample, base: i64| -> WinResult<()> {
            let time = sample.GetSampleTime()?;
            if time < base || to.is_some_and(|to| time >= to) { return Ok(()); }
            let Some(&id) = output.streams.get(i) else { return Ok(()) };
            sample.SetSampleTime(time - base + offset)?;
            if let Ok(dts) = sample.GetUINT64(&MFSampleExtension_DecodeTimestamp) {
                sample.SetUINT64(&MFSampleExtension_DecodeTimestamp, (dts as i64 - base + offset) as u64)?;
            }
            output.writer.WriteSample(id, sample)?;
            written += 1;
            Ok(())
        };
        while let Some((i, sample)) = next(&reader, &mut ended)? {
            // Stop once the video has passed the end; other streams have caught up by then.
            if streams[i].video && to.is_some_and(|to| sample.GetSampleTime().is_ok_and(|t| t >= to + 5_000_000)) { break; }
            match base {
                Some(base) => put(i, &sample, base)?,
                None if streams[i].video => {
                    let first = sample.GetSampleTime()?;
                    base = Some(first);
                    cut = first;
                    put(i, &sample, first)?;
                    for (i, s) in early.drain(..) { put(i, &s, first)?; }
                }
                None => early.push((i, sample)),
            }
        }
    }
    let output = output.ok_or_else(|| fail("Nothing to save."))?;
    output.writer.Finalize()?;
    if written == 0 { return Err(fail("Nothing to save.")); }
    Ok(())
}

unsafe fn blob(kind: &IMFMediaType, key: &GUID) -> Vec<u8> {
    let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
    if kind.GetAllocatedBlob(key, &mut data, &mut len).is_err() || data.is_null() { return Vec::new(); }
    let out = std::slice::from_raw_parts(data, len as usize).to_vec();
    CoTaskMemFree(Some(data as *const _));
    out
}

unsafe fn bytes(sample: &IMFSample) -> WinResult<Vec<u8>> {
    let buffer = sample.ConvertToContiguousBuffer()?;
    let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
    buffer.Lock(&mut ptr, None, Some(&mut len))?;
    let out = std::slice::from_raw_parts(ptr, len as usize).to_vec();
    buffer.Unlock()?;
    Ok(out)
}

/// Rewrites a finished MP4 as Matroska.
unsafe fn matroska(source: &Path, out: &Path) -> WinResult<()> {
    let (reader, streams) = open(source)?;
    let io = |e: std::io::Error| Error::new(E_FAIL, e.to_string());
    let mut tracks = Vec::new();
    for s in &streams {
        let get32 = |key| s.kind.GetUINT32(key).unwrap_or(0);
        let mut track = mkv::Track { video: s.video, hevc: false, width: 0, height: 0, rate: 0, channels: 0, private: Vec::new() };
        if s.video {
            track.hevc = s.kind.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_HEVC;
            let size = s.kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
            (track.width, track.height) = ((size >> 32) as u32, size as u32);
            track.private = mkv::codec_private(&blob(&s.kind, &MF_MT_MPEG_SEQUENCE_HEADER), track.hevc).unwrap_or_default();
        } else {
            track.rate = get32(&MF_MT_AUDIO_SAMPLES_PER_SECOND);
            track.channels = get32(&MF_MT_AUDIO_NUM_CHANNELS);
            // The AudioSpecificConfig follows 12 bytes of wave format fields.
            let user = blob(&s.kind, &MF_MT_USER_DATA);
            track.private = user.get(12..).filter(|c| !c.is_empty()).map_or_else(|| vec![0x11, 0x90], <[u8]>::to_vec);
        }
        tracks.push(track);
    }
    // Without a sequence header the parameter sets come from the first keyframe.
    if let Some(v) = streams.iter().position(|s| s.video) {
        if tracks[v].private.is_empty() {
            let mut ended = vec![false; streams.len()];
            while let Some((i, sample)) = next(&reader, &mut ended)? {
                if i != v { continue; }
                tracks[v].private = mkv::codec_private(&bytes(&sample)?, tracks[v].hevc)
                    .ok_or_else(|| fail("The video header could not be read."))?;
                break;
            }
            reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64))?;
        }
    }
    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(out).map_err(io)?;
    let mut writer = mkv::Writer::new(BufWriter::new(file), &tracks).map_err(io)?;
    let mut ended = vec![false; streams.len()];
    while let Some((i, sample)) = next(&reader, &mut ended)? {
        let time = sample.GetSampleTime()? / 10_000;
        let duration = sample.GetSampleDuration().unwrap_or(0) / 10_000;
        let mut data = bytes(&sample)?;
        let video = streams[i].video;
        if video { data = mkv::length_prefixed(&data); }
        writer.sample(i, time, duration, !video || keyframe(&sample), &data).map_err(io)?;
    }
    writer.finish().map_err(io)?;
    Ok(())
}

/// Starts COM and Media Foundation on the calling thread.
pub fn init() -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| e.message())
    }
}

fn partial(out: &Path, ext: &str) -> PathBuf {
    out.with_extension(format!("partial.{ext}"))
}

/// Produces `out` (MP4 or MKV by its extension) from the parts. Nothing is left
/// behind on failure, and an existing file is never replaced.
pub fn save(parts: &[Part], out: &Path, from: i64, to: Option<i64>) -> Result<(), String> {
    init()?;
    if out.exists() { return Err("A file with that name already exists.".into()); }
    let matroska_wanted = out.extension().is_some_and(|x| x.eq_ignore_ascii_case("mkv"));
    let temp = partial(out, "mp4");
    let temp_mkv = partial(out, "mkv");
    let result = unsafe { copy(parts, &temp, from, to) }.and_then(|_| {
        if matroska_wanted { unsafe { matroska(&temp, &temp_mkv) } } else { Ok(()) }
    }).map_err(|e| e.message()).and_then(|_| {
        std::fs::rename(if matroska_wanted { &temp_mkv } else { &temp }, out).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_file(&temp);
    let _ = std::fs::remove_file(&temp_mkv);
    result
}

/// Turns a finished MP4 recording into MKV. The MP4 is removed only after that worked.
pub fn to_mkv(source: &Path, out: &Path) -> Result<(), String> {
    init()?;
    if out.exists() { return Err("A file with that name already exists.".into()); }
    let temp = partial(out, "mkv");
    let result = unsafe { matroska(source, &temp) }.map_err(|e| e.message())
        .and_then(|_| std::fs::rename(&temp, out).map_err(|e| e.to_string()));
    match &result {
        Ok(()) => { let _ = std::fs::remove_file(source); }
        Err(_) => { let _ = std::fs::remove_file(&temp); }
    }
    result
}

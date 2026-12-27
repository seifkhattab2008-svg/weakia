//! A small Matroska writer: one H.264 or HEVC video track and AAC audio tracks.
//! It only repackages encoded samples, so it needs no external crate.

use std::io::{self, Seek, SeekFrom, Write};

pub struct Track {
    pub video: bool,
    pub hevc: bool,
    pub width: u32,
    pub height: u32,
    pub rate: u32,
    pub channels: u32,
    /// avcC / hvcC for video, AudioSpecificConfig for AAC.
    pub private: Vec<u8>,
}

/// The NAL units of a sample, whether it uses start codes or 4-byte lengths.
pub fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut units = Vec::new();
    let mut at = 0;
    while at + 4 <= data.len() {
        let len = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
        if len == 0 || len > data.len() - at - 4 { break; }
        units.push(&data[at + 4..at + 4 + len]);
        at += 4 + len;
    }
    if at == data.len() && !units.is_empty() { return units; }
    units.clear();
    let mut start = None;
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i..i + 3] == [0, 0, 1] {
            if let Some(s) = start {
                // A zero before the start code belongs to a 4-byte start code.
                let end = if i > s && data[i - 1] == 0 { i - 1 } else { i };
                units.push(&data[s..end]);
            }
            start = Some(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    if let Some(s) = start { units.push(&data[s..]); }
    units.retain(|u| !u.is_empty());
    units
}

/// The same units, each with a 4-byte length in front, as Matroska stores them.
pub fn length_prefixed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    for unit in nal_units(data) {
        out.extend_from_slice(&(unit.len() as u32).to_be_bytes());
        out.extend_from_slice(unit);
    }
    out
}

/// Removes the 00 00 03 escapes of a NAL unit.
fn unescape(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &b in unit {
        if zeros >= 2 && b == 3 { zeros = 0; continue; }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

fn nal_array(out: &mut Vec<u8>, units: &[&[u8]]) {
    for u in units {
        out.extend_from_slice(&(u.len() as u16).to_be_bytes());
        out.extend_from_slice(u);
    }
}

/// Builds avcC or hvcC from data that contains the parameter sets.
pub fn codec_private(data: &[u8], hevc: bool) -> Option<Vec<u8>> {
    let units = nal_units(data);
    if !hevc {
        let pick = |kind| units.iter().copied().filter(|u| u[0] & 0x1f == kind).collect::<Vec<_>>();
        let (sps, pps) = (pick(7), pick(8));
        let first = sps.first().filter(|s| s.len() >= 4)?;
        if pps.is_empty() { return None; }
        let mut out = vec![1, first[1], first[2], first[3], 0xff, 0xe0 | sps.len().min(31) as u8];
        nal_array(&mut out, &sps);
        out.push(pps.len().min(255) as u8);
        nal_array(&mut out, &pps);
        return Some(out);
    }
    let pick = |kind| units.iter().copied().filter(|u| (u[0] >> 1) & 0x3f == kind).collect::<Vec<_>>();
    let sets = [(32u8, pick(32)), (33, pick(33)), (34, pick(34))];
    if sets.iter().any(|s| s.1.is_empty()) { return None; }
    // NAL header (2), one byte of ids and layer count, then 12 bytes of profile, tier and level.
    let sps = unescape(sets[1].1[0]);
    if sps.len() < 15 { return None; }
    let mut out = vec![1];
    out.extend_from_slice(&sps[3..15]);
    // No segmentation or parallelism hints, 4:2:0, 8-bit, 4-byte lengths, three arrays.
    out.extend_from_slice(&[0xf0, 0, 0xfc, 0xfd, 0xf8, 0xf8, 0, 0, 0x0f, 3]);
    for (kind, units) in &sets {
        out.push(0x80 | kind);
        out.extend_from_slice(&(units.len() as u16).to_be_bytes());
        nal_array(&mut out, units);
    }
    Some(out)
}

fn id_bytes(id: u32) -> Vec<u8> {
    id.to_be_bytes().into_iter().skip_while(|&b| b == 0).collect()
}

/// An 8-byte size, which is always valid and can be patched later.
fn size8(n: u64) -> [u8; 8] { (n | 1 << 56).to_be_bytes() }

fn element(id: u32, body: &[u8]) -> Vec<u8> {
    let mut out = id_bytes(id);
    out.extend_from_slice(&size8(body.len() as u64));
    out.extend_from_slice(body);
    out
}

fn uint(id: u32, v: u64) -> Vec<u8> { element(id, &v.to_be_bytes()) }
fn text(id: u32, v: &str) -> Vec<u8> { element(id, v.as_bytes()) }
fn float(id: u32, v: f64) -> Vec<u8> { element(id, &v.to_be_bytes()) }

pub struct Writer<W: Write + Seek> {
    out: W,
    /// Where the body of the segment starts.
    segment: u64,
    duration_at: u64,
    cues_at: u64,
    cluster: Vec<u8>,
    cluster_ms: i64,
    cues: Vec<(u64, u64)>,
    video_track: u64,
    end_ms: i64,
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(mut out: W, tracks: &[Track]) -> io::Result<Self> {
        let header = [uint(0x4286, 1), uint(0x42F7, 1), uint(0x42F2, 4), uint(0x42F3, 8),
            text(0x4282, "matroska"), uint(0x4287, 4), uint(0x4285, 2)].concat();
        out.write_all(&element(0x1A45DFA3, &header))?;
        out.write_all(&id_bytes(0x18538067))?;
        out.write_all(&size8(0))?;
        let segment = out.stream_position()?;

        // SeekHead with one entry, so players find the cues at the end.
        let seek = |pos: u64| element(0x114D9B74, &element(0x4DBB,
            &[element(0x53AB, &id_bytes(0x1C53BB6B)), uint(0x53AC, pos)].concat()));
        let head = seek(0);
        // The position is the last 8 bytes of the SeekHead.
        let cues_at = segment + head.len() as u64 - 8;
        out.write_all(&head)?;

        let info = [uint(0x2AD7B1, 1_000_000), text(0x4D80, "weakia"), text(0x5741, "weakia"),
            float(0x4489, 0.0)].concat();
        let info = element(0x1549A966, &info);
        let duration_at = out.stream_position()? + info.len() as u64 - 8;
        out.write_all(&info)?;

        let mut entries = Vec::new();
        let mut video_track = 1;
        for (i, t) in tracks.iter().enumerate() {
            let number = i as u64 + 1;
            let codec = match (t.video, t.hevc) {
                (true, true) => "V_MPEGH/ISO/HEVC",
                (true, false) => "V_MPEG4/ISO/AVC",
                _ => "A_AAC",
            };
            let mut entry = [uint(0xD7, number), uint(0x73C5, number), uint(0x83, if t.video { 1 } else { 2 }),
                uint(0x9C, 0), text(0x86, codec), element(0x63A2, &t.private)].concat();
            if t.video {
                video_track = number;
                entry.extend(element(0xE0, &[uint(0xB0, t.width.into()), uint(0xBA, t.height.into())].concat()));
            } else {
                entry.extend(element(0xE1, &[float(0xB5, t.rate.into()), uint(0x9F, t.channels.into())].concat()));
            }
            entries.extend(element(0xAE, &entry));
        }
        out.write_all(&element(0x1654AE6B, &entries))?;
        Ok(Writer { out, segment, duration_at, cues_at, cluster: Vec::new(), cluster_ms: 0,
            cues: Vec::new(), video_track, end_ms: 0 })
    }

    fn flush_cluster(&mut self) -> io::Result<()> {
        if self.cluster.is_empty() { return Ok(()); }
        let mut body = uint(0xE7, self.cluster_ms as u64);
        body.append(&mut self.cluster);
        self.out.write_all(&element(0x1F43B675, &body))
    }

    /// `track` counts from 0. Samples are given in decode order; times are presentation times.
    pub fn sample(&mut self, track: usize, ms: i64, duration_ms: i64, key: bool, data: &[u8]) -> io::Result<()> {
        let number = track as u64 + 1;
        let ms = ms.max(0);
        let video_key = key && number == self.video_track;
        let offset = ms - self.cluster_ms;
        if self.cluster.is_empty() || video_key || offset > 30_000 || offset < -30_000 || self.cluster.len() > 8 << 20 {
            self.flush_cluster()?;
            self.cluster_ms = ms;
            if video_key {
                self.cues.push((ms as u64, self.out.stream_position()? - self.segment));
            }
        }
        let relative = (ms - self.cluster_ms) as i16;
        self.cluster.push(0xA3);
        self.cluster.extend_from_slice(&size8(data.len() as u64 + 4));
        self.cluster.push(0x80 | number as u8);
        self.cluster.extend_from_slice(&relative.to_be_bytes());
        self.cluster.push(if key { 0x80 } else { 0 });
        self.cluster.extend_from_slice(data);
        self.end_ms = self.end_ms.max(ms + duration_ms);
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.flush_cluster()?;
        let cues_pos = self.out.stream_position()? - self.segment;
        let points: Vec<u8> = self.cues.iter().flat_map(|&(ms, pos)| element(0xBB, &[uint(0xB3, ms),
            element(0xB7, &[uint(0xF7, self.video_track), uint(0xF1, pos)].concat())].concat())).collect();
        self.out.write_all(&element(0x1C53BB6B, &points))?;
        let end = self.out.stream_position()?;
        self.out.seek(SeekFrom::Start(self.segment - 8))?;
        self.out.write_all(&size8(end - self.segment))?;
        self.out.seek(SeekFrom::Start(self.cues_at))?;
        self.out.write_all(&cues_pos.to_be_bytes())?;
        self.out.seek(SeekFrom::Start(self.duration_at))?;
        self.out.write_all(&(self.end_ms as f64).to_be_bytes())?;
        self.out.seek(SeekFrom::Start(end))?;
        self.out.flush()?;
        Ok(self.out)
    }
}

/// Seconds, from the header of a file this writer made. None for other layouts.
pub fn duration_s(head: &[u8]) -> Option<u64> {
    // Duration element: id 0x4489, 8-byte size of 8, then the float in milliseconds.
    let mark = [0x44, 0x89, 1, 0, 0, 0, 0, 0, 0, 8];
    let at = head.windows(mark.len()).position(|w| w == mark)? + mark.len();
    let ms = f64::from_be_bytes(head.get(at..at + 8)?.try_into().ok()?);
    (ms > 0.0).then_some((ms / 1000.0) as u64)
}

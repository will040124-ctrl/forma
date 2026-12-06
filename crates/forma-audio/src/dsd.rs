//! Pure-Rust DSD (`.dsf` / `.dff`) header probe, FIR low-pass PCM decimator,
//! and DoP v1.1 (`0x05` / `0xFA`) bit-perfect frame packer.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::decode::{AudioSpec, DecodeError, Probe};

pub fn is_dsd_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("dsf") || e.eq_ignore_ascii_case("dff"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Container {
    Dsf,
    Dff,
}

#[derive(Clone, Debug)]
struct DsdHeader {
    container: Container,
    dsd_rate: u32,
    channels: u16,
    sample_count_per_ch: u64,
    block_size_per_ch: usize,
    lsb_first: bool,
    data_offset: u64,
    data_bytes: u64,
}

impl DsdHeader {
    fn codec_name(&self) -> String {
        match self.dsd_rate {
            2_822_400 => "DSD64".into(),
            5_644_800 => "DSD128".into(),
            11_289_600 => "DSD256".into(),
            22_579_200 => "DSD512".into(),
            r => format!("DSD{}k", r / 1000),
        }
    }

    fn duration(&self) -> f64 {
        if self.dsd_rate == 0 {
            0.0
        } else {
            self.sample_count_per_ch as f64 / f64::from(self.dsd_rate)
        }
    }

    pub(crate) fn pcm_rate(&self) -> u32 {
        match self.dsd_rate {
            r if r >= 11_289_600 => 176_400,
            r if r >= 5_644_800 => 88_200,
            _ => 44_100,
        }
    }

    pub(crate) fn dop_rate(&self) -> u32 {
        (self.dsd_rate / 16).max(176_400)
    }
}

fn read_exact_at(file: &mut File, offset: u64, buf: &mut [u8]) -> Result<(), DecodeError> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| DecodeError::Io(e.to_string()))?;
    file.read_exact(buf)
        .map_err(|e| DecodeError::Io(e.to_string()))
}

fn parse_dsf(file: &mut File) -> Result<DsdHeader, DecodeError> {
    let mut dsd_hdr = [0u8; 28];
    read_exact_at(file, 0, &mut dsd_hdr)?;
    if &dsd_hdr[0..4] != b"DSD " {
        return Err(DecodeError::Unsupported);
    }
    let fmt_offset = u64::from_le_bytes(dsd_hdr[4..12].try_into().unwrap());
    let mut fmt = [0u8; 52];
    read_exact_at(file, fmt_offset, &mut fmt)?;
    if &fmt[0..4] != b"fmt " {
        return Err(DecodeError::Decode("DSF missing fmt chunk".into()));
    }
    let fmt_size = u64::from_le_bytes(fmt[4..12].try_into().unwrap());
    let format_id = u32::from_le_bytes(fmt[16..20].try_into().unwrap());
    if format_id != 0 {
        return Err(DecodeError::Unsupported);
    }
    let channels = u32::from_le_bytes(fmt[24..28].try_into().unwrap()).clamp(1, 8) as u16;
    let dsd_rate = u32::from_le_bytes(fmt[28..32].try_into().unwrap());
    let bits_per_sample = u32::from_le_bytes(fmt[32..36].try_into().unwrap());
    let sample_count_per_ch = u64::from_le_bytes(fmt[36..44].try_into().unwrap());
    let block_size_per_ch = u32::from_le_bytes(fmt[44..48].try_into().unwrap()).max(1) as usize;
    if dsd_rate == 0 {
        return Err(DecodeError::Unsupported);
    }
    let data_hdr_offset = fmt_offset + fmt_size;
    let mut data_hdr = [0u8; 12];
    read_exact_at(file, data_hdr_offset, &mut data_hdr)?;
    if &data_hdr[0..4] != b"data" {
        return Err(DecodeError::Decode("DSF missing data chunk".into()));
    }
    let data_chunk_size = u64::from_le_bytes(data_hdr[4..12].try_into().unwrap());
    Ok(DsdHeader {
        container: Container::Dsf,
        dsd_rate,
        channels,
        sample_count_per_ch,
        block_size_per_ch,
        lsb_first: bits_per_sample == 1,
        data_offset: data_hdr_offset + 12,
        data_bytes: data_chunk_size.saturating_sub(12),
    })
}

fn parse_dff(file: &mut File) -> Result<DsdHeader, DecodeError> {
    let mut frm8 = [0u8; 16];
    read_exact_at(file, 0, &mut frm8)?;
    if &frm8[0..4] != b"FRM8" || &frm8[12..16] != b"DSD " {
        return Err(DecodeError::Unsupported);
    }
    let form_end = 12u64.saturating_add(u64::from_be_bytes(frm8[4..12].try_into().unwrap()));
    let mut pos = 16u64;
    let mut dsd_rate = 0u32;
    let mut channels = 2u16;
    let mut data_offset = None;
    let mut data_bytes = 0u64;

    while pos + 12 <= form_end {
        let mut chdr = [0u8; 12];
        if read_exact_at(file, pos, &mut chdr).is_err() {
            break;
        }
        let id = &chdr[0..4];
        let size = u64::from_be_bytes(chdr[4..12].try_into().unwrap());
        let body = pos + 12;
        if id == b"PROP" && size >= 4 {
            let mut ptype = [0u8; 4];
            let _ = read_exact_at(file, body, &mut ptype);
            if &ptype == b"SND " {
                let mut sub = body + 4;
                let prop_end = body + size;
                while sub + 12 <= prop_end {
                    let mut shdr = [0u8; 12];
                    if read_exact_at(file, sub, &mut shdr).is_err() {
                        break;
                    }
                    let sid = &shdr[0..4];
                    let ssize = u64::from_be_bytes(shdr[4..12].try_into().unwrap());
                    let sbody = sub + 12;
                    if sid == b"FS  " && ssize >= 4 {
                        let mut b = [0u8; 4];
                        if read_exact_at(file, sbody, &mut b).is_ok() {
                            dsd_rate = u32::from_be_bytes(b);
                        }
                    } else if sid == b"CHNL" && ssize >= 2 {
                        let mut b = [0u8; 2];
                        if read_exact_at(file, sbody, &mut b).is_ok() {
                            channels = u16::from_be_bytes(b).clamp(1, 8);
                        }
                    } else if sid == b"CMPR" && ssize >= 4 {
                        let mut b = [0u8; 4];
                        if read_exact_at(file, sbody, &mut b).is_ok() && &b != b"DSD " {
                            return Err(DecodeError::Unsupported);
                        }
                    }
                    sub = sbody.saturating_add(ssize + (ssize & 1));
                }
            }
        } else if id == b"DSD " {
            data_offset = Some(body);
            data_bytes = size;
            break;
        }
        pos = body.saturating_add(size + (size & 1));
    }

    let data_offset = data_offset.ok_or(DecodeError::Unsupported)?;
    if dsd_rate == 0 {
        return Err(DecodeError::Unsupported);
    }
    let sample_count_per_ch = (data_bytes / u64::from(channels.max(1))) * 8;
    Ok(DsdHeader {
        container: Container::Dff,
        dsd_rate,
        channels,
        sample_count_per_ch,
        block_size_per_ch: 1,
        lsb_first: false,
        data_offset,
        data_bytes,
    })
}

fn parse_header(file: &mut File, path: &Path) -> Result<DsdHeader, DecodeError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "dsf" => parse_dsf(file),
        "dff" => parse_dff(file),
        _ => Err(DecodeError::Unsupported),
    }
}

pub fn probe_dsd(path: &Path) -> Result<Probe, DecodeError> {
    let mut file = File::open(path).map_err(|e| DecodeError::Io(e.to_string()))?;
    let hdr = parse_header(&mut file, path)?;
    Ok(Probe {
        spec: AudioSpec {
            sample_rate: hdr.dsd_rate,
            channels: hdr.channels,
            bit_depth: 1,
            codec: hdr.codec_name(),
        },
        duration: hdr.duration(),
    })
}

/// Packs 16 time-ordered DSD bits (`u16`) + DoP marker (`0x05` / `0xFA`) into
/// a signed 24-bit integer scaled to normalized `f32` (`[-1.0, 1.0)`), so
/// `WasapiSink`'s exact 24-bit integer encoder emits bit-accurate DoP bytes.
pub fn pack_dop_sample(bits16: u16, marker: u8) -> f32 {
    let word24 = ((i32::from(marker)) << 16) | i32::from(bits16);
    let signed24 = (word24 << 8) >> 8;
    signed24 as f32 / 8_388_608.0
}

pub struct DsdDecoder {
    file: File,
    hdr: DsdHeader,
    spec: AudioSpec,
    dop_mode: bool,
    dop_marker_phase: bool,
    byte_pos_per_ch: u64,
    total_bytes_per_ch: u64,
    dsf_block_buf: Vec<u8>,
    dsf_block_idx: u64,
    dsf_block_pos: usize,
    sinc_taps: Vec<f32>,
    pcm_ring: Vec<[f32; 8]>,
}

impl DsdDecoder {
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        let mut file = File::open(path).map_err(|e| DecodeError::Io(e.to_string()))?;
        let hdr = parse_header(&mut file, path)?;
        let out_rate = hdr.pcm_rate();
        let spec = AudioSpec {
            sample_rate: out_rate,
            channels: hdr.channels,
            bit_depth: 32,
            codec: hdr.codec_name(),
        };
        let decimation = (hdr.dsd_rate / out_rate).max(16) as usize;
        let taps_len = decimation;
        let mut sinc_taps = vec![0.0f32; taps_len];
        let mut sum = 0.0f64;
        for (i, tap) in sinc_taps.iter_mut().enumerate() {
            // Blackman-windowed low-pass FIR for crisp ultrasonic roll-off.
            let x = i as f64 / (taps_len - 1).max(1) as f64;
            let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * x).cos()
                + 0.08 * (4.0 * std::f64::consts::PI * x).cos();
            *tap = w as f32;
            sum += w;
        }
        for tap in &mut sinc_taps {
            *tap = (*tap as f64 / sum.max(1e-6)) as f32;
        }
        let total_bytes_per_ch = if hdr.sample_count_per_ch > 0 {
            hdr.sample_count_per_ch.div_ceil(8)
        } else {
            hdr.data_bytes / u64::from(hdr.channels.max(1))
        };
        let dsf_block_bytes = hdr.block_size_per_ch * usize::from(hdr.channels);
        let mut dec = Self {
            file,
            hdr,
            spec,
            dop_mode: false,
            dop_marker_phase: false,
            byte_pos_per_ch: 0,
            total_bytes_per_ch,
            dsf_block_buf: vec![0u8; dsf_block_bytes],
            dsf_block_idx: u64::MAX,
            dsf_block_pos: 0,
            sinc_taps,
            pcm_ring: vec![[0.0; 8]; taps_len],
        };
        dec.seek(0.0)?;
        Ok(dec)
    }

    pub fn spec(&self) -> &AudioSpec {
        &self.spec
    }

    pub fn duration(&self) -> f64 {
        self.hdr.duration()
    }

    pub fn dop_rate(&self) -> u32 {
        self.hdr.dop_rate()
    }

    pub fn enable_dop(&mut self, enable: bool) {
        self.dop_mode = enable;
        if enable {
            self.spec.sample_rate = self.hdr.dop_rate();
            self.spec.bit_depth = 24;
        } else {
            self.spec.sample_rate = self.hdr.pcm_rate();
            self.spec.bit_depth = 32;
        }
    }

    pub fn is_dop(&self) -> bool {
        self.dop_mode
    }

    pub fn seek(&mut self, secs: f64) -> Result<f64, DecodeError> {
        let clamped = secs.clamp(0.0, self.hdr.duration());
        let byte_idx = ((clamped * f64::from(self.hdr.dsd_rate)) / 8.0).round() as u64;
        let aligned = (byte_idx / 2 * 2).min(self.total_bytes_per_ch);
        self.byte_pos_per_ch = aligned;
        self.dsf_block_idx = u64::MAX;
        self.dop_marker_phase = false;
        self.pcm_ring.fill([0.0; 8]);
        Ok((aligned * 8) as f64 / f64::from(self.hdr.dsd_rate.max(1)))
    }

    fn read_next_channel_bytes(&mut self, out_ch: &mut [u8; 8]) -> Result<bool, DecodeError> {
        if self.byte_pos_per_ch >= self.total_bytes_per_ch {
            return Ok(true);
        }
        let ch = usize::from(self.hdr.channels);
        match self.hdr.container {
            Container::Dsf => {
                let blk = self.hdr.block_size_per_ch as u64;
                let blk_idx = self.byte_pos_per_ch / blk;
                let in_blk = (self.byte_pos_per_ch % blk) as usize;
                if blk_idx != self.dsf_block_idx {
                    let offset = self.hdr.data_offset + blk_idx * blk * ch as u64;
                    self.file
                        .seek(SeekFrom::Start(offset))
                        .map_err(|e| DecodeError::Io(e.to_string()))?;
                    let _ = self.file.read(&mut self.dsf_block_buf);
                    self.dsf_block_idx = blk_idx;
                }
                self.dsf_block_pos = in_blk;
                for (c, dst) in out_ch.iter_mut().take(ch).enumerate() {
                    let idx = c * self.hdr.block_size_per_ch + in_blk;
                    *dst = *self.dsf_block_buf.get(idx).unwrap_or(&0x69);
                }
            }
            Container::Dff => {
                let offset = self.hdr.data_offset + self.byte_pos_per_ch * ch as u64;
                let mut frame = [0x69u8; 8];
                self.file
                    .seek(SeekFrom::Start(offset))
                    .map_err(|e| DecodeError::Io(e.to_string()))?;
                if self.file.read_exact(&mut frame[..ch]).is_err() {
                    return Ok(true);
                }
                out_ch[..ch].copy_from_slice(&frame[..ch]);
            }
        }
        self.byte_pos_per_ch += 1;
        Ok(false)
    }

    #[inline]
    fn byte_to_time_ordered(&self, b: u8) -> u8 {
        if self.hdr.lsb_first { b.reverse_bits() } else { b }
    }

    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<bool, DecodeError> {
        let ch = usize::from(self.hdr.channels);
        if self.dop_mode {
            const DOP_FRAMES: usize = 512;
            let mut produced = 0;
            for _ in 0..DOP_FRAMES {
                let mut b0 = [0x69u8; 8];
                let mut b1 = [0x69u8; 8];
                if self.read_next_channel_bytes(&mut b0)? || self.read_next_channel_bytes(&mut b1)? {
                    break;
                }
                let marker = if self.dop_marker_phase { 0xFA } else { 0x05 };
                self.dop_marker_phase = !self.dop_marker_phase;
                for c in 0..ch {
                    let msb = u16::from(self.byte_to_time_ordered(b0[c]));
                    let lsb = u16::from(self.byte_to_time_ordered(b1[c]));
                    out.push(pack_dop_sample((msb << 8) | lsb, marker));
                }
                produced += 1;
            }
            return Ok(produced == 0);
        }

        // PCM FIR decimation
        let ratio_bytes = ((self.hdr.dsd_rate / self.spec.sample_rate) / 8).max(1) as usize;
        const PCM_FRAMES: usize = 512;
        let taps_len = self.sinc_taps.len();
        let mut produced = 0;
        for _ in 0..PCM_FRAMES {
            for _ in 0..ratio_bytes {
                let mut bytes = [0x69u8; 8];
                if self.read_next_channel_bytes(&mut bytes)? {
                    return Ok(produced == 0);
                }
                self.pcm_ring.rotate_left(8.min(taps_len));
                let tail = taps_len.saturating_sub(8);
                for bit_i in 0..8.min(taps_len) {
                    let mut sample_frame = [0.0f32; 8];
                    for c in 0..ch {
                        let ordered = self.byte_to_time_ordered(bytes[c]);
                        let bit = (ordered >> (7 - bit_i)) & 1;
                        sample_frame[c] = if bit == 1 { 0.85 } else { -0.85 };
                    }
                    self.pcm_ring[tail + bit_i] = sample_frame;
                }
            }
            for c in 0..ch {
                let mut acc = 0.0f32;
                for (i, &w) in self.sinc_taps.iter().enumerate() {
                    acc += self.pcm_ring[i][c] * w;
                }
                out.push(acc.clamp(-1.0, 1.0));
            }
            produced += 1;
        }
        Ok(produced == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_test_dsf(path: &Path) {
        let mut f = File::create(path).unwrap();
        let blk = 4096usize;
        let data_bytes = blk * 2;
        let total = 28 + 52 + 12 + data_bytes as u64;
        f.write_all(b"DSD ").unwrap();
        f.write_all(&28u64.to_le_bytes()).unwrap();
        f.write_all(&total.to_le_bytes()).unwrap();
        f.write_all(&0u64.to_le_bytes()).unwrap();

        f.write_all(b"fmt ").unwrap();
        f.write_all(&52u64.to_le_bytes()).unwrap();
        f.write_all(&1u32.to_le_bytes()).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();
        f.write_all(&2u32.to_le_bytes()).unwrap();
        f.write_all(&2u32.to_le_bytes()).unwrap();
        f.write_all(&2_822_400u32.to_le_bytes()).unwrap();
        f.write_all(&1u32.to_le_bytes()).unwrap();
        f.write_all(&(blk as u64 * 8).to_le_bytes()).unwrap();
        f.write_all(&(blk as u32).to_le_bytes()).unwrap();
        f.write_all(&0u32.to_le_bytes()).unwrap();

        f.write_all(b"data").unwrap();
        f.write_all(&(12 + data_bytes as u64).to_le_bytes()).unwrap();
        let payload = vec![0xAAu8; data_bytes]; // alternating bits -> ~0 DC
        f.write_all(&payload).unwrap();
    }

    #[test]
    fn probes_and_decodes_dsf_pcm_and_dop() {
        let dir = std::env::temp_dir().join("forma_dsd_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.dsf");
        write_test_dsf(&path);

        let pr = probe_dsd(&path).unwrap();
        assert_eq!(pr.spec.codec, "DSD64");
        assert_eq!(pr.spec.sample_rate, 2_822_400);
        assert_eq!(pr.spec.bit_depth, 1);
        assert_eq!(pr.spec.channels, 2);
        assert!(pr.duration > 0.01);

        let mut dec = DsdDecoder::open(&path).unwrap();
        assert_eq!(dec.spec().sample_rate, 44_100);
        let mut pcm = Vec::new();
        assert!(!dec.next_chunk(&mut pcm).unwrap());
        assert!(!pcm.is_empty());
        assert!(pcm.iter().all(|s| s.is_finite() && s.abs() <= 1.0));

        dec.seek(0.0).unwrap();
        dec.enable_dop(true);
        assert_eq!(dec.spec().sample_rate, 176_400);
        assert_eq!(dec.spec().bit_depth, 24);
        let mut dop = Vec::new();
        assert!(!dec.next_chunk(&mut dop).unwrap());
        let w0 = (dop[0] * 8_388_608.0).round() as i32;
        let w1 = (dop[2] * 8_388_608.0).round() as i32;
        assert_eq!((w0 >> 16) & 0xff, 0x05);
        assert_eq!((w1 >> 16) & 0xff, 0xFA);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

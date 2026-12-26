//! Symphonia 0.6 probe / decode / sample-accurate seek, converted to interleaved f32.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::audio::{AudioCodecId, well_known::*};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
pub use symphonia::core::io::MediaSource;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::units::Time;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSpec {
    pub sample_rate: u32,
    pub channels: u16,
    /// Source sample precision, or zero when the source has no known PCM bit depth.
    pub bit_depth: u16,
    pub codec: String,
}

impl AudioSpec {
    /// Source encoding only. This says nothing about output precision,
    /// resampling or whether the active path is bit-transparent.
    pub fn is_lossless(&self) -> bool {
        let codec = self.codec.to_ascii_uppercase();
        if matches!(codec.as_str(), "FLAC" | "ALAC") {
            return true;
        }
        if let Some(rate) = codec.strip_prefix("DSD") {
            return rate.trim_end_matches('K').parse::<u32>().is_ok_and(|r| r > 0);
        }
        let Some(pcm) = codec.strip_prefix("PCM_") else { return false };
        let pcm = pcm.strip_suffix("_PLANAR").unwrap_or(pcm);
        let kind = pcm.strip_suffix("LE").or_else(|| pcm.strip_suffix("BE")).unwrap_or(pcm);
        matches!(kind, "S8" | "S16" | "S24" | "S32" | "U8" | "U16" | "U24" | "U32" | "F32" | "F64")
    }
}

#[derive(Clone, Debug)]
pub struct Probe {
    pub spec: AudioSpec,
    pub duration: f64,
}

#[derive(Debug)]
pub enum DecodeError {
    Io(String),
    Unsupported,
    Decode(String),
}

pub struct StreamReadState {
    pub cancelled: Arc<AtomicBool>,
    pub waiting: Arc<AtomicBool>,
    pub probing: AtomicBool,
    pub linear_seek: AtomicBool,
}

pub type StreamSourceFactory = Box<dyn FnOnce(Arc<StreamReadState>) -> Box<dyn MediaSource> + Send>;

pub struct StreamInput {
    pub path: PathBuf,
    pub open_source: Option<StreamSourceFactory>,
}

struct Opened {
    reader: Box<dyn FormatReader>,
    probe: Probe,
    edit: Option<(u64, u64)>,
}

fn open_reader(path: &Path) -> Result<Opened, DecodeError> {
    let file = File::open(path).map_err(|e| DecodeError::Io(e.to_string()))?;
    let mut opened = probe_reader(path, Box::new(file))?;
    if opened.reader.format_info().short_name == "isomp4"
        && let Some(track) = opened.reader.default_track(TrackType::Audio)
        && let Some(frames) = track.num_frames
        && let Some((offset, length)) = crate::mp4_edit::audible_span(
            path, track.id, opened.probe.spec.sample_rate, frames,
        )
    {
        opened.probe.duration = length as f64 / f64::from(opened.probe.spec.sample_rate);
        opened.edit = Some((offset, length));
    }
    Ok(opened)
}

fn is_integer_pcm(codec: AudioCodecId) -> bool {
    // Symphonia's well-known linear integer PCM IDs form this contiguous
    // block. Floating-point and companded PCM start after it.
    (CODEC_ID_PCM_S32LE..=CODEC_ID_PCM_U8_PLANAR).contains(&codec)
}

fn has_pcm_precision(codec: AudioCodecId) -> bool {
    is_integer_pcm(codec)
        || (CODEC_ID_PCM_F32LE..=CODEC_ID_PCM_F64BE_PLANAR).contains(&codec)
        || matches!(codec, CODEC_ID_FLAC | CODEC_ID_ALAC | CODEC_ID_WAVPACK)
}

fn codecs() -> &'static CodecRegistry {
    static REGISTRY: std::sync::OnceLock<CodecRegistry> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        registry
    })
}

fn probe_reader(path: &Path, source: Box<dyn MediaSource>) -> Result<Opened, DecodeError> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let reader = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| DecodeError::Decode(e.to_string()))?;
    let track = reader.default_track(TrackType::Audio).ok_or(DecodeError::Unsupported)?;
    let params = track.codec_params.as_ref().ok_or(DecodeError::Unsupported)?;
    let ap = params.audio().ok_or(DecodeError::Unsupported)?;
    let decoder = codecs().get_audio_decoder(ap.codec).ok_or(DecodeError::Unsupported)?;
    let sample_rate = ap.sample_rate.filter(|rate| *rate > 0).ok_or(DecodeError::Unsupported)?;
    let channels = ap.channels.as_ref().map(|c| c.count() as u16)
        .filter(|n| *n > 0).ok_or(DecodeError::Unsupported)?;
    if ap.codec == CODEC_ID_OPUS && channels > 2 {
        return Err(DecodeError::Decode("opus: unsupported number of channels".into()));
    }
    let spec = AudioSpec {
        sample_rate,
        channels,
        bit_depth: if ap.codec == CODEC_ID_ALAC {
            // MP4 sample descriptions may carry the container width or none.
            // Read the same source precision the ALAC decoder will use.
            ap.extra_data.as_deref()
                .and_then(|buf| symphonia_common::apple::audio::alac::MagicCookie::read(buf).ok())
                .map_or(0, |cookie| u16::from(cookie.bit_depth))
        } else if (CODEC_ID_PCM_F32LE..=CODEC_ID_PCM_F32BE_PLANAR).contains(&ap.codec) {
            32
        } else if (CODEC_ID_PCM_F64LE..=CODEC_ID_PCM_F64BE_PLANAR).contains(&ap.codec) {
            64
        } else if has_pcm_precision(ap.codec) {
            ap.bits_per_sample.and_then(|bits| u16::try_from(bits).ok()).unwrap_or(0)
        } else {
            0
        },
        codec: decoder.codec.info.short_name.to_ascii_uppercase(),
    };
    let delay = if reader.format_info().short_name == "ogg" && ap.codec == CODEC_ID_OPUS {
        u64::from(track.delay.unwrap_or_default())
    } else {
        0
    };
    let duration = match track.num_frames {
        Some(n) => n.saturating_sub(delay) as f64 / sample_rate as f64,
        None => match (track.time_base, track.duration) {
            (Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64()).unwrap_or(0.0),
            _ => 0.0,
        },
    };
    Ok(Opened { reader, probe: Probe { spec, duration }, edit: None })
}

pub fn probe(path: &Path) -> Result<Probe, DecodeError> {
    if crate::dsd::is_dsd_path(path) {
        return crate::dsd::probe_dsd(path);
    }
    Ok(open_reader(path)?.probe)
}

struct FrameWindow {
    /// Time between container zero and the first audible sample.
    delay: u64,
    preroll: u64,
    discard: u64,
    cursor: u64,
    length: Option<u64>,
    verify_length: bool,
    gain: f32,
}

impl FrameWindow {
    fn end_of_input(&self) -> Result<bool, DecodeError> {
        if self.verify_length && self.length.is_some_and(|n| self.cursor < n) {
            return Err(DecodeError::Decode("incomplete audio payload".into()));
        }
        Ok(true)
    }
}

enum DecoderInner {
    Symphonia {
        reader: Box<dyn FormatReader>,
        decoder: Box<dyn AudioDecoder>,
        track_id: u32,
        scratch: Vec<f32>,
        window: FrameWindow,
    },
    Dsd(crate::dsd::DsdDecoder),
}

pub struct Decoder {
    inner: DecoderInner,
    spec: AudioSpec,
    exact_pcm: bool,
    duration: f64,
    stream_read: Option<Arc<StreamReadState>>,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        if crate::dsd::is_dsd_path(path) {
            let dsd = crate::dsd::DsdDecoder::open(path)?;
            let spec = dsd.spec().clone();
            let duration = dsd.duration();
            return Ok(Self {
                inner: DecoderInner::Dsd(dsd),
                spec,
                exact_pcm: false,
                duration,
                stream_read: None,
            });
        }
        Self::from_reader(open_reader(path)?, None)
    }

    /// Open a local or progressive audio input without an output device.
    /// Set `cancelled` when abandoning a pending read or probe.
    pub fn open_input(path: &Path, open_source: Option<StreamSourceFactory>, cancelled: Arc<AtomicBool>) -> Result<Self, DecodeError> {
        let Some(open_source) = open_source else { return Self::open(path); };
        let stream = Arc::new(StreamReadState {
            cancelled,
            waiting: Arc::new(AtomicBool::new(false)),
            probing: AtomicBool::new(true),
            linear_seek: AtomicBool::new(false),
        });
        let opened = probe_reader(path, open_source(stream.clone()))?;
        stream.probing.store(false, Ordering::Release);
        Self::from_reader(opened, Some(stream))
    }

    fn from_reader(opened: Opened, stream_read: Option<Arc<StreamReadState>>) -> Result<Self, DecodeError> {
        let Opened { reader, probe: Probe { spec, duration }, edit } = opened;
        let track = reader.default_track(TrackType::Audio).ok_or(DecodeError::Unsupported)?;
        let track_id = track.id;
        let params = track.codec_params.as_ref().ok_or(DecodeError::Unsupported)?;
        let ap = params.audio().ok_or(DecodeError::Unsupported)?;
        let exact_pcm = (is_integer_pcm(ap.codec) || matches!(ap.codec, CODEC_ID_FLAC | CODEC_ID_ALAC))
            && (1..=24).contains(&spec.bit_depth)
            && ap.sample_rate.is_some()
            && ap.channels.is_some();
        let mut params = ap.clone();
        let mut window = FrameWindow {
            delay: 0, preroll: 0, discard: 0, cursor: 0, length: None, gain: 1.,
            verify_length: stream_read.is_none() && has_pcm_precision(ap.codec),
        };
        if window.verify_length {
            window.length = track.num_frames.filter(|n| *n > 0);
        }
        // Prime overlap/bit-reservoir state from earlier packets on local
        // seeks. Unindexed progressive inputs must not trigger extra requests.
        if stream_read.is_none() && matches!(ap.codec, CODEC_ID_MP3 | CODEC_ID_AAC | CODEC_ID_VORBIS) {
            window.preroll = u64::from(spec.sample_rate) / 5;
        }
        if ap.codec == CODEC_ID_OPUS && reader.format_info().short_name == "ogg" {
            // The Ogg granule includes pre-skip. libopus' adapter only
            // applies it on the initial open, so own it across all seeks.
            let extra = params.extra_data.take().ok_or(DecodeError::Unsupported)?;
            let mut header = symphonia::core::io::BufReader::new(&extra);
            let head = symphonia_common::xiph::audio::opus::OpusHead::read(&mut header, 1)
                .map_err(|e| DecodeError::Decode(e.to_string()))?;
            window.delay = u64::from(head.pre_skip);
            window.discard = window.delay;
            window.preroll = 3_840; // 80 ms at the Ogg Opus clock of 48 kHz.
            window.gain = 10_f32.powf(f32::from(head.gain) / (20. * 256.));
        }
        if reader.format_info().short_name == "isomp4" {
            // Respect the last sample's declared duration. Also avoid
            // exhausting the MP4 atom iterator, which must remain seekable.
            window.length = track.num_frames.filter(|n| *n > 0);
            if let Some((delay, length)) = edit {
                window.delay = delay;
                window.discard = delay;
                window.length = Some(length);
            }
        }
        let decoder = codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        Ok(Self {
            inner: DecoderInner::Symphonia {
                reader,
                decoder,
                track_id,
                scratch: Vec::new(),
                window,
            },
            spec,
            exact_pcm,
            duration,
            stream_read,
        })
    }

    pub fn spec(&self) -> &AudioSpec {
        &self.spec
    }

    pub(crate) fn exact_pcm(&self) -> bool {
        self.exact_pcm
    }

    pub(crate) fn set_dsd_dop(&mut self, enable: bool) -> bool {
        if let DecoderInner::Dsd(dsd) = &mut self.inner {
            dsd.enable_dop(enable);
            self.spec = dsd.spec().clone();
            self.exact_pcm = enable;
            return enable;
        }
        false
    }

    pub(crate) fn dop_candidate(&self) -> Option<(u32, u16)> {
        if let DecoderInner::Dsd(dsd) = &self.inner {
            Some((dsd.dop_rate(), dsd.spec().channels))
        } else {
            None
        }
    }

    pub(crate) fn is_dop(&self) -> bool {
        matches!(&self.inner, DecoderInner::Dsd(dsd) if dsd.is_dop())
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub(crate) fn stream_wait(&self) -> Option<Arc<AtomicBool>> {
        self.stream_read.as_ref().map(|stream| stream.waiting.clone())
    }

    /// Appends interleaved f32; returns true at end of stream.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<bool, DecodeError> {
        let mut corrupt_packets = 0;
        match &mut self.inner {
            DecoderInner::Dsd(dsd) => dsd.next_chunk(out),
            DecoderInner::Symphonia { reader, decoder, track_id, scratch, window } => loop {
                if window.length.is_some_and(|n| window.cursor >= n) {
                    return Ok(true);
                }
                let packet = match reader.next_packet() {
                    Ok(Some(p)) => p,
                    Ok(None) => return window.end_of_input(),
                    Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                        return window.end_of_input();
                    }
                    Err(e) => return Err(DecodeError::Decode(e.to_string())),
                };
                if packet.track_id != *track_id {
                    continue;
                }
                let buf = match decoder.decode(&packet) {
                    Ok(b) => b,
                    // Some lossy codecs need a packet to recover overlap or
                    // bit-reservoir history. Never spin through a broken file
                    // or hide a hole in a local lossless recording.
                    Err(SymError::DecodeError(_)) if !window.verify_length && corrupt_packets < 8 => {
                        corrupt_packets += 1;
                        continue;
                    }
                    Err(e) => return Err(DecodeError::Decode(e.to_string())),
                };
                // 0.6's copy_to_vec_interleaved *replaces* the destination, so copy
                // into a reusable scratch buffer and append ourselves.
                scratch.clear();
                buf.copy_to_vec_interleaved::<f32>(scratch);
                // Vorbis consumes the first packet after reset to initialize
                // its overlap window. That packet advances time but has no PCM.
                if scratch.is_empty() && decoder.codec_params().codec == CODEC_ID_VORBIS {
                    window.discard = window.discard.saturating_sub(packet.dur.get());
                    continue;
                }
                // The demuxer lands on a packet boundary. Discard whole source
                // frames, including across packets, before DSP or metering.
                let channels = usize::from(self.spec.channels.max(1));
                let skip = window.discard.min((scratch.len() / channels) as u64);
                window.discard -= skip;
                let remaining = &mut scratch[skip as usize * channels..];
                if remaining.is_empty() {
                    continue;
                }
                let available = (remaining.len() / channels) as u64;
                let frames = window.length.map_or(available, |n| available.min(n - window.cursor));
                let remaining = &mut remaining[..frames as usize * channels];
                if window.gain != 1. {
                    for sample in remaining.iter_mut() {
                        *sample *= window.gain;
                    }
                }
                if remaining.iter().any(|sample| !sample.is_finite()) {
                    return Err(DecodeError::Decode("non-finite audio sample".into()));
                }
                out.extend_from_slice(remaining);
                window.cursor += frames;
                return Ok(false);
            },
        }
    }

    pub fn seek(&mut self, secs: f64) -> Result<(), DecodeError> {
        self.seek_position(secs).map(|_| ())
    }

    /// Return the time of the next frame delivered by next_chunk. An input
    /// that can only seek forward to a later packet reports that later time.
    pub fn seek_position(&mut self, secs: f64) -> Result<f64, DecodeError> {
        if !secs.is_finite() {
            return Err(DecodeError::Unsupported);
        }
        let secs = secs.max(0.);
        match &mut self.inner {
            DecoderInner::Dsd(dsd) => dsd.seek(secs),
            DecoderInner::Symphonia { reader, decoder, track_id, window, .. } => {
                let rate = f64::from(self.spec.sample_rate.max(1));
                let frame = (secs * rate).round() as u64;
                // The seek bar includes its right edge. The first frame past a
                // known playable window is EOF and has no packet to seek to.
                // Asking the demuxer for it can also invalidate later seeks.
                if let Some(length) = window.length
                    && frame >= length
                {
                    window.cursor = length;
                    window.discard = 0;
                    return Ok(length as f64 / rate);
                }
                let target = frame.saturating_add(window.delay);
                let from = target.saturating_sub(window.preroll) as f64 / rate;
                let time = Time::try_from_secs_f64(from).ok_or(DecodeError::Unsupported)?;
                let mode = if let Some(stream) = &self.stream_read {
                    stream.linear_seek.store(reader.format_info().short_name == "flac", Ordering::Release);
                    SeekMode::Coarse
                } else {
                    SeekMode::Accurate
                };
                let result = reader.seek(mode, SeekTo::Time { time, track_id: Some(*track_id) });
                if let Some(stream) = &self.stream_read {
                    stream.linear_seek.store(false, Ordering::Release);
                }
                let seeked = result.map_err(|e| DecodeError::Decode(e.to_string()))?;
                decoder.reset();
                let reached = reader.tracks().iter().find(|track| track.id == *track_id).and_then(|track| track.time_base)
                    .and_then(|base| base.calc_time(seeked.actual_ts))
                    .map_or(from, |time| time.as_secs_f64());
                let first = (reached * rate).round() as u64;
                window.discard = target.saturating_sub(first);
                window.cursor = target.max(first).saturating_sub(window.delay);
                Ok(window.cursor as f64 / rate)
            }
        }
    }
}

#[doc(hidden)]
pub mod tests_support {
    use std::io::Write;
    use std::path::Path;

    pub fn write_wav(path: &Path, rate: u32, secs: f32) {
        let n = (rate as f32 * secs) as usize;
        let mut data = Vec::with_capacity(n * 4);
        for i in 0..n {
            let v = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 12000.0)
                as i16;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut f = std::fs::File::create(path).unwrap();
        let byte_rate = rate * 4;
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        f.write_all(&byte_rate.to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(&data).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reads_spec_and_duration() {
        let dir = std::env::temp_dir().join("forma_audio_probe");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.wav");
        tests_support::write_wav(&p, 44100, 0.25);
        let pr = probe(&p).unwrap();
        assert_eq!(pr.spec.sample_rate, 44100);
        assert_eq!(pr.spec.channels, 2);
        assert_eq!(pr.spec.bit_depth, 16);
        assert!((pr.duration - 0.25).abs() < 0.01);
    }

    #[test]
    #[ignore = "requires an MP3 in FORMA_SAMPLE_MP3"]
    fn analyze_local_mp3() {
        let p = std::env::var_os("FORMA_SAMPLE_MP3").expect("set FORMA_SAMPLE_MP3");
        let mut d = Decoder::open(std::path::Path::new(&p)).unwrap();
        let ch = d.spec().channels as usize;
        println!("spec={:?} duration={}", d.spec(), d.duration());
        let mut chunk = Vec::new();
        let mut peak = 0f32;
        let mut sum = 0f64;
        let mut count = 0u64;
        let mut prev = vec![0f32; ch];
        let mut leaps = 0u64;
        while !d.next_chunk(&mut chunk).unwrap() {
            for frame in chunk.chunks_exact(ch) {
                for (i, &s) in frame.iter().enumerate() {
                    peak = peak.max(s.abs());
                    sum += (s as f64) * (s as f64);
                    count += 1;
                    if (s - prev[i]).abs() > 0.7 {
                        leaps += 1;
                    }
                    prev[i] = s;
                }
            }
            chunk.clear();
        }
        println!(
            "peak={peak} rms={} leaps={leaps} samples={count}",
            (sum / count as f64).sqrt()
        );
    }

    #[test]
    #[ignore = "requires a long FLAC in FORMA_SAMPLE_FLAC"]
    fn time_flac_seek() {
        let p = std::env::var_os("FORMA_SAMPLE_FLAC").expect("set FORMA_SAMPLE_FLAC");
        let mut d = Decoder::open(std::path::Path::new(&p)).unwrap();
        for target in [30.0, 120.0, 200.0] {
            let started = std::time::Instant::now();
            let result = d.seek(target);
            println!("seek {target}s -> {result:?} in {:?}", started.elapsed());
            let mut chunk = Vec::new();
            let _ = d.next_chunk(&mut chunk);
            println!("  first sample {:?}", chunk.first());
        }
    }

    #[test]
    fn decoded_amplitude_is_normalized() {
        let dir = std::env::temp_dir().join("forma_audio_peak");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("peak.wav");
        tests_support::write_wav(&p, 44100, 0.25);
        let mut d = Decoder::open(&p).unwrap();
        let mut chunk = Vec::new();
        let mut peak = 0.0f32;
        let mut any = false;
        while !d.next_chunk(&mut chunk).unwrap() {
            for &s in &chunk {
                peak = peak.max(s.abs());
            }
            any = true;
        }
        assert!(any, "no samples decoded");
        // The fixture is a 16-bit sine at 12000/32768 ≈ 0.366.
        assert!(
            (peak - 0.366).abs() < 0.02,
            "decoded peak {peak} looks unnormalized"
        );
    }

    #[test]
    fn decode_frame_count_and_seek() {
        let dir = std::env::temp_dir().join("forma_audio_decode");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("b.wav");
        tests_support::write_wav(&p, 44100, 0.25);
        let mut d = Decoder::open(&p).unwrap();
        let mut all = Vec::new();
        while !d.next_chunk(&mut all).unwrap() {}
        assert!(((all.len() / 2) as i64 - 11025).abs() <= 2, "frames {}", all.len() / 2);
        d.seek(0.1).unwrap();
        let mut chunk = Vec::new();
        d.next_chunk(&mut chunk).unwrap();
        assert!(chunk[0].abs() < 0.35, "seek landed at wrong phase: {}", chunk[0]);
    }
}

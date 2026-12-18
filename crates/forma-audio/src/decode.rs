//! Symphonia 0.6 probe / decode / sample-accurate seek, converted to interleaved f32.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::audio::{AudioCodecId, well_known::*};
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

fn open_reader(path: &Path) -> Result<(Box<dyn FormatReader>, AudioSpec, f64), DecodeError> {
    let file = File::open(path).map_err(|e| DecodeError::Io(e.to_string()))?;
    probe_reader(path, Box::new(file))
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

fn probe_reader(path: &Path, source: Box<dyn MediaSource>) -> Result<(Box<dyn FormatReader>, AudioSpec, f64), DecodeError> {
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
    let sample_rate = ap.sample_rate.unwrap_or(44100);
    let spec = AudioSpec {
        sample_rate,
        channels: ap.channels.as_ref().map(|c| c.count() as u16).unwrap_or(2),
        bit_depth: if has_pcm_precision(ap.codec) {
            ap.bits_per_sample.and_then(|bits| u16::try_from(bits).ok()).unwrap_or(0)
        } else {
            0
        },
        codec: symphonia::default::get_codecs().get_audio_decoder(ap.codec)
            .map(|decoder| decoder.codec.info.short_name.to_ascii_uppercase())
            .unwrap_or_else(|| format!("Codec {}", ap.codec)),
    };
    let duration = match track.num_frames {
        Some(n) => n as f64 / sample_rate as f64,
        None => match (track.time_base, track.duration) {
            (Some(tb), Some(d)) => tb.calc_duration(d).map(|t| t.as_secs_f64()).unwrap_or(0.0),
            _ => 0.0,
        },
    };
    Ok((reader, spec, duration))
}

pub fn probe(path: &Path) -> Result<Probe, DecodeError> {
    if crate::dsd::is_dsd_path(path) {
        return crate::dsd::probe_dsd(path);
    }
    let (_, spec, duration) = open_reader(path)?;
    Ok(Probe { spec, duration })
}

enum DecoderInner {
    Symphonia {
        reader: Box<dyn FormatReader>,
        decoder: Box<dyn AudioDecoder>,
        track_id: u32,
        scratch: Vec<f32>,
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
        let (reader, spec, duration) = open_reader(path)?;
        Self::from_reader(reader, spec, duration, None)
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
        let (reader, spec, duration) = probe_reader(path, open_source(stream.clone()))?;
        stream.probing.store(false, Ordering::Release);
        Self::from_reader(reader, spec, duration, Some(stream))
    }

    fn from_reader(reader: Box<dyn FormatReader>, spec: AudioSpec, duration: f64, stream_read: Option<Arc<StreamReadState>>) -> Result<Self, DecodeError> {
        let track = reader.default_track(TrackType::Audio).ok_or(DecodeError::Unsupported)?;
        let track_id = track.id;
        let params = track.codec_params.as_ref().ok_or(DecodeError::Unsupported)?;
        let ap = params.audio().ok_or(DecodeError::Unsupported)?;
        let exact_pcm = (is_integer_pcm(ap.codec) || matches!(ap.codec, CODEC_ID_FLAC | CODEC_ID_ALAC))
            && (1..=24).contains(&spec.bit_depth)
            && ap.sample_rate.is_some()
            && ap.channels.is_some();
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(ap, &AudioDecoderOptions::default())
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        Ok(Self {
            inner: DecoderInner::Symphonia {
                reader,
                decoder,
                track_id,
                scratch: Vec::new(),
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
        match &mut self.inner {
            DecoderInner::Dsd(dsd) => dsd.next_chunk(out),
            DecoderInner::Symphonia { reader, decoder, track_id, scratch } => loop {
                let packet = match reader.next_packet() {
                    Ok(Some(p)) => p,
                    Ok(None) => return Ok(true),
                    Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                        return Ok(true)
                    }
                    Err(e) => return Err(DecodeError::Decode(e.to_string())),
                };
                if packet.track_id != *track_id {
                    continue;
                }
                let buf = match decoder.decode(&packet) {
                    Ok(b) => b,
                    Err(SymError::DecodeError(_)) => continue,
                    Err(e) => return Err(DecodeError::Decode(e.to_string())),
                };
                // 0.6's copy_to_vec_interleaved *replaces* the destination, so copy
                // into a reusable scratch buffer and append ourselves.
                scratch.clear();
                buf.copy_to_vec_interleaved::<f32>(scratch);
                out.extend_from_slice(scratch);
                return Ok(false);
            },
        }
    }

    pub fn seek(&mut self, secs: f64) -> Result<(), DecodeError> {
        self.seek_position(secs).map(|_| ())
    }

    /// Seek and return the actual timestamp of the next packet. Clients
    /// analysing a subtrack can then discard its leading partial packet.
    pub fn seek_position(&mut self, secs: f64) -> Result<f64, DecodeError> {
        match &mut self.inner {
            DecoderInner::Dsd(dsd) => dsd.seek(secs),
            DecoderInner::Symphonia { reader, decoder, track_id, .. } => {
                let time = Time::try_from_secs_f64(secs.max(0.0)).ok_or(DecodeError::Unsupported)?;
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
                Ok(reader.tracks().iter().find(|track| track.id == *track_id).and_then(|track| track.time_base)
                    .and_then(|base| base.calc_time(seeked.actual_ts))
                    .map_or(secs, |time| time.as_secs_f64()))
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
    #[ignore = "manual analysis of the local MP3"]
    fn analyze_local_mp3() {
        let p = std::path::Path::new(r"D:\Forma_UI\target\hifi-testlib\藤井風 - 帰ろう.mp3");
        let mut d = Decoder::open(p).unwrap();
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
    #[ignore = "times a seek on the cached online FLAC"]
    fn time_flac_seek() {
        let p = std::path::Path::new(
            r"D:\Forma_UI\target\hifi-testlib\.forma-online\audio\netease-108245-hires.flac",
        );
        let mut d = Decoder::open(p).unwrap();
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

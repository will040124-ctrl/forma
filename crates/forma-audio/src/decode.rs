//! Symphonia 0.6 probe / decode / sample-accurate seek, converted to interleaved f32.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::units::Time;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSpec {
    pub sample_rate: u32,
    pub channels: u16,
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

fn open_reader(path: &Path) -> Result<(Box<dyn FormatReader>, AudioSpec, f64), DecodeError> {
    let file = File::open(path).map_err(|e| DecodeError::Io(e.to_string()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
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
        bit_depth: ap.bits_per_sample.unwrap_or(16) as u16,
        codec: format!("{:?}", ap.codec),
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
    let (_, spec, duration) = open_reader(path)?;
    Ok(Probe { spec, duration })
}

pub struct Decoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    spec: AudioSpec,
    duration: f64,
    scratch: Vec<f32>,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        let (reader, spec, duration) = open_reader(path)?;
        let track = reader.default_track(TrackType::Audio).ok_or(DecodeError::Unsupported)?;
        let track_id = track.id;
        let params = track.codec_params.as_ref().ok_or(DecodeError::Unsupported)?;
        let ap = params.audio().ok_or(DecodeError::Unsupported)?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(ap, &AudioDecoderOptions::default())
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        Ok(Self { reader, decoder, track_id, spec, duration, scratch: Vec::new() })
    }

    pub fn spec(&self) -> &AudioSpec {
        &self.spec
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Appends interleaved f32; returns true at end of stream.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> Result<bool, DecodeError> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(true),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(true)
                }
                Err(e) => return Err(DecodeError::Decode(e.to_string())),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let buf = match self.decoder.decode(&packet) {
                Ok(b) => b,
                Err(SymError::DecodeError(_)) => continue,
                Err(e) => return Err(DecodeError::Decode(e.to_string())),
            };
            // 0.6's copy_to_vec_interleaved *replaces* the destination, so copy
            // into a reusable scratch buffer and append ourselves.
            self.scratch.clear();
            buf.copy_to_vec_interleaved::<f32>(&mut self.scratch);
            out.extend_from_slice(&self.scratch);
            return Ok(false);
        }
    }

    pub fn seek(&mut self, secs: f64) -> Result<(), DecodeError> {
        let time = Time::try_from_secs_f64(secs.max(0.0)).ok_or(DecodeError::Unsupported)?;
        self.reader
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        self.decoder.reset();
        Ok(())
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
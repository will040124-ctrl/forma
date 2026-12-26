//! Read only the selected CUE-relative excerpt. No tags or sidecars are written.
use super::*;
use forma_audio::{Decoder, dsp::analyze_loudness_and_dr};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WindowPair {
    pub begins: [f64; 2],
    pub duration: f64,
}

impl WindowPair {
    pub fn new(durations: [f64; 2], start: f64, offset_ms: i32, length: f64) -> Option<Self> {
        if durations.iter().any(|d| !d.is_finite() || *d < 0.25)
            || !start.is_finite()
            || !length.is_finite()
            || length < 0.25
        {
            return None;
        }
        let offset = offset_ms as f64 / 1000.;
        let earliest = 0f64.max(-offset);
        let latest = durations[0].min(durations[1] - offset);
        let duration = (latest - earliest).min(length);
        if duration < 0.25 {
            return None;
        }
        let a = start.clamp(earliest, (latest - duration).max(earliest));
        Some(Self {
            begins: [a, (a + offset).max(0.)],
            duration,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Levels {
    pub lufs: [f32; 2],
    pub db: [f32; 2],
}

impl Levels {
    pub fn from_lufs(lufs: [f32; 2]) -> Result<Self, &'static str> {
        if lufs.iter().any(|v| !v.is_finite() || *v < -70.) {
            return Err(crate::i18n::text("选段接近静音，请更换起点", "Almost silent. Choose another start point."));
        }
        let target = lufs[0].min(lufs[1]);
        Ok(Self {
            lufs,
            db: lufs.map(|level| (target - level).min(0.)),
        })
    }
}

pub(super) fn measure(
    keys: [Key; 2],
    pair: WindowPair,
    cancel: &AtomicBool,
) -> Result<Levels, &'static str> {
    let mut levels = [0.; 2];
    for i in 0..2 {
        if cancel.load(AtomicOrdering::Relaxed) {
            return Err(crate::i18n::text("已取消", "Cancelled"));
        }
        let key = &keys[i];
        let start = pair.begins[i] + key.cue_us.unwrap_or_default() as f64 / 1_000_000.;
        let mut decoder = Decoder::open(&key.path).map_err(|_| crate::i18n::text("无法读取音源，请检查曲目文件", "Can’t read the source. Check the track file."))?;
        let rate = decoder.spec().sample_rate;
        let channels = usize::from(decoder.spec().channels);
        if rate == 0 || !(1..=2).contains(&channels) {
            return Err(crate::i18n::text("选段响度匹配支持单声道及立体声", "Loudness matching supports mono and stereo."));
        }
        let actual = if start > 0. {
            decoder
                .seek_position(start)
                .map_err(|_| crate::i18n::text("无法定位到选段，请更换起点", "Can’t seek to this range. Choose another start point."))?
        } else {
            0.
        };
        let mut skip = ((start - actual).max(0.) * rate as f64).round() as usize;
        let frames = (pair.duration * rate as f64).round() as usize;
        if frames > 12_000_000 {
            return Err(crate::i18n::text("采样率较高，请缩短选段", "High sample rate. Choose a shorter range."));
        }
        let mut samples = Vec::with_capacity(frames * channels);
        let mut chunk = vec![];
        while samples.len() < frames * channels {
            if cancel.load(AtomicOrdering::Relaxed) {
                return Err(crate::i18n::text("已取消", "Cancelled"));
            }
            chunk.clear();
            if decoder.next_chunk(&mut chunk).map_err(|_| crate::i18n::text("选段解码失败", "Decoding failed."))? {
                break;
            }
            let ignored = skip.min(chunk.len() / channels);
            skip -= ignored;
            let take = &chunk[ignored * channels..];
            samples.extend_from_slice(&take[..take.len().min(frames * channels - samples.len())]);
        }
        if samples.len() < frames * channels * 95 / 100 {
            return Err(crate::i18n::text("选段过短，请调整起点", "Clip too short. Adjust the start point."));
        }
        levels[i] = analyze_loudness_and_dr(&samples, channels, rate).lufs;
    }
    Levels::from_lufs(levels)
}

//! 64-bit float Audiophile DSP pipeline:
//! - 10-band / arbitrary-band Parametric EQ (Audio EQ Cookbook biquads)
//! - EqualizerAPO / AutoEQ `.txt` profile parser + built-in presets
//! - BS2B stereo headphone crossfeed (Default / CMoy / Jan Meier)
//! - ReplayGain gain application with peak clip protection
//! - ITU-R BS.1770 K-weighted LUFS & Dynamic Range (DR) analyzer

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilterKind {
    #[default]
    Peaking,
    LowShelf,
    HighShelf,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqBand {
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
    pub kind: FilterKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrossfeedMode {
    #[default]
    Off,
    Default,
    CMoy,
    JanMeier,
}

impl CrossfeedMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Default, Self::CMoy, Self::JanMeier];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::Default => "标准",
            Self::CMoy => "C.Moy",
            Self::JanMeier => "Meier",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Default => "default",
            Self::CMoy => "cmoy",
            Self::JanMeier => "meier",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "default" => Self::Default,
            "cmoy" => Self::CMoy,
            "meier" | "jan_meier" => Self::JanMeier,
            _ => Self::Off,
        }
    }

    fn params(self) -> Option<(f64, f64)> {
        // (cutoff_hz, feed_db) following libbs2b canonical presets.
        match self {
            Self::Off => None,
            Self::Default => Some((700.0, 4.5)),
            Self::CMoy => Some((700.0, 6.0)),
            Self::JanMeier => Some((650.0, 9.5)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Track, Self::Album];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::Track => "单曲",
            Self::Album => "专辑",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Track => "track",
            Self::Album => "album",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "track" => Self::Track,
            "album" => Self::Album,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DsdMode {
    #[default]
    DopPreferred,
    PcmOnly,
}

impl DsdMode {
    pub fn id(self) -> &'static str {
        match self {
            Self::DopPreferred => "dop",
            Self::PcmOnly => "pcm",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim() {
            "pcm" => Self::PcmOnly,
            _ => Self::DopPreferred,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DspConfig {
    pub peq_enabled: bool,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
    pub peq_preset_name: String,
    pub crossfeed: CrossfeedMode,
    pub replay_gain: ReplayGainMode,
    pub rg_prevent_clipping: bool,
    pub dsd_mode: DsdMode,
}

pub const ISO_BAND_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

fn make_iso_bands(gains: [f32; 10]) -> Vec<EqBand> {
    ISO_BAND_FREQS
        .iter()
        .zip(gains)
        .map(|(&freq, gain_db)| EqBand {
            freq,
            gain_db,
            q: 1.41,
            kind: FilterKind::Peaking,
        })
        .collect()
}

impl Default for DspConfig {
    fn default() -> Self {
        Self::preset_flat()
    }
}

impl DspConfig {
    pub fn preset_flat() -> Self {
        Self {
            peq_enabled: false,
            preamp_db: 0.0,
            bands: make_iso_bands([0.0; 10]),
            peq_preset_name: "直通".into(),
            crossfeed: CrossfeedMode::Off,
            replay_gain: ReplayGainMode::Off,
            rg_prevent_clipping: true,
            dsd_mode: DsdMode::DopPreferred,
        }
    }

    pub fn preset_harman() -> Self {
        Self {
            peq_enabled: true,
            preamp_db: -3.5,
            bands: make_iso_bands([3.0, 2.5, 1.0, -0.5, 0.0, 0.5, 2.0, 2.5, 1.5, 0.5]),
            peq_preset_name: "Harman".into(),
            ..Self::preset_flat()
        }
    }

    pub fn preset_warm() -> Self {
        Self {
            peq_enabled: true,
            preamp_db: -2.5,
            bands: make_iso_bands([2.5, 2.0, 1.5, 0.8, 0.2, 0.0, -0.5, -1.0, -0.5, 0.0]),
            peq_preset_name: "暖声".into(),
            ..Self::preset_flat()
        }
    }

    pub fn preset_vocal() -> Self {
        Self {
            peq_enabled: true,
            preamp_db: -2.5,
            bands: make_iso_bands([-1.5, -1.0, -0.5, 0.5, 1.5, 2.5, 2.5, 1.5, 0.5, 0.0]),
            peq_preset_name: "人声".into(),
            ..Self::preset_flat()
        }
    }

    /// Parses EqualizerAPO / AutoEQ `.txt` files:
    /// `Preamp: -4.2 dB`
    /// `Filter 1: ON PK Fc 105 Hz Gain 3.8 dB Q 0.71`
    pub fn parse_autoeq_txt(text: &str) -> Result<Self, String> {
        let mut preamp_db = 0.0f32;
        let mut bands = Vec::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("Preamp:") {
                let val = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .ok_or_else(|| format!("无效 Preamp 行: {line}"))?;
                preamp_db = val.clamp(-24.0, 12.0);
                continue;
            }
            if !line.starts_with("Filter") {
                continue;
            }
            let Some((_, spec)) = line.split_once(':') else {
                continue;
            };
            let tokens: Vec<&str> = spec.split_whitespace().collect();
            if tokens.first().is_some_and(|t| t.eq_ignore_ascii_case("OFF")) {
                continue;
            }
            let kind = tokens
                .iter()
                .find_map(|t| match t.to_ascii_uppercase().as_str() {
                    "PK" => Some(FilterKind::Peaking),
                    "LS" | "LSC" => Some(FilterKind::LowShelf),
                    "HS" | "HSC" => Some(FilterKind::HighShelf),
                    _ => None,
                })
                .unwrap_or(FilterKind::Peaking);
            let find_num = |key: &str| -> Option<f32> {
                tokens.windows(2).find_map(|w| {
                    if w[0].eq_ignore_ascii_case(key) {
                        w[1].parse::<f32>().ok()
                    } else {
                        None
                    }
                })
            };
            let Some(freq) = find_num("Fc") else { continue };
            let gain_db = find_num("Gain").unwrap_or(0.0);
            let q = find_num("Q").unwrap_or(0.71);
            if freq > 1.0 && freq < 48_000.0 && q > 0.05 {
                bands.push(EqBand {
                    freq,
                    gain_db: gain_db.clamp(-24.0, 24.0),
                    q: q.clamp(0.1, 20.0),
                    kind,
                });
            }
        }
        if bands.is_empty() {
            return Err("未解析到有效的 EqualizerAPO / AutoEQ 滤波器行".into());
        }
        Ok(Self {
            peq_enabled: true,
            preamp_db,
            bands,
            peq_preset_name: "AutoEQ".into(),
            ..Self::preset_flat()
        })
    }

    pub fn effective_rg_gain_db(&self, rg: TrackReplayGain) -> Option<f32> {
        let (gain, peak) = match self.replay_gain {
            ReplayGainMode::Off => return None,
            ReplayGainMode::Track => (rg.track_gain_db.or(rg.album_gain_db)?, rg.track_peak.or(rg.album_peak)),
            ReplayGainMode::Album => (rg.album_gain_db.or(rg.track_gain_db)?, rg.album_peak.or(rg.track_peak)),
        };
        if self.rg_prevent_clipping
            && let Some(p) = peak
            && p > 1e-6
        {
            let max_gain_db = -20.0 * p.log10();
            return Some(gain.min(max_gain_db));
        }
        Some(gain)
    }

    pub fn is_active(&self, rg: TrackReplayGain) -> bool {
        let peq_active = self.peq_enabled
            && (self.preamp_db.abs() > 0.01 || self.bands.iter().any(|b| b.gain_db.abs() > 0.01));
        peq_active || self.crossfeed != CrossfeedMode::Off || self.effective_rg_gain_db(rg).is_some()
    }

    pub fn summary(&self, rg: TrackReplayGain) -> String {
        let mut parts = Vec::new();
        if self.peq_enabled {
            parts.push(format!("PEQ({})", self.peq_preset_name));
        }
        if self.crossfeed != CrossfeedMode::Off {
            parts.push(format!("Crossfeed({})", self.crossfeed.label_zh()));
        }
        if let Some(g) = self.effective_rg_gain_db(rg) {
            parts.push(format!("RG({g:+.1} dB)"));
        }
        if parts.is_empty() {
            "未启用 DSP".into()
        } else {
            parts.join(" · ")
        }
    }

    /// Compact band encoding for settings persistence: `freq:gain:q:kind,...`
    pub fn encode_bands(&self) -> String {
        self.bands
            .iter()
            .map(|b| {
                let k = match b.kind {
                    FilterKind::Peaking => "p",
                    FilterKind::LowShelf => "l",
                    FilterKind::HighShelf => "h",
                };
                format!("{:.1}:{:.2}:{:.2}:{k}", b.freq, b.gain_db, b.q)
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    pub fn decode_bands(raw: &str) -> Vec<EqBand> {
        let parsed: Vec<EqBand> = raw
            .split(';')
            .filter_map(|item| {
                let parts: Vec<&str> = item.split(':').collect();
                if parts.len() < 3 {
                    return None;
                }
                let freq = parts[0].parse::<f32>().ok()?;
                let gain_db = parts[1].parse::<f32>().ok()?.clamp(-24.0, 24.0);
                let q = parts[2].parse::<f32>().ok()?.clamp(0.1, 20.0);
                let kind = match parts.get(3).copied() {
                    Some("l") => FilterKind::LowShelf,
                    Some("h") => FilterKind::HighShelf,
                    _ => FilterKind::Peaking,
                };
                Some(EqBand { freq, gain_db, q, kind })
            })
            .collect();
        if parsed.is_empty() {
            make_iso_bands([0.0; 10])
        } else {
            parsed
        }
    }

    /// Evaluates the combined EQ magnitude response (in dB, including `preamp_db`)
    /// at each requested frequency (Hz) for plotting in the UI.
    pub fn bands_response_db(&self, sample_rate: f32, freqs: &[f32]) -> Vec<f32> {
        let sr = f64::from(sample_rate.max(44_100.0));
        let filters: Vec<Biquad> = self
            .bands
            .iter()
            .filter_map(|band| Biquad::from_band(band, sr))
            .collect();
        freqs
            .iter()
            .map(|&freq| {
                let mut mag_sq = 1.0_f64;
                for bq in &filters {
                    mag_sq *= bq.magnitude_sq(f64::from(freq), sr);
                }
                (10.0 * mag_sq.max(1e-12).log10() as f32 + self.preamp_db).clamp(-18.0, 18.0)
            })
            .collect()
    }

    /// Computes a conservative negative preamp (0.5 dB steps) that prevents digital
    /// clipping at the peak of the current EQ boost curve.
    pub fn auto_preamp_db(&self) -> f32 {
        let sr = 48_000.0_f64;
        let filters: Vec<Biquad> = self
            .bands
            .iter()
            .filter_map(|band| Biquad::from_band(band, sr))
            .collect();
        let mut peak_db = 0.0_f32;
        for i in 0..64 {
            let t = i as f32 / 63.0;
            let freq = 20.0 * 1000.0_f32.powf(t);
            let mut mag_sq = 1.0_f64;
            for bq in &filters {
                mag_sq *= bq.magnitude_sq(f64::from(freq), sr);
            }
            let db = 10.0 * mag_sq.max(1e-12).log10() as f32;
            if db > peak_db {
                peak_db = db;
            }
        }
        ((-peak_db.max(0.0) * 2.0).floor() * 0.5).clamp(-18.0, 0.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackReplayGain {
    pub track_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub album_peak: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Biquad {
    fn from_band(band: &EqBand, sample_rate: f64) -> Option<Self> {
        if band.gain_db.abs() <= 0.005 || sample_rate <= 0.0 || f64::from(band.freq) >= sample_rate * 0.495 {
            return None;
        }
        let a = 10.0_f64.powf(f64::from(band.gain_db) / 40.0);
        let w0 = 2.0 * PI * f64::from(band.freq) / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let q = f64::from(band.q).max(0.1);
        let alpha = sin_w0 / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match band.kind {
            FilterKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos_w0,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos_w0,
                1.0 - alpha / a,
            ),
            FilterKind::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos_w0 + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0),
                    a * ((a + 1.0) - (a - 1.0) * cos_w0 - s),
                    (a + 1.0) + (a - 1.0) * cos_w0 + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0),
                    (a + 1.0) + (a - 1.0) * cos_w0 - s,
                )
            }
            FilterKind::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos_w0 + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0),
                    a * ((a + 1.0) + (a - 1.0) * cos_w0 - s),
                    (a + 1.0) - (a - 1.0) * cos_w0 + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos_w0),
                    (a + 1.0) - (a - 1.0) * cos_w0 - s,
                )
            }
        };

        Some(Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: [0.0; 2],
            z2: [0.0; 2],
        })
    }

    #[inline]
    fn process(&mut self, ch: usize, x: f64) -> f64 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }

    fn magnitude_sq(&self, freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz.clamp(1.0, sample_rate * 0.499) / sample_rate;
        let (sin1, cos1) = w.sin_cos();
        let (sin2, cos2) = (2.0 * w).sin_cos();
        let num_re = self.b0 + self.b1 * cos1 + self.b2 * cos2;
        let num_im = -(self.b1 * sin1 + self.b2 * sin2);
        let den_re = 1.0 + self.a1 * cos1 + self.a2 * cos2;
        let den_im = -(self.a1 * sin1 + self.a2 * sin2);
        let num = num_re * num_re + num_im * num_im;
        let den = (den_re * den_re + den_im * den_im).max(1e-18);
        (num / den).max(1e-12)
    }
}

/// Stateful 64-bit float processor running on the decode thread before pushing
/// into the output ring buffer.
pub struct DspProcessor {
    sample_rate: u32,
    channels: usize,
    biquads: Vec<Biquad>,
    linear_gain: f64,
    crossfeed: Option<CrossfeedFilter>,
    active: bool,
}

struct CrossfeedFilter {
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    lo_state: [f64; 2],
    hi_in_prev: [f64; 2],
    hi_out_prev: [f64; 2],
}

impl CrossfeedFilter {
    fn new(mode: CrossfeedMode, sample_rate: f64) -> Option<Self> {
        let (fc, feed_db) = mode.params()?;
        let sr = sample_rate.max(8000.0);
        let level_ratio = 10.0_f64.powf(-feed_db / 20.0);
        let x_lo = (-2.0 * PI * fc / sr).exp();
        // Low-pass cross-channel blend + subtle high-shelf head-shadow compensation.
        let a0_lo = (1.0 - x_lo) * level_ratio;
        let b1_lo = x_lo;

        let g_hi = 1.0 / (1.0 + level_ratio);
        let x_hi = (-2.0 * PI * (fc * 1.414) / sr).exp();
        let a0_hi = (1.0 + g_hi + (1.0 - g_hi) * x_hi) * 0.5;
        let a1_hi = -((1.0 - g_hi) + (1.0 + g_hi) * x_hi) * 0.5;
        let b1_hi = x_hi;

        Some(Self {
            a0_lo,
            b1_lo,
            a0_hi,
            a1_hi,
            b1_hi,
            lo_state: [0.0; 2],
            hi_in_prev: [0.0; 2],
            hi_out_prev: [0.0; 2],
        })
    }

    #[inline]
    fn process_stereo(&mut self, l: f64, r: f64) -> (f64, f64) {
        let lo_l = self.a0_lo * l + self.b1_lo * self.lo_state[0];
        self.lo_state[0] = lo_l;
        let lo_r = self.a0_lo * r + self.b1_lo * self.lo_state[1];
        self.lo_state[1] = lo_r;

        let hi_l = self.a0_hi * l + self.a1_hi * self.hi_in_prev[0] + self.b1_hi * self.hi_out_prev[0];
        self.hi_in_prev[0] = l;
        self.hi_out_prev[0] = hi_l;

        let hi_r = self.a0_hi * r + self.a1_hi * self.hi_in_prev[1] + self.b1_hi * self.hi_out_prev[1];
        self.hi_in_prev[1] = r;
        self.hi_out_prev[1] = hi_r;

        (hi_l + lo_r, hi_r + lo_l)
    }
}

impl DspProcessor {
    pub fn new(config: &DspConfig, rg: TrackReplayGain, sample_rate: u32, channels: u16) -> Self {
        let sr = sample_rate.max(8000) as f64;
        let mut gain_db = 0.0f64;
        if let Some(rg_db) = config.effective_rg_gain_db(rg) {
            gain_db += f64::from(rg_db);
        }
        let mut biquads = Vec::new();
        if config.peq_enabled {
            gain_db += f64::from(config.preamp_db);
            for band in &config.bands {
                if let Some(bq) = Biquad::from_band(band, sr) {
                    biquads.push(bq);
                }
            }
        }
        let ch = usize::from(channels.max(1));
        let crossfeed = if ch == 2 {
            CrossfeedFilter::new(config.crossfeed, sr)
        } else {
            None
        };
        let linear_gain = 10.0_f64.powf(gain_db / 20.0);
        let active = config.is_active(rg);
        Self {
            sample_rate,
            channels: ch,
            biquads,
            linear_gain,
            crossfeed,
            active,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn matches_stream(&self, sample_rate: u32, channels: u16) -> bool {
        self.sample_rate == sample_rate && self.channels == usize::from(channels.max(1))
    }

    pub fn process_interleaved(&mut self, chunk: &mut [f32]) {
        if !self.active || chunk.is_empty() {
            return;
        }
        let ch = self.channels;
        for frame in chunk.chunks_exact_mut(ch) {
            if ch == 2 {
                let mut l = f64::from(frame[0]) * self.linear_gain;
                let mut r = f64::from(frame[1]) * self.linear_gain;
                for bq in &mut self.biquads {
                    l = bq.process(0, l);
                    r = bq.process(1, r);
                }
                if let Some(cf) = &mut self.crossfeed {
                    (l, r) = cf.process_stereo(l, r);
                }
                frame[0] = (l.clamp(-1.0, 1.0)) as f32;
                frame[1] = (r.clamp(-1.0, 1.0)) as f32;
            } else {
                for (c, sample) in frame.iter_mut().enumerate() {
                    let mut v = f64::from(*sample) * self.linear_gain;
                    if c < 2 {
                        for bq in &mut self.biquads {
                            v = bq.process(c, v);
                        }
                    }
                    *sample = (v.clamp(-1.0, 1.0)) as f32;
                }
            }
        }
    }
}

/// Decode-thread owner of a live DSP chain. A track boundary or a seek
/// supplies its own initial filter history and starts without a fade.
pub(crate) struct LiveDsp {
    current: DspProcessor,
    previous: Option<DspProcessor>,
    latest: Option<DspProcessor>,
    elapsed: usize,
    scratch: Vec<f32>,
}

impl LiveDsp {
    pub(crate) fn new(current: DspProcessor) -> Self {
        Self { current, previous: None, latest: None, elapsed: 0, scratch: Vec::new() }
    }

    pub(crate) fn matches_stream(&self, rate: u32, channels: u16) -> bool {
        self.current.matches_stream(rate, channels)
    }

    fn ramp_frames(&self) -> usize {
        (self.current.sample_rate as usize / 125).max(1) // 8 ms
    }

    pub(crate) fn frames_to_settle(&self) -> u64 {
        if self.previous.is_none() {
            return 0;
        }
        (self.ramp_frames() * (1 + usize::from(self.latest.is_some())) - self.elapsed) as u64
    }

    pub(crate) fn replace(&mut self, next: DspProcessor) {
        if !self.matches_stream(next.sample_rate, next.channels as u16) {
            *self = Self::new(next);
        } else if self.previous.is_some() {
            // Coalesce rapid edits. At most two filters run in parallel,
            // and no intermediate settings are replayed after release.
            self.latest = Some(next);
        } else if self.current.is_active() || next.is_active() {
            self.previous = Some(std::mem::replace(&mut self.current, next));
            self.elapsed = 0;
        } else {
            self.current = next;
        }
    }

    pub(crate) fn process_interleaved(&mut self, mut samples: &mut [f32]) {
        // Complementary smoothstep weights preserve unity on identical
        // signals and zero slope at both ends, including across packets.
        let total = self.ramp_frames();
        let channels = self.current.channels;
        while let Some(old) = &mut self.previous {
            let frames = (total - self.elapsed).min(samples.len() / channels);
            if frames == 0 {
                return;
            }
            let (block, rest) = samples.split_at_mut(frames * channels);
            self.scratch.clear();
            self.scratch.extend_from_slice(block);
            old.process_interleaved(&mut self.scratch);
            self.current.process_interleaved(block);
            for (out, from) in block.chunks_exact_mut(channels).zip(self.scratch.chunks_exact(channels)) {
                self.elapsed += 1;
                if self.elapsed == total {
                    break;
                }
                let t = self.elapsed as f32 / total as f32;
                let mix = t * t * (3. - 2. * t);
                for (y, x) in out.iter_mut().zip(from) {
                    *y = *x * (1. - mix) + *y * mix;
                }
            }
            if self.elapsed == total {
                self.previous = None;
                if let Some(next) = self.latest.take() {
                    self.replace(next);
                }
            }
            samples = rest;
        }
        self.current.process_interleaved(samples);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoudnessStats {
    pub lufs: f32,
    pub peak_db: f32,
    pub dr: f32,
}

/// Computes short-window ITU-R BS.1770 K-weighted integrated loudness (LUFS),
/// peak dBFS, and dynamic range (DR = Peak - RMS) over interleaved audio.
pub fn analyze_loudness_and_dr(interleaved: &[f32], channels: usize, sample_rate: u32) -> LoudnessStats {
    let ch = channels.max(1);
    let frames = interleaved.len() / ch;
    if frames == 0 {
        return LoudnessStats::default();
    }
    let sr = sample_rate.max(8000) as f64;
    // Stage 1 pre-filter (high shelf +4 dB at ~1681 Hz) + Stage 2 RLB high-pass (~38 Hz)
    let shelf = EqBand {
        freq: 1681.97,
        gain_db: 4.0,
        q: 0.707,
        kind: FilterKind::HighShelf,
    };
    let mut k_filter = Biquad::from_band(&shelf, sr);
    let mut hp_prev_x = [0.0f64; 2];
    let mut hp_prev_y = [0.0f64; 2];
    let r = (-2.0 * PI * 38.135 / sr).exp();

    let mut peak = 0.0f64;
    let mut raw_sq = 0.0f64;
    let mut k_sq = 0.0f64;
    for frame in interleaved.chunks_exact(ch) {
        for c in 0..ch.min(2) {
            let x = f64::from(frame[c]);
            peak = peak.max(x.abs());
            raw_sq += x * x;
            let k1 = if let Some(ref mut kf) = k_filter {
                kf.process(c, x)
            } else {
                x
            };
            let y = k1 - hp_prev_x[c] + r * hp_prev_y[c];
            hp_prev_x[c] = k1;
            hp_prev_y[c] = y;
            k_sq += y * y;
        }
    }
    let ch_used = ch.min(2) as f64;
    let mean_k = (k_sq / frames as f64).max(1e-12);
    let lufs = (-0.691 + 10.0 * mean_k.log10()) as f32;
    let peak_db = (20.0 * peak.max(1e-6).log10()) as f32;
    let rms_db = (10.0 * (raw_sq / (frames as f64 * ch_used)).max(1e-12).log10()) as f32;
    let dr = (peak_db - rms_db).max(0.0);
    LoudnessStats { lufs, peak_db, dr }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preamp(db: f32, rate: u32, channels: u16) -> DspProcessor {
        let mut config = DspConfig::preset_flat();
        config.preamp_db = db;
        config.peq_enabled = db != 0.;
        DspProcessor::new(&config, Default::default(), rate, channels)
    }

    #[test]
    fn live_eq_ramp_is_continuous_across_chunks_and_keeps_opposite_channels_in_phase() {
        let rate = 48_000;
        let render = |block: usize| {
            let mut dsp = LiveDsp::new(preamp(0., rate, 2));
            let mut pcm = [0.5_f32, -0.5].repeat(960);
            dsp.replace(preamp(-6., rate, 2));
            for chunk in pcm[..960].chunks_mut(block * 2) {
                dsp.process_interleaved(chunk);
            }
            dsp.replace(preamp(0., rate, 2));
            for chunk in pcm[960..].chunks_mut(block * 2) {
                dsp.process_interleaved(chunk);
            }
            pcm
        };
        let pcm = render(480);
        assert_eq!(pcm, render(17));
        assert_eq!(pcm, render(1));
        for frame in pcm.chunks_exact(2) {
            assert_eq!(frame[0], -frame[1]);
        }
        for i in (2..pcm.len()).step_by(2) {
            assert!((pcm[i] - pcm[i - 2]).abs() < 0.0012, "gain step at {i}");
        }
        assert!((pcm[958] - 0.5 * 10_f32.powf(-0.3)).abs() < 1e-6);
        assert_eq!(&pcm[1800..], &[0.5_f32, -0.5].repeat(60));
    }

    #[test]
    fn rapid_parameter_changes_finish_at_the_latest_setting_without_stale_ramps() {
        let mut dsp = LiveDsp::new(preamp(0., 44_100, 1));
        let mut pcm = vec![0.25; 2048];
        for (idx, db) in [-12., -6., -9., -3., -1., 0.].into_iter().enumerate() {
            dsp.replace(preamp(db, 44_100, 1));
            dsp.process_interleaved(&mut pcm[idx * 16..idx * 16 + 16]);
        }
        dsp.process_interleaved(&mut pcm[96..]);
        assert!(pcm.windows(2).all(|w| (w[0] - w[1]).abs() < 0.001));
        assert!(pcm[800..].iter().all(|v| *v == 0.25));
        dsp.replace(preamp(-6., 96_000, 2));
        let mut stereo = [0.5; 2];
        dsp.process_interleaved(&mut stereo);
        assert!((stereo[0] - 0.5 * 10_f32.powf(-0.3)).abs() < 1e-6);
    }

    #[test]
    fn parses_autoeq_apo_profile() {
        let txt = "\
Preamp: -5.4 dB
Filter 1: ON LSC Fc 105 Hz Gain 3.8 dB Q 0.71
Filter 2: ON PK Fc 1000 Hz Gain -2.5 dB Q 1.80
Filter 3: OFF PK Fc 3000 Hz Gain 5.0 dB Q 1.00
Filter 4: ON HSC Fc 8000 Hz Gain -1.2 dB Q 0.70
";
        let cfg = DspConfig::parse_autoeq_txt(txt).unwrap();
        assert!(cfg.peq_enabled);
        assert!((cfg.preamp_db - (-5.4)).abs() < 1e-4);
        assert_eq!(cfg.bands.len(), 3);
        assert_eq!(cfg.bands[0].kind, FilterKind::LowShelf);
        assert_eq!(cfg.bands[1].kind, FilterKind::Peaking);
        assert_eq!(cfg.bands[2].kind, FilterKind::HighShelf);
    }

    #[test]
    fn peq_and_crossfeed_modify_signal_cleanly() {
        let mut cfg = DspConfig::preset_flat();
        cfg.peq_enabled = true;
        cfg.bands[5].gain_db = 6.0; // +6 dB @ 1 kHz
        cfg.crossfeed = CrossfeedMode::JanMeier;

        let mut proc = DspProcessor::new(&cfg, TrackReplayGain::default(), 48000, 2);
        assert!(proc.is_active());
        // Left-only 1 kHz sine; crossfeed must bleed energy into the right channel.
        let mut buf = Vec::with_capacity(4800 * 2);
        for i in 0..4800 {
            let s = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin() * 0.25;
            buf.push(s);
            buf.push(0.0);
        }
        proc.process_interleaved(&mut buf);
        let right_peak = buf[1..].iter().step_by(2).fold(0.0f32, |m, &x| m.max(x.abs()));
        let left_peak = buf.iter().skip(4000).step_by(2).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(right_peak > 0.01, "crossfeed did not blend into right channel: {right_peak}");
        assert!(left_peak > 0.35, "1 kHz +6dB boost missing: {left_peak}");
    }

    #[test]
    fn replay_gain_clip_protection_limits_positive_gain() {
        let mut cfg = DspConfig::preset_flat();
        cfg.replay_gain = ReplayGainMode::Track;
        cfg.rg_prevent_clipping = true;
        let rg = TrackReplayGain {
            track_gain_db: Some(6.0),
            track_peak: Some(0.9), // max safe gain = -20*log10(0.9) ≈ +0.915 dB
            ..Default::default()
        };
        let eff = cfg.effective_rg_gain_db(rg).unwrap();
        assert!((eff - 0.915).abs() < 0.05, "unexpected effective gain: {eff}");
    }

    #[test]
    fn response_curve_and_auto_preamp_match_band_boost() {
        let mut cfg = DspConfig::preset_flat();
        cfg.bands[5].gain_db = 6.0; // 1 kHz +6.0 dB
        let resp = cfg.bands_response_db(48_000.0, &[100.0, 1000.0, 10_000.0]);
        assert!(resp[0].abs() < 0.6, "unexpected low-freq spill: {}", resp[0]);
        assert!((resp[1] - 6.0).abs() < 0.5, "unexpected 1kHz response: {}", resp[1]);
        assert!(resp[2].abs() < 0.6, "unexpected high-freq spill: {}", resp[2]);
        assert!(cfg.auto_preamp_db() <= -6.0, "auto_preamp_db should attenuate boost: {}", cfg.auto_preamp_db());
    }
}

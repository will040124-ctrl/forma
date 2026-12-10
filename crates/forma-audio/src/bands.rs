//! Log-spaced 4096-pt real FFT spectrum analyser (20 Hz – 22 kHz) and stereo
//! Peak/RMS/Clip meter.

use realfft::RealFftPlanner;

pub const BANDS: usize = 48;
const N: usize = 4096;
const F_MIN: f32 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StereoMeter {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
    pub clipped: bool,
    /// Stereo phase correlation in `-1.0..=1.0` (`+1` = mono, `0` = uncorrelated, `-1` = out of phase).
    pub correlation: f32,
    /// Approximate momentary loudness in LUFS (`-60.0..=0.0`).
    pub momentary_lufs: f32,
    /// Instantaneous crest / dynamic range estimate in dB (`Peak - RMS`).
    pub dr_estimate: f32,
}

/// Computes normalized linear peak/RMS (`0.0..=1.0+`), `0 dBFS` clip status,
/// stereo phase correlation, momentary LUFS, and DR estimate for interleaved PCM frames.
pub fn compute_stereo_meter(interleaved: &[f32], channels: usize) -> StereoMeter {
    let ch = channels.max(1);
    let frames = interleaved.len() / ch;
    if frames == 0 {
        return StereoMeter {
            momentary_lufs: -60.0,
            ..Default::default()
        };
    }
    let mut peak_l = 0.0f32;
    let mut peak_r = 0.0f32;
    let mut sum_l = 0.0f64;
    let mut sum_r = 0.0f64;
    let mut sum_lr = 0.0f64;
    for frame in interleaved.chunks_exact(ch) {
        let l = frame[0];
        let r = if ch >= 2 { frame[1] } else { l };
        let al = l.abs();
        let ar = r.abs();
        if al > peak_l {
            peak_l = al;
        }
        if ar > peak_r {
            peak_r = ar;
        }
        let lf = f64::from(l);
        let rf = f64::from(r);
        sum_l += lf * lf;
        sum_r += rf * rf;
        sum_lr += lf * rf;
    }
    let n = frames as f64;
    let rms_l = (sum_l / n).sqrt() as f32;
    let rms_r = (sum_r / n).sqrt() as f32;
    let denom = (sum_l * sum_r).sqrt();
    let correlation = if denom > 1e-12 {
        (sum_lr / denom).clamp(-1.0, 1.0) as f32
    } else {
        1.0
    };
    let mean_sq = ((sum_l + sum_r) / (2.0 * n)).max(1e-12);
    let rms_db = (10.0 * mean_sq.log10()) as f32;
    let peak_db = (20.0 * peak_l.max(peak_r).max(1e-6).log10()) as f32;
    let momentary_lufs = (rms_db - 0.691).clamp(-60.0, 0.0);
    let dr_estimate = (peak_db - rms_db).clamp(0.0, 36.0);
    StereoMeter {
        peak_l,
        peak_r,
        rms_l,
        rms_r,
        clipped: peak_l >= 0.999 || peak_r >= 0.999,
        correlation,
        momentary_lufs,
        dr_estimate,
    }
}

struct FftState {
    fft: std::sync::Arc<dyn realfft::RealToComplex<f32>>,
    hann: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<realfft::num_complex::Complex<f32>>,
    scratch: Vec<realfft::num_complex::Complex<f32>>,
    cached_rate: u32,
    band_lut: [(usize, usize, f32); BANDS],
}

impl FftState {
    fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(N);
        let hann: Vec<f32> = (0..N)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos())
            .collect();
        let input = vec![0.0f32; N];
        let spectrum = fft.make_output_vec();
        let scratch = fft.make_scratch_vec();
        Self {
            fft,
            hann,
            input,
            spectrum,
            scratch,
            cached_rate: 0,
            band_lut: [(1, 1, 0.0); BANDS],
        }
    }

    fn ensure_band_lut(&mut self, sample_rate: u32) {
        let rate = sample_rate.max(8000);
        if self.cached_rate == rate {
            return;
        }
        let f_max = (rate as f32 * 0.48).clamp(16_000.0, 22_050.0);
        let bin_hz = rate as f32 / N as f32;
        let max_bin = self.spectrum.len().saturating_sub(1);
        for b in 0..BANDS {
            let f0 = F_MIN * (f_max / F_MIN).powf(b as f32 / BANDS as f32);
            let f1 = F_MIN * (f_max / F_MIN).powf((b + 1) as f32 / BANDS as f32);
            let k0 = ((f0 / bin_hz) as usize).max(1).min(max_bin);
            let k1 = (((f1 / bin_hz) as usize).max(k0 + 1)).min(max_bin);
            let f_mid = (f0 * f1).sqrt();
            let tilt_db = (3.0 * (f_mid / 1000.0).log2()).clamp(-6.0, 9.0);
            self.band_lut[b] = (k0, k1, tilt_db);
        }
        self.cached_rate = rate;
    }
}

pub fn compute(mono: &[f32], sample_rate: u32, out: &mut [f32]) {
    static STATE: std::sync::OnceLock<std::sync::Mutex<FftState>> = std::sync::OnceLock::new();
    let Ok(mut st) = STATE.get_or_init(|| std::sync::Mutex::new(FftState::new())).lock() else {
        out.iter_mut().for_each(|v| *v = 0.0);
        return;
    };
    st.ensure_band_lut(sample_rate);
    let take = mono.len().min(N);
    let start = mono.len().saturating_sub(N);
    let src = &mono[start..start + take];
    for i in 0..take {
        st.input[i] = src[i] * st.hann[i];
    }
    st.input[take..N].fill(0.0);
    let FftState {
        fft,
        input,
        spectrum,
        scratch,
        band_lut,
        ..
    } = &mut *st;
    if fft.process_with_scratch(input, spectrum, scratch).is_err() {
        out.iter_mut().for_each(|v| *v = 0.0);
        return;
    }
    let inv_norm = 1.0 / (N as f32 / 4.0);
    for (b, dst) in out.iter_mut().enumerate().take(BANDS) {
        let (k0, k1, tilt_db) = band_lut[b];
        let mut acc = 0.0f32;
        for c in &spectrum[k0..=k1] {
            acc += (c.re * c.re + c.im * c.im).sqrt();
        }
        let mag = (acc / (k1 - k0 + 1) as f32) * inv_norm;
        let db = 20.0 * mag.max(1e-7).log10() + tilt_db;
        *dst = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin())
            .collect()
    }

    #[test]
    fn silence_is_zero() {
        let mut out = [0.0f32; BANDS];
        compute(&vec![0.0; N], 48000, &mut out);
        assert!(out.iter().all(|&v| v < 0.02));
    }

    #[test]
    fn tone_lands_in_its_band() {
        let mut out = [0.0f32; BANDS];
        compute(&sine(1000.0, 48000, 4096), 48000, &mut out);
        let peak = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap()
            .0;
        assert!(out[peak] > 0.5, "peak band {} too low: {:?}", peak, out);
        assert!(out[peak] > out[peak.saturating_sub(4)] * 1.5);
    }

    #[test]
    fn stereo_meter_tracks_channels_and_clipping() {
        let samples = vec![0.25f32, 0.5, -0.5, 1.0];
        let m = compute_stereo_meter(&samples, 2);
        assert!((m.peak_l - 0.5).abs() < 1e-5);
        assert!((m.peak_r - 1.0).abs() < 1e-5);
        assert!(m.clipped);

        let clean = compute_stereo_meter(&[0.25, -0.25, 0.25, -0.25], 2);
        assert!(!clean.clipped);
        assert!((clean.rms_l - 0.25).abs() < 1e-5);
        assert!((clean.rms_r - 0.25).abs() < 1e-5);
    }
}
//! Log-spaced spectrum bands for the analyser: real FFT over the most recent
//! window, averaged per band, normalised from -60 dBFS to 0 dBFS.

use realfft::RealFftPlanner;

pub const BANDS: usize = 48;
const N: usize = 2048;
const F_MIN: f32 = 40.0;
const F_MAX: f32 = 16000.0;

pub fn compute(mono: &[f32], sample_rate: u32, out: &mut [f32]) {
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(N);
    let mut input = vec![0.0f32; N];
    let take = mono.len().min(N);
    let start = mono.len().saturating_sub(N);
    for (dst, src) in input.iter_mut().zip(&mono[start..start + take]) {
        *dst = *src;
    }
    for (i, v) in input.iter_mut().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos();
        *v *= w;
    }
    let mut spectrum = fft.make_output_vec();
    if fft.process(&mut input, &mut spectrum).is_err() {
        out.iter_mut().for_each(|v| *v = 0.0);
        return;
    }
    let bin_hz = sample_rate as f32 / N as f32;
    for (b, dst) in out.iter_mut().enumerate().take(BANDS) {
        let f0 = F_MIN * (F_MAX / F_MIN).powf(b as f32 / BANDS as f32);
        let f1 = F_MIN * (F_MAX / F_MIN).powf((b + 1) as f32 / BANDS as f32);
        let k0 = ((f0 / bin_hz) as usize).max(1);
        let k1 = (((f1 / bin_hz) as usize).max(k0 + 1)).min(spectrum.len() - 1);
        let mut acc = 0.0f32;
        for k in k0..=k1 {
            let c = spectrum[k];
            acc += (c.re * c.re + c.im * c.im).sqrt();
        }
        let mag = acc / (k1 - k0 + 1) as f32 / (N as f32 / 4.0);
        let db = 20.0 * mag.max(1e-7).log10();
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
        compute(&vec![0.0; 2048], 48000, &mut out);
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
}
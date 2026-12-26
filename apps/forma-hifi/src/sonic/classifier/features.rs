//! Local musicnn input. One decoder per recording, one FFT plan per worker.
//! Each returned patch is row-major [187 time frames, 96 Slaney mel bands].
use forma_audio::decode::Decoder;
use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Async, FixedAsync, Resampler, SincInterpolationParameters, WindowFunction};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const HZ: usize = 16_000;
const SAMPLES: usize = HZ * 3;
const FFT: usize = 512;
const HOP: usize = 256;
const FRAMES: usize = 187;
const MELS: usize = 96;

// librosa's non-HTK scale is linear below 1 kHz and logarithmic above.
// Compute edges at double precision, keeping just the nonzero triangle taps.
fn mel_bank() -> Vec<(usize, usize, f32)> {
    let step = 6.4_f64.ln() / 27.;
    let high = 15. + ((HZ as f64 / 2.) / 1000.).ln() / step;
    let edges: [f64; MELS + 2] = std::array::from_fn(|i| {
        let mel = i as f64 * high / (MELS + 1) as f64;
        if mel < 15. {
            mel * (200. / 3.)
        } else {
            1000. * ((mel - 15.) * step).exp()
        }
    });
    let mut bank = Vec::with_capacity(FFT);
    for (band, edges) in edges.windows(3).enumerate() {
        let (a, b, c) = (edges[0], edges[1], edges[2]);
        for bin in 0..=FFT / 2 {
            let hz = bin as f64 * HZ as f64 / FFT as f64;
            let peak = ((hz - a) / (b - a)).min((c - hz) / (c - b));
            if peak > 0. {
                bank.push((band, bin, (peak * 2. / (c - a)) as f32));
            }
        }
    }
    bank
}

// Spread non-overlapping excerpts through the interior of the CUE slice.
// The only rounding here is inward to complete sample frames.
fn excerpts(start: f64, seconds: f64, duration: f64, rate: usize) -> Option<Vec<(u64, usize)>> {
    if !start.is_finite() || !seconds.is_finite() || start < 0. || seconds <= 0. {
        return None;
    }
    let mut end = start + seconds;
    if duration.is_finite() && duration > 0. {
        end = end.min(duration);
    }
    let hz = rate as u64;
    if !end.is_finite() || end * rate as f64 > i64::MAX as f64 || hz == 0 {
        return None;
    }
    let begin = (start * rate as f64).ceil() as u64;
    let limit = (end * rate as f64).floor() as u64;
    let length = limit.checked_sub(begin)?;
    // Below half a patch, silence padding would dominate the prediction.
    if length < hz * 3 / 2 {
        return None;
    }
    let span = (hz * 3).min(length);
    let count = match length / hz {
        0..=5 => 1,
        6..=8 => 2,
        9..=119 => 3,
        120..=239 => 4,
        _ => 5,
    };
    let gap = (length - count * span) / (count + 1);
    Some(
        (0..count)
            .map(|i| (begin + gap + i * (span + gap), span as usize))
            .collect(),
    )
}

// Use the same SIMD windowed-sinc resampler as the audio output. Scale the
// filter with the decimation ratio to keep the stopband below output Nyquist,
// including 192/384 kHz sources. Reuse it across independent excerpts.
struct LowPass {
    rate: usize,
    inner: Async<f32>,
    block: usize,
    output: Vec<f32>,
}

impl LowPass {
    fn new(rate: usize) -> Option<Self> {
        let ratio = HZ as f64 / rate as f64;
        const BASE: usize = 128;
        let taps = ((BASE as f64 / ratio.min(1.)).ceil() as usize).next_multiple_of(8);
        let block = taps.max(2048);
        let window = WindowFunction::BlackmanHarris2;
        let params = SincInterpolationParameters::new(taps, window)
            .f_cutoff(rubato::calculate_cutoff(BASE, window));
        let inner =
            Async::<f32>::new_sinc(ratio, 1.0, &params, block, 1, FixedAsync::Input).ok()?;
        let output = vec![0.; inner.output_frames_max()];
        Some(Self {
            rate,
            inner,
            block,
            output,
        })
    }

    fn convert(
        &mut self,
        input: &mut Vec<f32>,
        signal: &mut [f32],
        stop: &AtomicBool,
    ) -> Option<()> {
        self.inner.reset();
        let mut delay = self.inner.output_delay();
        let frames = (input.len() as u64 * HZ as u64 + self.rate as u64 / 2) / self.rate as u64;
        let target = usize::try_from(frames).ok()?.min(signal.len());
        // Padding is private to this excerpt. Flush the tail without reading
        // samples belonging to the next song or carrying state across seeks.
        input.resize(
            input.len().next_multiple_of(self.block) + self.block * 2,
            0.,
        );
        let mut copied = 0;
        for block in input.chunks_exact(self.block) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let samples = InterleavedSlice::new(block, 1, self.block).ok()?;
            let capacity = self.output.len();
            let mut output = InterleavedSlice::new_mut(&mut self.output, 1, capacity).ok()?;
            let (_, written) = self
                .inner
                .process_into_buffer(&samples, &mut output, None)
                .ok()?;
            let skip = delay.min(written);
            delay -= skip;
            let n = (written - skip).min(target - copied);
            signal[copied..copied + n].copy_from_slice(self.output.get(skip..skip + n)?);
            copied += n;
            if copied == target {
                return Some(());
            }
        }
        None
    }
}

// Require some sustained AC content. A DC offset, isolated click or digital
// silence must not produce a confident classification for an empty excerpt.
fn audible(samples: &[f32]) -> bool {
    let mut active = 0;
    for block in samples.chunks_exact(HZ / 20) {
        let mut sum = 0_f64;
        let mut power = 0_f64;
        for &v in block {
            let v = f64::from(v);
            sum += v;
            power += v * v;
        }
        if !power.is_finite() {
            return false;
        }
        let n = block.len() as f64;
        if power / n - (sum / n).powi(2) > 1e-8 {
            active += 1;
        }
    }
    active >= 4
}

pub(super) struct Frontend {
    fft: Arc<dyn RealToComplex<f32>>,
    window: [f32; FFT],
    bank: Vec<(usize, usize, f32)>,
    frame: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    packet: Vec<f32>,
    mono: Vec<f32>,
    signal: Vec<f32>,
    lowpass: Option<LowPass>,
}

impl Frontend {
    pub(super) fn new() -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT);
        Self {
            // Periodic Hann, unlike a symmetric N-1 analysis window.
            window: std::array::from_fn(|i| {
                let angle = std::f64::consts::TAU * i as f64 / FFT as f64;
                (0.5 - 0.5 * angle.cos()) as f32
            }),
            bank: mel_bank(),
            frame: vec![0.; FFT],
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            packet: Vec::new(),
            mono: Vec::new(),
            signal: vec![0.; SAMPLES],
            lowpass: None,
        }
    }

    pub(super) fn patches(
        &mut self,
        path: &Path,
        start: f64,
        seconds: f64,
        stop: &AtomicBool,
    ) -> Vec<Vec<f32>> {
        self.extract(path, start, seconds, stop).unwrap_or_default()
    }

    fn extract(
        &mut self,
        path: &Path,
        start: f64,
        seconds: f64,
        stop: &AtomicBool,
    ) -> Option<Vec<Vec<f32>>> {
        if stop.load(Ordering::Relaxed)
            || !seconds.is_finite()
            || seconds < 1.5
            || !start.is_finite()
            || start < 0.
        {
            return None;
        }
        let mut decoder = Decoder::open(path).ok()?;
        let rate = decoder.spec().sample_rate as usize;
        let channels = usize::from(decoder.spec().channels);
        if !(8_000..=768_000).contains(&rate) || !(1..=32).contains(&channels) {
            return None;
        }
        let ranges = excerpts(start, seconds, decoder.duration(), rate)?;
        let mut patches = Vec::with_capacity(ranges.len());
        for (begin, length) in ranges {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            self.read_mono(&mut decoder, begin, length, stop)?;
            self.signal.fill(0.);
            if rate == HZ {
                self.signal.get_mut(..length)?.copy_from_slice(&self.mono);
            } else {
                if self
                    .lowpass
                    .as_ref()
                    .is_none_or(|filter| filter.rate != rate)
                {
                    self.lowpass = Some(LowPass::new(rate)?);
                }
                self.lowpass
                    .as_mut()?
                    .convert(&mut self.mono, &mut self.signal, stop)?;
            }
            if audible(&self.signal) {
                patches.push(self.spectrogram(stop)?);
            }
        }
        (!stop.load(Ordering::Relaxed)).then_some(patches)
    }

    fn read_mono(
        &mut self,
        decoder: &mut Decoder,
        begin: u64,
        length: usize,
        stop: &AtomicBool,
    ) -> Option<()> {
        let rate = u64::from(decoder.spec().sample_rate);
        let channels = usize::from(decoder.spec().channels);
        let mut reached = 0;
        if begin > 0 {
            let mut seek = |pos: u64| {
                let actual = decoder.seek_position(pos as f64 / rate as f64).ok()?;
                (actual >= 0. && actual.is_finite()).then(|| (actual * rate as f64).round() as u64)
            };
            reached = seek(begin)?;
            if reached > begin && !stop.load(Ordering::Relaxed) {
                reached = seek(begin.saturating_sub(rate / 4))?;
            }
        }
        let mut skip = usize::try_from(begin.checked_sub(reached)?).ok()?;
        self.mono.clear();
        self.mono.reserve(length);
        while self.mono.len() < length {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            self.packet.clear();
            let eof = decoder.next_chunk(&mut self.packet).ok()?;
            let frames = self.packet.chunks_exact(channels);
            if frames.len() == 0 || !frames.remainder().is_empty() {
                return None;
            }
            let discard = skip.min(frames.len());
            skip -= discard;
            let count = length - self.mono.len();
            self.mono.extend(
                frames
                    .skip(discard)
                    .take(count)
                    .map(|samples| match samples {
                        [v] => *v,
                        [a, b] => (a + b) * 0.5,
                        _ => samples.iter().sum::<f32>() / channels as f32,
                    }),
            );
            if eof && self.mono.len() < length {
                return None;
            }
        }
        Some(())
    }

    fn spectrogram(&mut self, stop: &AtomicBool) -> Option<Vec<f32>> {
        let mut patch = vec![0_f32; FRAMES * MELS];
        let mut power = [0_f32; FFT / 2 + 1];
        for (row, mel) in patch.chunks_exact_mut(MELS).enumerate() {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            // The first center is sample zero. Reflection excludes the edge
            // sample. The requested last frame ends at 47871, before the tail.
            for (i, v) in self.frame.iter_mut().enumerate() {
                *v = self.signal[(row * HOP + i).abs_diff(FFT / 2)] * self.window[i];
            }
            self.fft
                .process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch)
                .ok()?;
            for (dst, bin) in power.iter_mut().zip(&self.spectrum) {
                *dst = bin.norm_sqr();
            }
            for &(band, bin, weight) in &self.bank {
                mel[band] += power[bin] * weight;
            }
            for value in mel {
                *value = (1. + 10_000. * *value).log10();
                if !value.is_finite() {
                    return None;
                }
            }
        }
        Some(patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_stay_inside_fractional_cue_boundaries() {
        let start = 23. / 75.;
        for rate in [8_000, 44_100, 96_000, 192_000, 384_000] {
            for length in [1.8, 3., 7., 24., 180., 321.] {
                let ranges = excerpts(start, length, 900., rate).unwrap();
                assert!((1..=5).contains(&ranges.len()));
                let mut previous = (start * rate as f64).ceil() as u64;
                for (begin, frames) in ranges {
                    assert!(begin >= previous && frames <= 3 * rate);
                    previous = begin + frames as u64;
                    assert!(previous <= ((start + length) * rate as f64).floor() as u64);
                }
            }
        }
        assert!(excerpts(start, 60., start + 1., HZ).is_none());
    }

    #[test]
    fn first_frame_has_unit_center_gain_and_no_duplicate_edge_sample() {
        let mut frontend = Frontend::new();
        let stop = AtomicBool::new(false);
        frontend.signal[0] = 1.;
        assert!(!audible(&frontend.signal));
        let patch = frontend.spectrogram(&stop).unwrap();
        assert_eq!(patch.len(), 187 * 96);
        let mut gains = [0_f32; MELS];
        for &(band, _, weight) in &frontend.bank {
            gains[band] += weight;
        }
        for (&value, gain) in patch.iter().zip(gains) {
            assert!(gain > 0.);
            assert!((value - (1. + 10_000. * gain).log10()).abs() < 1e-5);
        }
        assert!(patch[MELS..].iter().all(|v| *v == 0.));
        stop.store(true, Ordering::Relaxed);
        assert!(frontend.spectrogram(&stop).is_none());
    }
}

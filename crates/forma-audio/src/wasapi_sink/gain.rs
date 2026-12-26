//! Software gain at the output clock. The DoP path never calls this.
#[derive(Default)]
pub(super) struct OutputGain {
    level: Option<f32>,
    start: f32,
    target: f32,
    elapsed: usize,
    duration: usize,
}

impl OutputGain {
    pub(super) fn apply(&mut self, pcm: &mut [f32], channels: usize, rate: u32, gain: f32) {
        let gain = if gain.is_finite() { gain.clamp(0., 1.) } else { 0. };
        if self.level.is_none() {
            self.level = Some(gain);
            self.target = gain;
        }
        if self.target != gain {
            self.start = self.level.unwrap_or(gain);
            self.target = gain;
            self.elapsed = 0;
            self.duration = (rate as usize / 200).max(1); // 5 ms
        }
        let channels = channels.max(1);
        let moving = (self.duration - self.elapsed).min(pcm.len() / channels);
        let (ramp, rest) = pcm.split_at_mut(moving * channels);
        for frame in ramp.chunks_exact_mut(channels) {
            self.elapsed += 1;
            let t = self.elapsed as f32 / self.duration as f32;
            let level = if self.elapsed == self.duration {
                gain
            } else {
                self.start + (gain - self.start) * (t * t * (3. - 2. * t))
            };
            self.level = Some(level);
            for sample in frame {
                *sample *= level;
            }
        }
        if gain != 1. {
            for sample in rest {
                *sample *= gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_and_settled_unity_do_not_change_source_samples() {
        let mut volume = OutputGain::default();
        let mut pcm = [0.12497, -0.841, 1., -1.];
        let reference = pcm;
        volume.apply(&mut pcm, 2, 48_000, 1.);
        assert_eq!(pcm, reference);
        volume.apply(&mut [0.2; 600], 2, 48_000, 0.);
        volume.apply(&mut [0.2; 600], 2, 48_000, 1.);
        volume.apply(&mut pcm, 2, 48_000, 1.);
        assert_eq!(pcm, reference);
        let mut first = [0.9; 16];
        OutputGain::default().apply(&mut first, 2, 48_000, 0.);
        assert_eq!(first, [0.; 16]);
    }

    #[test]
    fn continuous_gain_changes_use_the_device_clock_and_keep_stereo_linked() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let mut volume = OutputGain::default();
            let mut pcm = [0.5, -0.5].repeat(rate as usize / 100);
            volume.apply(&mut [0.; 2], 2, rate, 1.);
            let pivot = (rate as usize / 500) * 2;
            volume.apply(&mut pcm[..pivot], 2, rate, 0.);
            for block in pcm[pivot..].chunks_mut(14) {
                volume.apply(block, 2, rate, 0.9);
            }
            assert!(pcm[0] > 0.499 && pcm[pivot - 2] < 0.4);
            for i in (2..pcm.len()).step_by(2) {
                assert_eq!(pcm[i], -pcm[i + 1]);
                assert!((pcm[i] - pcm[i - 2]).abs() < 0.004);
            }
            assert_eq!(pcm[pcm.len() - 2], 0.45);
        }
    }
}

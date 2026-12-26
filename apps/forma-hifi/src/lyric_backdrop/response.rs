//! Visual response derived from the most recent mono PCM in source time.
/// Five-band audio envelope + transient onset for stage & lyric motion.
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioEnvelope {
    pub bass: f32,
    pub mid: f32,
    pub vocal: f32,
    pub treble: f32,
    pub power: f32,
    pub onset: f32,
}

impl AudioEnvelope {
    pub(crate) fn window(sample_rate: u32) -> usize {
        sample_rate.clamp(8_000, 384_000) as usize / 50
    }

    /// Use a fixed time window and fixed cutoff frequencies. Only animate the
    /// short release after pausing. A cold, paused scene never schedules work.
    pub fn step(
        &mut self,
        samples: &[f32],
        playing: bool,
        reduced: bool,
        sample_rate: u32,
        dt: f32,
    ) -> bool {
        if reduced {
            *self = Self::default();
            return false;
        }
        let mut target_bass = 0.0f32;
        let mut target_mid = 0.0f32;
        let mut target_vocal = 0.0f32;
        let mut target_treble = 0.0f32;
        let mut target_power = 0.0f32;
        let mut raw_onset = 0.0f32;

        if playing && !samples.is_empty() {
            let rate = sample_rate.clamp(8_000, 384_000) as f32;
            let take = samples.len().min(Self::window(sample_rate));
            let slice = &samples[samples.len() - take..];
            let coeff = |hz: f32| -(-std::f32::consts::TAU * hz / rate).exp_m1();
            let (bass, mid, vocal) = (coeff(240.), coeff(1520.), coeff(4750.));
            // Cascaded 1-pole crossovers separating sub/bass, mid, vocal presence, and air.
            let mut lp_bass = 0.0f32;
            let mut lp_mid = 0.0f32;
            let mut lp_vocal = 0.0f32;
            let (mut bass_sq, mut mid_sq, mut vocal_sq, mut treble_sq) =
                (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for &x in slice {
                let x = if x.is_finite() { x.clamp(-4., 4.) } else { 0. };
                lp_bass += bass * (x - lp_bass);
                lp_mid += mid * (x - lp_mid);
                lp_vocal += vocal * (x - lp_vocal);
                let mid_band = lp_mid - lp_bass;
                let vocal_band = lp_vocal - lp_mid;
                let treble_band = x - lp_vocal;
                bass_sq += lp_bass * lp_bass;
                mid_sq += mid_band * mid_band;
                vocal_sq += vocal_band * vocal_band;
                treble_sq += treble_band * treble_band;
            }
            let n = take as f32;
            target_bass = ((bass_sq / n).sqrt() * 4.2).powf(1.25).clamp(0.0, 1.0);
            target_mid = ((mid_sq / n).sqrt() * 4.8).powf(1.25).clamp(0.0, 1.0);
            target_vocal = ((vocal_sq / n).sqrt() * 5.2).powf(1.15).clamp(0.0, 1.0);
            target_treble = ((treble_sq / n).sqrt() * 6.0).powf(1.25).clamp(0.0, 1.0);
            let broadband = (target_bass * 0.28
                + target_mid * 0.24
                + target_vocal * 0.34
                + target_treble * 0.14)
                .clamp(0.0, 1.0);
            target_power = (target_bass * 0.62 + target_mid * 0.38).clamp(0.0, 1.0);
            let prev =
                (self.bass * 0.28 + self.mid * 0.24 + self.vocal * 0.34 + self.treble * 0.14)
                    .clamp(0.0, 1.0);
            raw_onset = ((broadband - prev) * 6.5).clamp(0.0, 1.0);
        }

        let dt = if dt.is_finite() {
            dt.clamp(0., 0.12)
        } else {
            0.
        };
        // Rate-independent attack and release. Use a softer release during
        // playback so tiny gaps between vocal syllables do not pulse the page.
        let attack = -(-dt * 22.).exp_m1();
        let release = -(-dt * if playing { 8.5 } else { 14. }).exp_m1();
        for (value, target) in [
            (&mut self.bass, target_bass),
            (&mut self.mid, target_mid),
            (&mut self.vocal, target_vocal),
            (&mut self.treble, target_treble),
            (&mut self.power, target_power),
        ] {
            *value += (target - *value) * if target > *value { attack } else { release };
        }
        self.onset = (self.onset * (-dt * 10.).exp()).max(raw_onset);
        let moving = [
            self.bass,
            self.mid,
            self.vocal,
            self.treble,
            self.power,
            self.onset,
        ]
        .into_iter()
        .any(|v| v > 0.003);
        if !moving && !playing {
            *self = Self::default();
        }
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(hz: u32, rate: u32, fps: u32) -> AudioEnvelope {
        let samples: Vec<_> = (0..rate / 20)
            .map(|i| 0.10 * (std::f32::consts::TAU * i as f32 * hz as f32 / rate as f32).sin())
            .collect();
        let mut envelope = AudioEnvelope::default();
        for _ in 0..fps {
            envelope.step(&samples, true, false, rate, 1. / fps as f32);
        }
        envelope
    }

    #[test]
    fn the_same_music_does_not_pulse_harder_on_a_higher_rate_output() {
        for hz in [80, 750, 2200, 7000] {
            let a = response(hz, 44100, 60);
            for rate in [48000, 96000, 192000] {
                let b = response(hz, rate, 120);
                assert!((a.bass - b.bass).abs() < 0.017, "{hz}: {a:?} {b:?}");
                assert!((a.vocal - b.vocal).abs() < 0.042, "{hz}: {a:?} {b:?}");
                assert!((a.power - b.power).abs() < 0.027, "{hz}: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_pause_settles_and_reduced_motion_is_immediate() {
        let mut e = response(120, 48000, 60);
        assert!(e.bass > e.vocal);
        let initial = e.bass;
        assert!(e.step(&[], false, false, 48000, 1. / 120.));
        assert!(e.bass > 0. && e.bass < initial);
        for _ in 0..120 {
            e.step(&[], false, false, 48000, 1. / 60.);
        }
        assert!(!e.step(&[], false, false, 48000, 1. / 60.));
        assert_eq!(e.power, 0.);
        assert_eq!(e.onset, 0.);
        assert!(e.step(&[0.42; 4096], true, false, 96000, 1. / 60.));
        assert!(!e.step(&[0.42; 4096], true, true, 96000, 1. / 60.));
        assert_eq!(e.power, 0.);
        assert_eq!(e.bass, 0.);
    }

    #[test]
    fn a_bad_sample_cannot_poison_later_frames() {
        let mut e = AudioEnvelope::default();
        e.step(&[f32::NAN, f32::INFINITY, 0., 0.1], true, false, 0, 0.016);
        assert!(e.onset.is_finite() && e.bass.is_finite() && e.power.is_finite());
    }
}

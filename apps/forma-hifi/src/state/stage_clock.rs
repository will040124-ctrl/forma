//! De-quantize the audio engine's block counter on high refresh displays.
//! Bound extrapolation to less than a shared-mode audio period. Never change
//! transport, lyric offsets, persisted positions or desktop lyric timing.

#[derive(Clone, Copy, Default)]
pub(super) struct StageClock {
    token: Option<(u64, u64)>,
    head: f64,
    drawn: f64,
}

impl StageClock {
    pub fn tick(&mut self, token: Option<(u64, u64)>, head: f64, dt: f64) {
        let continuous = token.is_some()
            && token == self.token
            && dt > 0.
            && dt < 0.075
            && head >= self.head
            && (head - self.head - dt).abs() < 0.065;
        self.drawn = if continuous {
            let predicted = self.drawn + dt;
            // This low-pass correction follows the measured sample counter.
            // Stop coasting immediately if the output stalls for a full block.
            let correction = 1. - (-dt / 0.083).exp();
            (predicted + (head - predicted) * correction)
                .max(self.drawn)
                .clamp((head - 0.015).max(0.), head + 0.009)
        } else {
            head
        };
        self.token = token;
        self.head = head;
    }

    pub fn position(&self, head: f64) -> f64 {
        if self.token.is_some() && self.head == head {
            self.drawn
        } else {
            head
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_refresh_does_not_repeat_whole_audio_blocks() {
        for rate in [60., 120., 144., 180., 240.] {
            let mut clock = StageClock::default();
            let dt = 1. / rate;
            let mut prior = 0.;
            for i in 0..=600 {
                let head = (i as f64 * dt * 100.).floor() / 100.;
                clock.tick(Some((2, 3)), head, dt);
                let out = clock.position(head);
                assert!((head - out).abs() <= 0.0151);
                if i > 20 {
                    assert!((out - prior - dt).abs() < dt * 0.25, "{rate}Hz at {i}");
                }
                prior = out;
            }
        }
    }

    #[test]
    fn freeze_seek_stall_and_track_change_resync_to_the_source() {
        let mut clock = StageClock::default();
        clock.tick(Some((2, 3)), 4., 0.016);
        for _ in 0..80 {
            clock.tick(Some((2, 3)), 4., 0.016);
        }
        assert!((4.0..=4.009).contains(&clock.position(4.)));
        for (token, t) in [
            (None, 4.),
            (Some((2, 3)), 4.),
            (Some((2, 4)), 4.04),
            (Some((2, 4)), 2.),
            (Some((3, 4)), 2.04),
            (Some((3, 4)), 80.),
        ] {
            clock.tick(token, t, 0.006);
            assert_eq!(clock.position(t), t);
        }
        assert_eq!(clock.position(80.5), 80.5);
    }
}

//! The same onset drives a visible letter and its vibrating bridge.
//! Only glyphs already on screen are submitted to the GPU.
use super::*;

impl Canvas<'_> {
    fn drop_at(&self, page: &Page) -> Option<(f32, f32, f32)> {
        if self.display.reduced || !self.display.word_reveal {
            return None;
        }
        let t = self.clock;
        page.pieces
            .iter()
            .rev()
            .filter(|p| p.start <= t)
            .find_map(|p| {
                let g = p.letters().iter().rev().find(|g| g.start <= t)?;
                let age = (t - g.start) as f32;
                Some((p.place.area.center()[0] + g.x, age, p.place.font))
            })
    }

    pub(super) fn strings(&mut self, page: &Page, alpha: f32) {
        let (w, h) = (self.w, self.h);
        let ink = self.inks.accent;
        let fg = self.inks.foreground;
        let clock = if self.display.reduced {
            0.
        } else {
            self.clock as f32
        };
        let active = self.drop_at(page);
        let (x, age, _) = active.unwrap_or((0.5 * w, 0., 0.));
        let key = (x / w).clamp(0.04, 0.96);
        let base = h * (BRIDGE + 0.073);
        let energy = self.display.audio_energy.1.clamp(0., 1.);
        let amp = if active.is_some() {
            (-3.75 * age).exp() * (0.041 + energy * 0.032)
        } else {
            0.
        };
        let wave = |u: f32, k: f32| {
            let dist = (u - key).abs();
            let pin = (u * std::f32::consts::PI).sin();
            let bow = (u * TAU * 1.18 - k * 1.33 + clock * 0.48).sin();
            let chord = (age * 22. - dist * 13. + k * 0.56).cos();
            let bend = 0.057 * bow + k * 0.066 * (u * TAU + clock * 0.52).cos();
            let vibration = amp * chord * (-8. * dist).exp() * (1. - 0.4 * k);
            base + h * pin * (bend + vibration + k * 0.13)
        };
        // A silk thread rotating about a vibrating string. The ruled surface
        // narrows where the two trajectories meet.
        for i in (0..=16).rev() {
            let k = i as f32 / 16.;
            let accent = i == 0 || i == 16;
            let mut curve = PathBuilder::stroke(px(if i == 0 { 1.41 } else { 0.81 }));
            let steps = 100;
            for n in 0..=steps {
                let u = 0.019 + 0.962 * n as f32 / steps as f32;
                let p = self.p(w * u, wave(u, k));
                if n == 0 {
                    curve.move_to(p)
                } else {
                    curve.line_to(p)
                }
            }
            let c = ink.blend(fg.opacity(k * 0.73));
            self.path(
                curve,
                c,
                alpha
                    * if accent {
                        0.88 - 0.52 * k
                    } else {
                        0.14 + 0.04 * (k * TAU - clock).sin()
                    },
            );
        }
        if active.is_some() {
            let bead = [x, wave(key, 0.)];
            let r = (0.008 * h).clamp(1.9, 5.1);
            self.light(bead, r * (6. + amp * 65.), ink, alpha * 0.54);
            self.disc(bead, r * 1.55, ink, alpha * 0.43);
            self.disc(bead, r, fg, alpha);
        }
    }
}

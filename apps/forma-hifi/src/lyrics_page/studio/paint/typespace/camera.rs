//! Transport-driven camera. Exposure and target coordinates are sampled
//! from the same world as the type, independent of render history.
use super::*;

fn bridge(t: f64, a: &Verse, b: &Verse) -> f32 {
    let lead = b.marks.first().map_or(0.45, |m| m.end - m.at);
    let early = ((b.start - a.start).max(0.) * 0.30).min(0.36);
    let late = ((b.end - b.start).max(0.) * 0.34).min((lead * 0.80).clamp(0.18, 0.40));
    // The leading edge can align to an onset in the recording. The end
    // stays relative to the first sung word even with a large TTML pickup.
    let at = b.cue.cut.max(b.start - early * 0.6);
    ramp(phase(at - early, b.start + late, t))
}

impl Verse {
    fn anchor(&self) -> (Pt, f32) {
        self.marks
            .iter()
            .max_by(|a, b| {
                let weight = |m: &Mark| m.size * (0.55 + (m.end - m.at).max(0.).sqrt() as f32);
                weight(a).total_cmp(&weight(b))
            })
            .map_or((self.center, 0.), |m| (add(self.center, m.pos), m.size))
    }

    fn focus(&self, t: f64, amount: f32) -> Lens {
        let u = phase(self.start, self.end, t);
        let mut point = [0., 0.];
        let mut height = 0.17;
        if let Some(first) = self.marks.first() {
            point = first.pos;
            height = first.size;
            for pair in self.marks.windows(2) {
                let a = pair[0];
                let b = pair[1];
                if t < a.at {
                    break;
                }
                let f = phase(a.at, b.at, t);
                let k = 0.34 * f + 0.66 * ramp(f);
                point = between(a.pos, b.pos, k);
                height = a.size + (b.size - a.size) * k;
            }
        }
        let settle = ramp((u - 0.58) / 0.40);
        let (horizontal, vertical) = match self.cue.form {
            Form::Ribbon => (0.51, 0.22),
            Form::Steps => (0.23, 0.42),
            Form::Pivot => (0.39, 0.32),
            Form::Print => (0.30, 0.28),
        };
        let turn = self.tilt * amount * (1.21 - u * 0.49 - settle * 0.34);
        let travel = mul(
            [point[0] * horizontal, point[1] * vertical],
            amount * (1. - 0.68 * settle),
        );
        let aim = rot(travel, turn);
        let (s, c) = turn.abs().sin_cos();
        let [w, h] = self.extent;
        let limit = (0.445 * self.aspect / (w * c + h * s + aim[0].abs()).max(0.01))
            .min(0.462 / (h * c + w * s + aim[1].abs()).max(0.01));
        Lens {
            center: add(self.center, travel),
            sun: self.anchor(),
            energy: self.cue.energy,
            day: if self.cue.day { 1. } else { 0. },
            angle: turn,
            zoom: (self.zoom
                * (1.
                    + amount
                        * (0.09 + 0.11 * self.cue.energy + 0.32 * (0.17 - height) - 0.16 * u)))
                .min(limit),
        }
    }
}

impl Lens {
    fn blend(self, next: Self, k: f32, form: Form, cut: bool, amount: f32) -> Self {
        let lift = amount * 4. * k * (1. - k);
        let center = between(self.center, next.center, k);
        let sign = if next.center[0] >= self.center[0] {
            1.
        } else {
            -1.
        };
        let (roll, rise, retreat) = match form {
            Form::Pivot => (0.245, 0.09, 0.34),
            Form::Steps => (0.068, 0.024, 0.16),
            Form::Ribbon => (-0.051, 0.074, 0.12),
            Form::Print => (-0.103, 0.085, 0.23),
        };
        let depth = retreat + if cut { 0.071 } else { 0. };
        Self {
            energy: self.energy + (next.energy - self.energy) * k,
            center: add(center, [0., -rise * lift * sign]),
            sun: (
                between(self.sun.0, next.sun.0, k),
                self.sun.1 + (next.sun.1 - self.sun.1) * k,
            ),
            day: self.day + (next.day - self.day) * k,
            angle: self.angle + (next.angle - self.angle) * k + roll * lift * sign,
            zoom: (self.zoom + (next.zoom - self.zoom) * k) * (1. - depth * lift),
        }
    }
}

pub(super) fn tracking(v: &[&Verse], i: usize, t: f64, amount: f32) -> Lens {
    let now = &v[i];
    let current = now.focus(t, amount);
    if i > 0 {
        let prev = &v[i - 1];
        let k = bridge(t, prev, now);
        if k < 1. {
            return prev.focus(t, amount).blend(
                current,
                k,
                now.cue.form,
                prev.cue.section != now.cue.section,
                amount,
            );
        }
    }
    if let Some(next) = v.get(i + 1) {
        let k = bridge(t, now, next);
        if k > 0. {
            return current.blend(
                next.focus(t, amount),
                k,
                next.cue.form,
                now.cue.section != next.cue.section,
                amount,
            );
        }
    }
    current
}

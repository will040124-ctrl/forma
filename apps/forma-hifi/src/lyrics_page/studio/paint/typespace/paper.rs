//! A paper slip and its text form one rigid group. Sample the swing
//! analytically to avoid stale animations during seeks or playback changes.
use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Pose {
    pin: Pt,
    travel: Pt,
    pub angle: f32,
    pub opacity: f32,
}

impl Pose {
    pub(super) fn sample(run: &Run, day: bool, time: f64, animate: bool) -> Self {
        if !animate || run.band <= 0. {
            return Self {
                opacity: 1.,
                ..Self::default()
            };
        }
        let u = phase(run.at - 0.34, run.at + 0.14, time);
        let carry = 1. - ramp(u);
        let settle = (u * std::f32::consts::PI * 1.6).sin() * u * carry;
        let sign = if day { 1. } else { -1. };
        let d = add(run.b, mul(run.a, -1.));
        let along = mul(d, 1. / d[0].hypot(d[1]).max(0.01));
        let normal = [-along[1], along[0]];
        let depth = run.band * (carry + 0.52 * settle);
        Self {
            pin: if day { run.b } else { run.a },
            travel: add(
                mul(along, sign * depth * 1.56),
                mul(normal, depth * (-0.68)),
            ),
            angle: sign * (0.155 * carry + 0.16 * settle),
            opacity: ramp(u * 1.65),
        }
    }
    pub(super) fn attenuate(mut self, amount: f32) -> Self {
        self.travel = mul(self.travel, amount);
        self.angle *= amount;
        self
    }

    pub(super) fn place(&self, p: Pt) -> Pt {
        if self.angle == 0. {
            return add(p, self.travel);
        }
        add(
            add(self.pin, self.travel),
            rot(add(p, mul(self.pin, -1.)), self.angle),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_strip_carries_ink_without_stretching_or_flashing_between_cues() {
        let r = Run {
            a: [-0.42, 0.05],
            b: [0.33, 0.19],
            at: 1.,
            end: 1.7,
            main: false,
            band: 0.09,
        };
        for day in [true, false] {
            let sample = |time| Pose::sample(&r, day, time, true);
            assert_eq!(sample(0.5).opacity, 0.);
            let off = Pose::sample(&r, day, 0.5, false);
            assert_eq!(off.opacity, 1.);
            assert_eq!(off.place(r.a), r.a);
            let mid = between(r.a, r.b, 0.37);
            let p = sample(0.85);
            let expected = between(p.place(r.a), p.place(r.b), 0.37);
            for i in 0..2 {
                assert!((expected[i] - p.place(mid)[i]).abs() < 0.00001);
            }
            assert_eq!(sample(1.5).place(mid), mid);
            assert_eq!(p.place(mid), sample(0.85).place(mid));
        }
    }
}

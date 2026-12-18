//! Reuse a physical edge in both shots. The correspondence follows the
//! screen, so a mirrored site never twists the arch through itself.
use super::*;
use std::f32::consts::{PI, TAU};

const N: usize = 64;
#[derive(Clone, Copy)]
pub(super) struct Guide {
    pub(super) joint: Pt,
    curve: [Pt; N + 1],
}

impl Guide {
    fn sample(joint: Pt, f: impl Fn(f32) -> Pt) -> Self {
        let mut curve = std::array::from_fn(|i| f(i as f32 / N as f32));
        if curve[0][0] > curve[N][0] {
            curve.reverse();
        }
        Self { joint, curve }
    }
    pub(super) fn projected(c: &Projection, slot: Slot, joint: Pt) -> Self {
        Self::sample(joint, |u| {
            c.project(match slot.subject {
                4 => {
                    let s = 1.45 * (u - 0.5);
                    structures::track(s, 0.263 + 0.369 * (1. - (s / 0.725).powi(2)), -0.114)
                }
                5 => structures::drum(0., 0.354 * (PI * u).cos(), 0.286 + 0.354 * (PI * u).sin()),
                1 => [0.076, 0.478, 0.073 + 1.08 * u],
                2 => [-0.043, 0.609, 0.12 + 0.553 * u],
                _ => [-0.008, 0.514, -0.031 + 0.87 * u],
            })
        })
    }
    fn join(self, other: Self, u: f32) -> [Pt; N + 1] {
        std::array::from_fn(|i| {
            let t = i as f32 / N as f32;
            let k = ramp(u + 0.8 * u * (1. - u) * (0.5 - t));
            between(self.curve[i], other.curve[i], k)
        })
    }
}

impl Canvas<'_> {
    pub(super) fn match_cut(
        &mut self,
        frame: &Frame,
        from: Guide,
        to: Guide,
        u: f32,
        masks: &[Clearance],
    ) {
        let visibility = ramp(u * 5.) * ramp((1. - u) * 5.);
        if visibility < 0.001 {
            return;
        }
        let d = frame.draft;
        let curve = from.join(to, u);
        let mut graphite = PathBuilder::stroke(px(1.36));
        let mut hatch = PathBuilder::stroke(px(0.78));
        let mut glint = PathBuilder::stroke(px(2.22));
        let mark = |p: &mut PathBuilder, a: Pt, b: Pt| {
            feather(a, b, masks, |i, a, b| {
                if i <= 1 {
                    p.move_to(self.p(a[0], a[1]));
                    p.line_to(self.p(b[0], b[1]));
                }
            })
        };
        let mut prev = curve[0];
        for (i, pair) in curve.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let v = [a[1] - b[1], b[0] - a[0]];
            let n = mul(v, 1. / v[0].hypot(v[1]).max(0.001));
            let t = i as f32 / N as f32;
            let offset = add(b, mul(n, visibility * (4. + 3. * (PI * t).sin())));
            mark(&mut graphite, a, b);
            mark(&mut hatch, prev, offset);
            if i % 2 == 0 {
                mark(
                    &mut hatch,
                    add(a, mul(n, if i % 8 == 0 { -9. } else { -2. })),
                    offset,
                );
            }
            if (t - u).abs() < 0.079 {
                mark(&mut glint, a, b);
            }
            prev = offset;
        }
        self.path(hatch, rgb(d.guide).into(), 0.6 * visibility);
        self.path(graphite, rgb(d.paints.ink).into(), 0.82 * visibility);
        self.path(glint, rgb(d.focus).into(), visibility);
    }

    pub(super) fn chronometer(
        &mut self,
        frame: &Frame,
        center: Pt,
        r: f32,
        g: Gesture,
        alpha: f32,
        pulse: f32,
        beats: u8,
    ) -> Guide {
        let d = frame.draft;
        let bank = frame.eye.angle;
        let flatten = 0.91 + 0.09 * ramp(g.travel);
        let polar = |a: f32, h: f32| {
            let (s, c) = a.sin_cos();
            add(center, rot([s * r * h * flatten, -c * r * h], bank))
        };
        let mut paths = [0.63, 0.97, 1.87, 2.6]
            .map(|w| PathBuilder::stroke(px(w * (r / 270.).clamp(0.78, 1.48))));
        let mut line = |layer: usize, a: Pt, b: Pt| {
            paths[layer].move_to(self.p(a[0], a[1]));
            paths[layer].line_to(self.p(b[0], b[1]));
        };
        let beats = beats as f32;
        let count = g.written * beats;
        let tick = (count.floor() + ramp(count.fract() * 1.65)).min(beats);
        let hand = (tick - beats) * TAU / 12.;
        let arc = |lo: f32, hi: f32, rad: f32, pen: usize, line: &mut dyn FnMut(usize, Pt, Pt)| {
            let n = ((hi - lo).abs() * 33.).ceil() as usize;
            for i in 0..n {
                let at = |k| polar(lo + (hi - lo) * (k as f32) / (n as f32), rad);
                line(pen, at(i), at(i + 1));
            }
        };
        // Turned bezel, graduated outer plate and the dial's cut section.
        for (pen, rad) in [
            (0, 1.155),
            (0, 1.085),
            (1, 1.043),
            (2, 1.),
            (1, 0.984),
            (0, 0.925),
            (0, 0.798),
            (1, 0.758),
            (0, 0.73),
            (0, 0.41),
            (1, 0.118),
            (2, 0.052),
        ] {
            arc(0., TAU, rad, pen, &mut line);
        }
        for n in 0..120 {
            let a = n as f32 * TAU / 120.;
            let (pen, rad) = if n % 10 == 0 {
                (2, 0.791)
            } else if n % 2 == 0 {
                (1, 0.88)
            } else {
                (0, 0.926)
            };
            line(pen, polar(a, rad), polar(a, 0.96));
            if n % 10 == 0 {
                line(1, polar(a + 0.015, rad), polar(a + 0.015, 0.961));
                line(0, polar(a, 0.72), polar(a, 1.244));
            }
            if n % 30 == 0 {
                line(0, polar(a, 0.), polar(a, 1.58));
            }
            if (36..88).contains(&n) {
                line(0, polar(a, 1.005), polar(a - 0.016, 1.043));
            }
        }
        let orbit = TAU * (g.travel * 0.18 - 0.12);
        // A smaller open escapement shares the master hand's phase.
        let pivot = polar(PI, 0.49);
        let tooth =
            |a: f32, h: f32| add(pivot, mul(rot([a.sin() * flatten, -a.cos()], bank), r * h));
        for i in 0..96 {
            let a = i as f32 * TAU / 96. + orbit;
            let b = a + TAU / 96.;
            let rad = |i: i32| if i % 4 < 2 { 0.182 } else { 0.157 };
            line(1, tooth(a, rad(i)), tooth(b, rad(i + 1)));
            line(0, tooth(a, 0.112), tooth(b, 0.112));
            if i % 16 == 0 {
                line(1, pivot, tooth(a, 0.16));
            }
        }
        for (a, h) in [(orbit + 1.32, 0.61), (orbit - 1.87, 0.74)] {
            for side in [-1., 1.] {
                let elbow = polar(a + side * 0.091, 0.23);
                line(2, polar(a, -0.083), elbow);
                line(2, elbow, polar(a, h));
            }
        }
        arc(-beats * TAU / 12., hand, 1.087, 3, &mut line);
        line(3, polar(hand, -0.177), polar(hand, 0.969));
        for (p, (color, k)) in paths.into_iter().zip([
            (d.guide, 0.47),
            (d.paints.ink, 0.63),
            (d.paints.ink, 0.91),
            (d.focus, 0.98),
        ]) {
            self.path(p, rgb(color).into(), k * alpha);
        }
        self.disc(center, r * 0.024, rgb(d.focus).into(), alpha);
        let joint = polar(hand, 0.969);
        self.disc(
            joint,
            r * (0.012 + 0.009 * pulse),
            rgb(d.focus).into(),
            alpha,
        );
        Guide::sample(joint, |t| polar(PI * (t - 0.5), 1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mirrored_guides_connect_at_both_ends_without_a_twist() {
        let a = Guide::sample([0.; 2], |t| [1. - t, 0.]);
        let b = Guide::sample([0.; 2], |t| [t, (PI * t).sin()]);
        assert_eq!(a.join(b, 0.), a.curve);
        assert_eq!(a.join(b, 1.), b.curve);
        assert!(a.join(b, 0.5).windows(2).all(|p| p[1][0] > p[0][0]));
    }
}

use super::*;
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

impl Study {
    pub(super) fn station(&mut self, g: Gesture, pulse: f32) {
        // The clock straddles the corner of the roof, in a plane normal
        // to its diagonal. The counterweight follows the second hand.
        let face = |u: f32, v: f32| {
            let d = u * FRAC_1_SQRT_2;
            [0.159 + d, 0.572 + v, 0.16 - d]
        };
        let dial = |turn: f32, radius: f32| {
            let (s, c) = (turn * TAU).sin_cos();
            face(radius * s, radius * c)
        };
        for sign in [-1., 1.] {
            self.beam(
                3,
                face(0.047 * sign, -0.094),
                face(0.047 * sign, -0.072),
                0.3,
            );
            self.edge(2, face(0.081 * sign, -0.094), face(0.055 * sign, -0.065));
        }
        self.edge(0, face(-0.164, 0.), face(0.164, 0.));
        self.edge(0, face(0., -0.16), face(0., 0.17));
        for i in 0..40 {
            let a = i as f32 / 40.;
            let b = (i + 1) as f32 / 40.;
            self.edge(3, dial(a, 0.088), dial(b, 0.088));
            self.edge(2, dial(a, 0.082), dial(b, 0.082));
        }
        for i in 0..60 {
            let t = i as f32 / 60.;
            let (pen, inner) = if i % 15 == 0 {
                (4, 0.061)
            } else if i % 5 == 0 {
                (3, 0.065)
            } else {
                (1, 0.073)
            };
            self.edge(pen, dial(t, inner), dial(t, 0.078));
        }
        let second = 0.81 + 0.84 * g.travel + 0.16 * g.written;
        let minute = 0.13 + second / 60.;
        self.edge(3, face(0., 0.), dial(0.83 + minute / 12., 0.044));
        self.edge(3, face(0., 0.), dial(minute, 0.059));
        self.edge(4, dial(second, -0.018), dial(second, 0.065 + 0.006 * pulse));

        // Track, sleepers and a suspended contact wire. Each dropper
        // terminates exactly on the parabolic messenger cable.
        for x in [-0.218, -0.326] {
            self.beam(3, [x, 0., -0.28], [x, 0., 2.15], 0.16);
        }
        for i in 0..23 {
            let z = -0.232 + 0.106 * i as f32;
            self.edge(1, [-0.362, 0., z], [-0.18, 0., z]);
        }
        for z in [-0.076, 0.88, 1.836] {
            self.beam(2, [-0.381, 0., z], [-0.381, 0.374, z], 0.12);
            self.edge(2, [-0.381, 0.286, z], [-0.247, 0.286, z]);
            self.edge(2, [-0.381, 0.367, z], [-0.272, 0.286, z]);
            self.edge(2, [-0.381, 0.358, z], [-0.272, 0.358, z]);
            self.edge(2, [-0.272, 0.358, z], [-0.272, 0.286, z]);
        }
        self.edge(3, [-0.272, 0.286, -0.34], [-0.272, 0.286, 2.16]);
        for z in [-0.076, 0.88] {
            let cable = |u: f32| [-0.272, 0.358 - 0.216 * u * (1. - u), z + 0.956 * u];
            for i in 0..8 {
                let u = i as f32 / 8.;
                self.edge(2, cable(u), cable(u + 0.125));
                if i % 2 == 1 {
                    self.edge(1, cable(u), [-0.272, 0.286, cable(u)[2]]);
                }
            }
        }
    }

    pub(super) fn coast(&mut self, g: Gesture, pulse: f32) {
        // Resolve the wake into two travelling wave trains. The short
        // secondary pencil strokes advect with the rolling waterline.
        let time = TAU * (1.3 * g.travel + 0.24 * g.written);
        for i in 0..6 {
            let k = i as f32;
            let wave = |s: f32| {
                let phase = s * 9. - time + k * 1.19;
                let lift = 0.012 * phase.sin() + 0.004 * (phase * 1.74 + k).sin();
                let depth = -0.073 - 0.052 * k + 0.009 * phase.cos();
                [depth + 0.71 * s, lift - 0.014, depth - 0.71 * s]
            };
            for j in 0..22 {
                let s = (j as f32 - 11.) * 0.113 + 0.023 * k;
                self.edge([2, 0, 1, 2, 0, 1][i], wave(s), wave(s + 0.113));
            }
            for j in -2..=2 {
                let s = 0.39 * j as f32 + 0.08 * (time - 0.74 * k).sin();
                let [x, y, z] = wave(s);
                let b = wave(s + 0.075 + 0.025 * pulse);
                self.edge(
                    2,
                    [x - 0.013, y, z - 0.013],
                    [b[0] - 0.013, b[1], b[2] - 0.013],
                );
            }
        }

        // Sweep a horizontal sector around the lens in the glazed lantern.
        let bearing = 2.32 - 2.97 * ramp(g.travel);
        let ray = |a: f32, r: f32| {
            let (s, c) = (bearing + a).sin_cos();
            [0.184 + r * c, 0.659, 0.342 + r * s]
        };
        let radius = 1.43 + 0.21 * g.written + 0.05 * pulse;
        for i in -4..=4 {
            let a = i as f32 * 0.048;
            let pen = if i == 0 {
                4
            } else if i == -4 || i == 4 {
                2
            } else {
                0
            };
            self.edge(pen, ray(a, 0.), ray(a, radius));
            if i < 4 {
                for r in [0.38, radius] {
                    self.edge(1, ray(a, r), ray(a + 0.048, r));
                }
            }
        }

        // A narrow V formation banks past the lantern. Wings rotate about
        // each shoulder and relax out of phase with the lead bird.
        for (j, offset) in [0., 0.17, -0.127].into_iter().enumerate() {
            let k = j as f32;
            let x = 1.18 - 0.93 * g.travel + 0.071 * k + 0.732 * offset;
            let z = 0.824 - g.travel + 0.076 * k - 0.681 * offset;
            let y = 0.55 + 0.041 * (time * 0.6 + k).sin() - 0.043 * k;
            let flap = 0.21 + 0.65 * (time * 2. + k).sin();
            for side in [-1., 1.] {
                let wing =
                    |d: f32, lift: f32| [x + 0.732 * side * d, y + lift, z - 0.681 * side * d];
                let elbow = wing(0.039 * flap.cos(), 0.039 * flap.sin());
                self.edge(3, [x, y, z], elbow);
                self.edge(
                    2,
                    elbow,
                    wing(0.074 * flap.cos(), 0.061 * flap.sin() - 0.013),
                );
            }
        }
    }

    pub(super) fn city(&mut self, g: Gesture, pulse: f32) {
        // A cut through the more distant roofs, behind the lattice tower.
        for (i, y) in [0.46, 0.67, 0.58, 0.91, 0.72, 0.82, 0.64, 0.75, 0.39]
            .into_iter()
            .enumerate()
        {
            let u = i as f32 * 0.46 - 1.84;
            let p = |s: f32, h: f32| [1.57 + u + s, h, 1.74 - u];
            self.edge(0, p(0., 0.), p(0., y + 0.055));
            self.edge(2, p(0., y), p(0.35, y));
            self.edge(0, p(0.35, y), p(0.35, 0.));
            self.edge(0, p(0., y), [1.57 + u, y, 2.05 - u]);
            for j in 1..4 {
                let h = y - j as f32 * 0.05;
                self.edge(1, p(0., h), p(0.35, h));
            }
        }
        // Fixed tower. Above the slewing ring, the two chords, triangular
        // web and back stays share one rotating local coordinate frame.
        let tower = |x: f32, h: f32, z: f32| [0.908 + x, h, 0.79 + z];
        let r = 0.043;
        for x in [-r, r] {
            for z in [-r, r] {
                self.beam(2, tower(x, 0., z), tower(x, 0.78, z), 0.052);
            }
        }
        for i in 0..9 {
            let a = 0.78 * i as f32 / 9.;
            let b = 0.78 * (i + 1) as f32 / 9.;
            let lean = if i % 2 == 0 { r } else { -r };
            self.edge(2, tower(-r, b, -r), tower(r, b, -r));
            self.edge(2, tower(-r, b, -r), tower(-r, b, r));
            self.edge(2, tower(lean, a, -r), tower(-lean, b, -r));
            self.edge(1, tower(-r, a, lean), tower(-r, b, -lean));
        }
        let (s, c) = (0.48 + 0.79 * ramp(g.travel)).sin_cos();
        let jib = |d: f32, h: f32| tower(-d * c, h, d * s);
        self.beam(3, jib(-0.352, 0.78), jib(1.232, 0.78), 0.09);
        self.beam(2, jib(-0.352, 0.847), jib(1.232, 0.847), 0.09);
        for i in 0..18 {
            let a = (i as f32 - 4.) * 0.088;
            self.edge(2, jib(a, 0.78), jib(a + 0.044, 0.847));
            self.edge(2, jib(a + 0.044, 0.847), jib(a + 0.088, 0.78));
        }
        for d in [-0.352, -0.045, 0.045, 0.532, 1.052] {
            self.edge(2, jib(0., 1.004), jib(d, 0.847));
        }
        for i in 0..10 {
            let d = -0.35 + 0.012 * i as f32;
            self.edge(3, jib(d, 0.78), jib(d, 0.716));
        }
        // As the trolley advances, hoist a suspended beam on a two-leg sling.
        let track = 0.72 + 0.414 * ramp(g.written);
        let h = 0.33 + 0.262 * ramp(g.travel) + 0.007 * pulse;
        for sign in [-1., 1.] {
            self.edge(2, jib(track + sign * 0.014, 0.78), jib(track, h + 0.091));
            self.edge(2, jib(track, h + 0.091), jib(track + sign * 0.117, h));
            self.edge(
                3,
                jib(track + sign * 0.193, h),
                jib(track + sign * 0.193, h - 0.03),
            );
        }
        self.edge(4, jib(track - 0.193, h), jib(track + 0.193, h));
        self.edge(
            2,
            jib(track - 0.193, h - 0.03),
            jib(track + 0.193, h - 0.03),
        );
        for i in 0..10 {
            let d = track + (i as f32 - 5.) * 0.0386;
            self.edge(1, jib(d, h - 0.03), jib(d + 0.0386, h));
        }
    }
}

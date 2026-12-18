use super::*;

// The rolling stock and overhead gear share the bridge alignment exactly.
pub(super) fn track(s: f32, h: f32, d: f32) -> Site {
    [0.58 + 0.89 * s + 0.456 * d, h, 0.454 - 0.456 * s + 0.89 * d]
}

pub(super) fn drum(a: f32, r: f32, h: f32) -> Site {
    let (s, c) = a.sin_cos();
    [
        0.43 + r * (0.6 * s - 0.8 * c),
        h,
        0.37 - r * (0.8 * s + 0.6 * c),
    ]
}

pub(super) fn train_nose(g: Gesture) -> f32 {
    0.31 - 1.115 * (0.857 * g.travel + 0.143 * g.written)
}

impl Study {
    pub(super) fn railway(&mut self, g: Gesture, pulse: f32) {
        use std::f32::consts::TAU;
        // Two spans of messenger wire hang from cantilevers beyond the ribs.
        // The droppers keep the lower wire level for the pantograph shoe.
        let contact = 0.447;
        let posts = [-0.81, 0.036, 1.045];
        for s in posts {
            self.beam(3, track(s, 0.221, 0.145), track(s, 0.503, 0.145), 0.074);
            self.edge(2, track(s, 0.475, 0.145), track(s, 0.475, -0.024));
            self.edge(2, track(s, 0.493, 0.145), track(s, 0.475, 0.024));
            self.edge(2, track(s, 0.475, 0.), track(s, contact, 0.));
        }
        for ends in posts.windows(2) {
            let location = |u: f32| ends[0] + (ends[1] - ends[0]) * u;
            let cable = |u: f32| track(location(u), 0.475 - 0.071 * u * (1. - u), 0.);
            self.edge(3, track(ends[0], contact, 0.), track(ends[1], contact, 0.));
            for i in 0..8 {
                let u = i as f32 / 8.;
                self.edge(2, cable(u), cable(u + 0.125));
                if i > 0 {
                    self.edge(1, cable(u), track(location(u), contact, 0.));
                }
            }
        }

        // Approach from the distant abutment. Only the suspended body lifts
        // with the beat; the tyres and the collector stay on their rails.
        let nose = train_nose(g);
        let lift = 0.0024 * pulse;
        let p = |s: f32, h: f32, d: f32| track(nose + s, h + lift, d);
        for j in 0..2 {
            let rear = j == 1;
            let a = j as f32 * 0.371;
            let end = a + 0.352;
            let front = a + if rear { 0. } else { 0.043 };
            for d in [-0.076, 0.076] {
                self.edge(3, p(a, 0.308, d), p(end, 0.308, d));
                self.edge(3, p(front, 0.401, d), p(end, 0.401, d));
                self.edge(2, p(end, 0.308, d), p(end, 0.401, d));
                self.edge(3, p(a, 0.308, d), p(a, 0.339, d));
                self.edge(3, p(a, 0.339, d), p(front, 0.401, d));
                self.edge(2, p(front, 0.401, d), p(front, 0.409, d * 0.78));
                self.edge(2, p(front, 0.409, d * 0.78), p(end, 0.409, d * 0.78));
            }
            self.edge(3, p(front, 0.409, -0.059), p(front, 0.409, 0.059));
            self.edge(2, p(end, 0.409, -0.059), p(end, 0.409, 0.059));
            self.edge(4, p(a, 0.331, -0.076), p(end, 0.331, -0.076));
            let side = |s, h| p(a + s, h, -0.076);
            for s in [0.114, 0.17, 0.226, 0.282] {
                self.edge(3, side(s, 0.35), side(s + 0.042, 0.35));
                self.edge(3, side(s, 0.386), side(s + 0.042, 0.386));
                self.edge(2, side(s, 0.386), side(s, 0.35));
                self.edge(2, side(s + 0.042, 0.35), side(s + 0.042, 0.386));
                self.edge(1, side(s + 0.01, 0.35), side(s + 0.028, 0.386));
            }
            // Reflected strokes follow the glazing. Keep a clear central
            // aperture in each pane and taper at the return of the mullion.
            for window in [0.114, 0.17, 0.226, 0.282] {
                for k in 0..5 {
                    let u = window + 0.002 + k as f32 * 0.003;
                    self.edge(1, side(u, 0.351), side(u + 0.014, 0.383));
                }
                self.edge(2, side(window + 0.004, 0.383), side(window + 0.042, 0.383));
            }
            for h in [0.312, 0.316, 0.325, 0.393] {
                self.edge(2, side(0.046, h), side(0.349, h));
            }
            for k in 0..20 {
                let s = 0.041 + k as f32 * 0.015;
                self.edge(1, side(s, 0.401), p(a + s + 0.005, 0.409, -0.059));
            }
            for s in [0.048, 0.071, 0.094] {
                self.edge(2, side(s, 0.309), side(s, 0.39));
            }
            self.edge(3, side(0.048, 0.39), side(0.094, 0.39));
            self.edge(2, side(0.048, 0.348), side(0.094, 0.348));
            self.edge(2, side(0.044, 0.301), side(0.31, 0.301));
            for axle in [a + 0.067, a + 0.285] {
                let wheel = |angle: f32| {
                    let (s, c) = angle.sin_cos();
                    track(nose + axle + 0.017 * c, 0.295 + 0.017 * s, -0.054)
                };
                for i in 0..8 {
                    let angle = i as f32 * TAU / 8.;
                    self.edge(3, wheel(angle), wheel(angle + TAU / 8.));
                }
                let rotation = (0.31 - nose) / 0.017;
                self.edge(2, wheel(rotation), wheel(rotation + TAU * 0.5));
            }
        }
        // Split windscreen, pilot lights and flexible gangway.
        for h in [0.308, 0.341, 0.388] {
            let s = (h - 0.339f32).max(0.) * 0.043 / 0.062;
            self.edge(3, p(s, h, -0.076), p(s, h, 0.076));
        }
        for d in [-0.062, 0., 0.062] {
            self.edge(2, p(0.001, 0.341, d), p(0.034, 0.388, d));
        }
        for d in [-0.048, 0.048] {
            self.edge(4, p(0., 0.326, d - 0.011), p(0., 0.326, d + 0.011));
        }
        for h in [0.32, 0.389] {
            self.edge(2, p(0.352, h, -0.062), p(0.371, h, -0.062));
        }
        let shoe = track(nose + 0.259, contact, 0.);
        let elbow = p(0.298, 0.427, 0.);
        self.edge(3, p(0.25, 0.409, 0.), elbow);
        self.edge(3, elbow, shoe);
        self.edge(
            3,
            track(nose + 0.259, contact, -0.04),
            track(nose + 0.259, contact, 0.04),
        );
    }

    pub(super) fn armillary(&mut self, g: Gesture, pulse: f32) {
        use std::f32::consts::{PI, TAU};
        // An altitude circle turns about the spring of the dome. Both
        // graduated arcs share a spindle and the telescope's pivot height.
        let h = 0.286;
        let azimuth = 1.035 + 0.56 * (g.travel - 0.5);
        let dial = |a: f32, r: f32| drum(azimuth, r * a.cos(), h + r * a.sin());
        for i in 0..=36 {
            let a = i as f32 * PI / 36.;
            let major = i % 6 == 0;
            if i < 36 {
                for (r, pen) in [(0.429, 2), (0.462, 3)] {
                    self.edge(pen, dial(a, r), dial(a + PI / 36., r));
                }
            }
            self.edge(
                if major { 3 } else { 2 },
                dial(a, 0.462),
                dial(
                    a,
                    if major {
                        0.421
                    } else if i % 3 == 0 {
                        0.44
                    } else {
                        0.451
                    },
                ),
            );
            if major {
                self.edge(0, dial(a, 0.345), dial(a, 0.513));
            }
        }
        let index = 0.16 + (PI - 0.32) * (0.31 * g.travel + 0.69 * g.written);
        self.edge(0, dial(index, -0.205), dial(index, 0.586));
        self.edge(4, dial(index, 0.341), dial(index, 0.475));
        for side in [-1., 1.] {
            self.edge(3, dial(index + side * 0.036, 0.424), dial(index, 0.478));
            self.edge(
                2,
                dial(index + side * 0.036, 0.424),
                dial(index + side * 0.051, 0.371),
            );
        }
        // The inclined ring precesses independently of the altitude scale.
        // Its moving bead and plumb line are sampled at precisely the same
        // phase, even when the player seeks back into the phrase.
        let tilt = 0.30 + 0.173 * (g.travel * PI).sin();
        let (s, c) = tilt.sin_cos();
        let node = 0.73 * (g.written - 0.5);
        let orbit = |a: f32| {
            let (v, u) = a.sin_cos();
            let (x, z) = (u, c * v);
            drum(node + z.atan2(x), 0.527 * x.hypot(z), h + 0.527 * s * v)
        };
        for i in 0..44 {
            let a = i as f32 * TAU / 44.;
            self.edge(if i < 22 { 2 } else { 0 }, orbit(a), orbit(a + TAU / 44.));
        }
        let anomaly = TAU * (0.037 + 0.83 * g.travel + 0.11 * g.written);
        let [x, y, z] = orbit(anomaly);
        self.edge(0, [x, y, z], [x, 0., z]);
        self.edge(0, [x, y, z], drum(0., 0., h));
        let sphere = |a: f32, r: f32| {
            let (v, u) = a.sin_cos();
            [x + 0.6 * r * u, y + r * v, z - 0.8 * r * u]
        };
        for i in 0..16 {
            let a = i as f32 * TAU / 16.;
            for (r, pen) in [(0.021, 4), (0.031 + 0.008 * pulse, 2)] {
                self.edge(pen, sphere(a, r), sphere(a + TAU / 16., r));
            }
        }
        for i in -3..=3 {
            let dy = i as f32 * 0.005;
            let dx = (0.021f32.powi(2) - dy * dy).sqrt();
            self.edge(
                1,
                [x - 0.6 * dx, y + dy, z + 0.8 * dx],
                [x + 0.6 * dx, y + dy, z - 0.8 * dx],
            );
        }
    }

    pub(super) fn viaduct(&mut self) {
        // Work in chainage, height and offset from the track centre. The
        // shallow skew keeps both portals visible as the camera moves.
        let p = track;
        let span = 0.725;
        let station = |i: i32| span * (i as f32 / 8. - 1.);
        for end in [-span, span] {
            // Masonry cutwaters, bearing pads and a thin cap at each spring.
            for (h, half, depth) in [
                (0., 0.069, 0.18),
                (0.036, 0.069, 0.18),
                (0.036, 0.05, 0.154),
                (0.172, 0.042, 0.146),
                (0.172, 0.064, 0.175),
                (0.203, 0.064, 0.175),
            ] {
                self.edge(3, p(end - half, h, -depth), p(end + half, h, -depth));
                self.edge(2, p(end - half, h, -depth), p(end - half, h, depth));
                self.edge(0, p(end + half, h, -depth), p(end + half, h, depth));
            }
            for side in [-1., 1.] {
                self.edge(
                    3,
                    p(end + side * 0.05, 0.036, -0.154),
                    p(end + side * 0.042, 0.172, -0.146),
                );
                self.edge(
                    2,
                    p(end + side * 0.064, 0.172, -0.175),
                    p(end + side * 0.064, 0.203, -0.175),
                );
                self.edge(
                    3,
                    p(end + side * 0.069, 0., -0.18),
                    p(end + side * 0.069, 0.036, -0.18),
                );
            }
            self.beam(
                3,
                p(end - 0.05, 0.036, 0.154),
                p(end - 0.042, 0.172, 0.146),
                0.28,
            );
            for i in 0..15 {
                let d = -0.143 + i as f32 * 0.019;
                self.edge(1, p(end - 0.042, 0.172, d), p(end - 0.05, 0.036, d + 0.016));
            }
            for i in 0..7 {
                let y = 0.17 - i as f32 * 0.009;
                self.edge(
                    1,
                    p(end - 0.043, y, -0.15),
                    p(end + 0.043, y + 0.005, -0.15),
                );
            }
        }
        // A pair of parallel bowstrings. The inner chord has a smaller rise,
        // so each web tapers into the bearing instead of terminating in air.
        let rib = |i, outer: bool, d| {
            let s = station(i);
            let lift = 1. - (s / span).powi(2);
            p(s, 0.263 + lift * if outer { 0.369 } else { 0.317 }, d)
        };
        for d in [0.127, -0.127] {
            let near = d < 0.;
            for (h, pen) in [(0.203, 3), (0.216, 2), (0.253, 3), (0.263, 2), (0.308, 2)] {
                self.beam(
                    if near { pen } else { 2 },
                    p(-0.815, h, d),
                    p(1.06, h, d),
                    0.13,
                );
            }
            for i in 0..16 {
                let s = station(i);
                let end = station(i + 1);
                let strong = if near { 3 } else { 2 };
                if near && (1..15).contains(&i) {
                    // Fan the hatch along the inside of the curved beam.
                    let band = |t: f32, v: f32| {
                        let point = |outer| {
                            let a = rib(i, outer, d);
                            let b = rib(i + 1, outer, d);
                            std::array::from_fn::<_, 3, _>(|k| a[k] + (b[k] - a[k]) * t)
                        };
                        let a = point(false);
                        let b = point(true);
                        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * v)
                    };
                    for k in 0..9 {
                        let t = k as f32 * 0.093;
                        self.edge(1, band(t, 0.), band(t + 0.123, 0.36 - 0.19 * t));
                    }
                    self.edge(2, band(0., 0.075), band(1., 0.075));
                }
                self.edge(strong, rib(i, true, d), rib(i + 1, true, d));
                self.edge(strong, rib(i, false, d), rib(i + 1, false, d));
                self.edge(2, rib(i, i % 2 == 0, d), rib(i + 1, i % 2 != 0, d));
                if i > 0 {
                    self.edge(2, p(s, 0.26, d), rib(i, true, d));
                    self.edge(1, rib(i, false, d), p(s + 0.006, 0.263, d));
                }
                self.edge(strong, p(s, 0.204, d), p(s, 0.308, d));
                if near {
                    self.edge(2, p(s, 0.216, d), p(end, 0.253, d));
                    self.edge(1, p(s, 0.253, d), p(end, 0.216, d));
                    self.edge(1, p(s, 0.253, d), p(s + 0.015, 0.216, d));
                }
            }
        }
        for i in 3..=13 {
            self.edge(2, rib(i, true, -0.127), rib(i, true, 0.127));
            if i < 13 {
                self.edge(2, rib(i, true, -0.127), rib(i + 1, true, 0.127));
                self.edge(0, rib(i, true, 0.127), rib(i + 1, true, -0.127));
            }
        }
        for i in 0..45 {
            let s = -0.807 + i as f32 * 0.042;
            self.edge(1, p(s, 0.265, -0.088), p(s, 0.265, 0.088));
        }
        for d in [-0.054, 0.054] {
            self.edge(4, p(-0.84, 0.274, d), p(1.09, 0.274, d));
            self.edge(2, p(-0.84, 0.278, d), p(1.09, 0.278, d));
        }
        // Receding approach and interrupted pencil reflections at the piers.
        for h in [0.203, 0.254, 0.309] {
            self.edge(2, p(1.06, h, -0.127), p(1.68, h, -0.127));
        }
        for i in 0..11 {
            let s = station(i + 10);
            self.edge(0, p(s, 0., -0.3), p(s, 0., 0.91));
            self.edge(1, p(s, 0.204, -0.127), p(s, 0.214, 0.127));
        }
        for i in 0..18 {
            let s = if i % 2 == 0 { span } else { -span };
            let d = 0.4 - (i * 7 % 18) as f32 * 0.037;
            let a = (i * 5 % 17) as f32 * 0.019;
            self.edge(1, p(s - a, 0., d), p(s + 0.183 - a, 0., d));
        }
        self.edge(0, p(-0.804, 0.632, 0.), p(1.21, 0.632, 0.));
        self.edge(0, p(0., 0., 0.), p(0., 0.73, 0.));
    }

    pub(super) fn observatory(&mut self) {
        // Cylindrical coordinates about the polar axis. Start the meridian
        // facing the observer and sweep towards the open shutter on the right.
        let p = drum;
        let azimuth = 1.035;
        let spring = 0.286;
        let radius = 0.354;
        let angle = |i: i32| i as f32 * 0.2;
        for (h, r, pen) in [
            (0., 0.415, 3),
            (0.034, 0.415, 2),
            (0.042, 0.36, 2),
            (0.175, 0.356, 2),
            (0.195, 0.356, 3),
            (0.207, 0.401, 3),
            (0.215, 0.401, 2),
            (0.26, 0.36, 2),
            (0.273, 0.37, 3),
            (spring, 0.37, 3),
        ] {
            for i in -8..8 {
                self.edge(pen, p(angle(i), r, h), p(angle(i + 1), r, h));
            }
        }
        // Drum with inset window bays, lantern gallery and parapet.
        for i in -8..=8 {
            let a = angle(i);
            self.edge(3, p(a, 0.36, 0.042), p(a, 0.356, 0.195));
            self.edge(2, p(a + 0.021, 0.36, 0.042), p(a + 0.021, 0.356, 0.195));
            self.edge(2, p(a, 0.415, 0.), p(a, 0.415, 0.034));
            self.edge(2, p(a, 0.40, 0.215), p(a, 0.40, 0.264));
            if i == 8 {
                continue;
            }
            self.edge(2, p(a, 0.4, 0.264), p(a + 0.2, 0.4, 0.264));
            if i % 2 == 0 {
                self.edge(2, p(a, 0.36, 0.085), p(a + 0.2, 0.36, 0.085));
                for k in 1..=5 {
                    let u = a + k as f32 * 0.03;
                    self.edge(1, p(u, 0.356, 0.175), p(u + 0.019, 0.36, 0.085));
                }
            }
        }
        let shell = |a: f32, e: f32| p(a, radius * e.cos(), spring + radius * e.sin());
        // Copper seams are partial parallels. Follow the curvature with
        // short diagonal marks under the cornice and along the lit ribs.
        for i in -8..8 {
            let a = angle(i);
            for k in 0..8 {
                let u = a + k as f32 * 0.025;
                self.edge(
                    1,
                    p(u, 0.357, 0.193),
                    p(u + 0.026, 0.356, 0.156 + 0.017 * (k as f32 / 8.)),
                );
                if i % 2 == 0 {
                    self.edge(1, p(u, 0.397, 0.207), p(u + 0.03, 0.373, 0.199));
                }
            }
        }
        for a in [-1.37f32, -1.05, -0.68, -0.29, 0.10, 0.46] {
            for k in 0..10 {
                let e = 0.026 + k as f32 * 0.068;
                self.edge(
                    1,
                    shell(a, e),
                    shell(a + 0.116 - 0.007 * k as f32, e + 0.053),
                );
            }
        }
        // Intersect the spherical cap with two parallel shutter planes.
        let slot = 0.078;
        let gap = |e: f32| (slot / (radius * e.cos())).min(1.).asin();
        for a in [
            -1.62f32, -1.37, -1.05, -0.68, -0.29, 0.10, 0.46, 0.73, 1.354, 1.58,
        ] {
            let width = radius * (a - azimuth).abs().min(std::f32::consts::FRAC_PI_2).sin();
            let step = (slot / width).acos() / 10.;
            for i in 0..10 {
                let e = step * i as f32;
                self.edge(
                    if i % 3 == 0 || a < -1.6 { 3 } else { 2 },
                    shell(a, e),
                    shell(a, e + step),
                );
            }
        }
        for e in [0.055, 0.35, 0.7, 1.05] {
            for (a, b, n) in [(-1.65, azimuth - gap(e), 12), (azimuth + gap(e), 1.62, 3)] {
                let step = (b - a) / n as f32;
                for i in 0..n {
                    let u = a + i as f32 * step;
                    self.edge(2, shell(u, e), shell(u + step, e));
                }
            }
        }
        let axis = |l: f32, transverse: f32, h: f32| {
            let [x, y, z] = p(azimuth, l, h);
            let [u, _, v] = p(azimuth + std::f32::consts::FRAC_PI_2, transverse, 0.);
            [x + u - 0.43, y, z + v - 0.37]
        };
        for side in [-1., 1.] {
            for (d, pen) in [(slot, 3), (slot + 0.014, 2)] {
                let r = (radius * radius - d * d).sqrt();
                let lip = |i: i32| {
                    let e = i as f32 * std::f32::consts::FRAC_PI_2 / 12.;
                    axis(r * e.cos(), side * d, spring + r * e.sin())
                };
                for i in 0..12 {
                    self.edge(pen, lip(i), lip(i + 1));
                }
            }
        }
        // Coaxial telescope barrel, reinforcing collar and objective rim.
        let (s, c) = 0.546f32.sin_cos();
        let tube = |l: f32, r: f32, i: i32| {
            let (u, v) = (i as f32 * std::f32::consts::TAU / 12.).sin_cos();
            axis(l * c - r * v * s, r * u, spring + l * s + r * v * c)
        };
        for (l, r, pen) in [
            (0.357, 0.054, 2),
            (0.556, 0.061, 3),
            (0.59, 0.061, 4),
            (0.59, 0.048, 2),
        ] {
            for i in 0..12 {
                self.edge(pen, tube(l, r, i), tube(l, r, i + 1));
            }
        }
        for i in 0..12 {
            self.edge(
                if i % 6 == 0 { 3 } else { 1 },
                tube(0.305, 0.054, i),
                tube(0.556, 0.054, i),
            );
            self.edge(2, tube(0.556, 0.061, i), tube(0.59, 0.061, i));
        }
        self.beam(
            0,
            axis(0., 0., spring),
            axis(0.72 * c, 0., spring + 0.72 * s),
            0.18,
        );
        self.edge(0, p(0., 0., 0.), p(0., 0., 0.728));
        for i in -4..=4 {
            let a = i as f32 * 0.38;
            self.edge(0, p(a, 0.19, 0.), p(a, 0.651, 0.));
            self.edge(0, p(a, 0.26, spring), p(a, 0.53, spring));
        }
    }
}

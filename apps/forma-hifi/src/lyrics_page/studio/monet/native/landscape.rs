//! A continuous field of view from the distant cypresses to the footpath.
//! Camera moves use the chapter clock. Wind and wings use physical seconds.
use super::super::{Take, smooth};
use super::models::{Lens, Point, Scene, mix, offset, rot, tint};
use super::{Garden, Vertex};

#[derive(Clone, Copy)]
struct Crop {
    uv: [f32; 4],
    aspect: f32,
}

impl Crop {
    fn new(aspect: f32, zoom: f32, anchor: Point) -> Self {
        let image = 1672. / 941.;
        let w = (aspect / image).min(1.) / zoom;
        let h = (image / aspect).min(1.) / zoom;
        Self {
            uv: [(1. - w) * anchor[0], (1. - h) * anchor[1], w, h],
            aspect,
        }
    }

    fn screen(self, u: f32, v: f32) -> Point {
        [
            (u - self.uv[0]) / self.uv[2] * self.aspect,
            (v - self.uv[1]) / self.uv[3],
        ]
    }
}

impl Scene<'_> {
    fn air(&self, x: f32, phase: f32) -> f32 {
        let t = self.g.clock;
        let p = self.g.variation(3) * 5.7;
        0.56 * (1.86 * t - 2.38 * x + p).sin()
            + 0.28 * (3.04 * t - 5.72 * x + p).sin()
            + 0.16 * (5.6 * t + phase).sin()
    }

    fn swallows(&mut self, crop: Crop, at: f32, opacity: f32, close: bool) {
        let n = if close { 3 } else { 2 };
        for i in 0..n {
            let id = i as f32;
            let phase = self.g.variation(400 + i) * 6.;
            let t = self.g.clock;
            let u = if close {
                0.93 - 0.035 * at
            } else {
                0.20 + 0.043 * at
            };
            let v = if close {
                0.172 - 0.058 * (at * 0.39).sin()
            } else {
                0.274 - 0.016 * at
            };
            let p = crop.screen(
                u + (id - 1.) * 0.061,
                v + 0.027 * (phase + t * 0.54).sin() - id * 0.021,
            );
            let span = (if close { 0.0152 } else { 0.0096 }) * (1. + 0.27 * phase.cos());
            let bank = 0.39 * (t * 1.41 + phase).sin() - 0.15;
            let wing = (t * 24. + phase * 4.).sin() * smooth(0., 0.6, (t * 1.5 + phase).sin());
            let ink = tint(0x28253b, opacity * 0.91);
            let local = |x: f32, y: f32| offset(p, rot([span * x, span * y], bank));
            for side in [-1., 1.] {
                let wrist = local(0.49 * side, -0.42 - 0.31 * wing);
                let tip = local(side, -0.24 - 0.69 * wing);
                self.triangle([p, local(0.06 * side, 0.17), wrist], ink);
                self.triangle([local(0.21 * side, -0.052), wrist, tip], ink);
                self.triangle([p, local(0., 0.14), local(side * 0.24, 0.32)], ink);
            }
        }
    }

    fn stems(&mut self, n: u64, size: f32, opacity: f32, advance: f32, tall: bool) {
        if opacity < 0.005 {
            return;
        }
        let garden = self.g;
        for i in 0..n {
            let r = |j: u64| garden.variation(85 + 11 * i + j);
            let depth = r(0);
            let height = size * (0.22 + 0.87 * depth);
            let phase = r(1) * std::f32::consts::TAU;
            let x = (-0.35 + 1.57 * r(2)) * self.aspect - advance * (depth + 0.31);
            let y = 1.032 + (r(3) - 0.3) * 0.118;
            let sway = self.air(x, phase);
            let tip = [
                x + height * (0.24 + 0.24 * r(4) + 0.16 * sway),
                y - height * (0.94 - 0.049 * sway),
            ];
            if tip[0] < -height * 0.4 || x > self.aspect + 0.07 {
                continue;
            }
            let stem = [x + 0.155 * height, y - height * 0.72];
            let w = (0.0009 + 0.0039 * depth) * if tall { 1.32 } else { 0.63 };
            let sun = r(5) > 0.47;
            let pigment = if sun {
                [0xedce88, 0xfbecc0, 0xffdb89]
            } else {
                [0x212339, 0x465044, 0x3e444b]
            };
            let op = opacity * (0.28 + 0.53 * r(6));
            self.stroke([[x, y], stem, tip], [w, w * 0.25], tint(pigment[0], op), 7);
            if r(7) < 0.45 {
                let length = height * (0.15 + 0.154 * r(8));
                let angle = -0.42 + 0.47 * sway;
                let grain = |k: f32, l: f32| {
                    offset(tip, rot([length * k, length * (l + 0.49 * k * k)], angle))
                };
                self.stroke(
                    [tip, grain(0.51, -0.15), grain(1.04, 0.)],
                    [w * 0.73, 0.00034],
                    tint(pigment[1], op),
                    5,
                );
                for j in 0..7 {
                    let k = j as f32 * 0.131;
                    let l = if j % 2 == 0 { 0.047 } else { -0.061 };
                    self.stroke(
                        [grain(k, 0.), grain(k + 0.13, l), grain(k + 0.246, l * 1.27)],
                        [w * 1.67, w * 0.14],
                        tint(pigment[1 + j % 2], op),
                        3,
                    );
                }
            }
        }
    }

    fn dust(&mut self, opacity: f32) {
        let t = self.g.clock;
        let garden = self.g;
        for i in 0u64..47 {
            let r = |j: u64| garden.variation(1024 + 7 * i + j);
            let depth = r(0);
            let x = ((r(1) + t * (0.026 + 0.036 * depth)).fract() * 1.2 - 0.1) * self.aspect;
            let y = 0.18 + 0.89 * r(2) + 0.06 * (t * 1.18 + r(3) * 6.).sin();
            let size = 0.0018 + 0.0043 * depth;
            let op = opacity * smooth(-0.12, 0.85, (t * 2. + 35. * r(4)).sin());
            if op > 0.01 {
                self.soft(
                    [x, y],
                    [1.57 * size, 0.74 * size],
                    -0.56,
                    tint(0xffeda8, op * 0.86),
                );
            }
        }
    }

    fn distant(&mut self, alpha: f32) {
        let t = self.g.t;
        let progress = smooth(-2., 9.5, t);
        let down = smooth(4.79, 7.23, t);
        let zoom = 1.009
            + 0.064 * progress
            + 0.248 * down
            + 0.043 * self.g.variation(31) * (1. - progress);
        let crop = Crop::new(
            self.aspect,
            zoom,
            [0.142 + progress * 0.102, 0.656 + 0.34 * down],
        );
        self.plate(0, crop.uv, 2.36 * down, [1., 1., 1., alpha]);
        let wind = self.air(0.33, 1.);
        let height = (0.086 + 0.023 * self.g.variation(35)) * zoom;
        let mut pin = crop.screen(
            0.196 + 0.052 * self.g.variation(38) + progress * 0.023,
            0.814,
        );
        pin[1] -= height * 0.963;
        pin[0] += height * 0.062;
        let sunshade = Lens {
            center: pin,
            radius: height * 0.281,
            pitch: 1.1,
            roll: -0.23 + 0.08 * wind,
            spin: 0.04 * wind,
        };
        self.walker(sunshade, 1., alpha, 1. + down * 2., true);
        self.swallows(crop, t, alpha * (1. - down), false);
        self.stems(
            72,
            0.164 + down * 0.36,
            0.81 * alpha,
            0.056 * progress + 0.13 * down,
            false,
        );
        for i in 0..14 {
            let u = self.g.variation(45 + i);
            let d = self.g.variation(29 + i);
            let air = self.air(u, d * 8.);
            let y = 0.84 + 0.206 * d;
            let [x, y] = crop.screen(u, y);
            let pin = [
                x + 0.011 * d * air - 0.037 * progress * d,
                y - down * 0.061 * d,
            ];
            let lens = Lens {
                center: pin,
                radius: (0.007 + 0.017 * d) * zoom,
                pitch: 0.97 + 0.22 * air,
                roll: -0.33 + 0.31 * air,
                spin: i as f32,
            };
            self.flower(lens, alpha * 0.90, 1.85, air, 0.78);
        }
    }
    /// On a quieter verse we track the empty lane. A solitary parasol crosses
    /// a shaft of light and grows smaller. No second flower-to-parasol cut.
    fn grove(&mut self, opacity: f32) {
        let t = self.g.t;
        let travel = smooth(5., 29., t);
        let shade = smooth(5., 12., t) * (1. - smooth(18., 27., t));
        let crop = Crop::new(
            self.aspect,
            1.29 - 0.253 * travel,
            [0.1 + 0.79 * travel, 0.21 + 0.58 * shade],
        );
        self.plate(2, crop.uv, 0.4 * (1. - travel), [0.996, 0.99, 1., opacity]);
        self.swallows(crop, t - 16., opacity, true);
        let walk = smooth(7., 24., t);
        let alpha = opacity * smooth(6.9, 9.6, t) * (1. - smooth(18., 22., t));
        if alpha > 0.001 {
            let [x, y] = crop.screen(0.755 - 0.132 * walk, 0.74 - 0.266 * walk);
            let h = (0.335 - 0.252 * walk) * self.aspect.min(1.2) / 1.2;
            let sway = self.air(0.6, 2.);
            let lens = Lens {
                center: [
                    x.clamp(0.56 * self.aspect, 0.847 * self.aspect),
                    y - 0.985 * h,
                ],
                radius: h * 0.281,
                pitch: 0.973 + 0.047 * sway,
                roll: -0.18 + 0.11 * sway,
                spin: 0.042 * sway,
            };
            self.walker(lens, 1., alpha, 0.34, false);
        }
        self.stems(75, 0.32 - 0.17 * travel, opacity, 0.30 * travel, false);
        self.dust(opacity * 0.95);
        self.soft(
            [self.aspect * (0.79 - 0.28 * travel), 0.21],
            [0.64, 0.54],
            -0.34,
            tint(0xffce79, 0.203 * shade),
        );
    }

    /// A rack focus follows three flowers in depth. They all share the wind
    /// field but their different stem lengths produce distinct responses.
    fn poppies(&mut self, opacity: f32) {
        let t = self.g.t;
        let drift = smooth(5., 24., t);
        let pull = smooth(11., 15., t);
        let second = smooth(15.8, 20.8, t);
        let up = smooth(21.12, 23.08, t);
        if up < 1. {
            let crop = Crop::new(self.aspect, 1.09 + 0.21 * pull, [0.86 - 0.46 * drift, 0.45]);
            self.plate(
                1,
                crop.uv,
                1.18 + 0.53 * pull,
                [0.852, 0.924, 0.968, opacity],
            );
            self.stems(41, 0.81, opacity * 0.85, 0.17 * drift, true);
            let focus = pull + second;
            let scale = self.aspect.min(1.3) / 1.3;
            for (i, (x, y, r)) in [
                (0.652, 0.33, 0.127),
                (0.883, 0.53, 0.203),
                (1.245, 0.69, 0.36),
            ]
            .into_iter()
            .enumerate()
            {
                let depth = i as f32;
                let breeze = self.air(x, depth * 5.9);
                let blur = (focus - depth).abs();
                let pin = [
                    (x - (0.116 + depth * 0.177) * drift) * self.aspect + 0.059 * breeze,
                    y + 0.021 * breeze - 0.062 * depth * second,
                ];
                let lens = Lens {
                    center: pin,
                    radius: r * scale * (1. + 0.116 * pull),
                    pitch: 0.991 + 0.19 * breeze - 0.31 * second,
                    roll: -0.42 + 0.21 * breeze,
                    spin: 0.063 * self.g.clock + depth,
                };
                self.flower(
                    lens,
                    opacity * (1. - 0.175 * blur),
                    (blur * 3.71).min(5.),
                    breeze,
                    1.,
                );
            }
            self.stems(22, 0.41, 0.59 * opacity, 0.375 * drift, true);
            self.dust(opacity);
        }
        if up > 0. {
            let field = Crop::new(
                self.aspect,
                1.23 - 0.22 * smooth(21., 32., t),
                [0.182, 0.28],
            );
            self.plate(0, field.uv, 2.2 * (1. - up), [1., 1., 1., up]);
            self.swallows(field, t - 21., up, false);
            self.stems(34, 0.147, up * 0.8, 0.031 * drift, false);
        }
    }

    fn close_up(&mut self, cover: f32, path: f32) {
        let t = self.g.t;
        let settle = smooth(5.08, 8.76, t);
        let push = smooth(9.27, 12.64, t);
        let release = smooth(12.54, 16.92, t);
        let march = smooth(14.0, 25., t);
        let gone = smooth(21.46, 22.98, t);
        let sky = smooth(22.25, 29.67, t);
        let pivot = smooth(12.422, 12.556, t);
        let air = self.air(0.75, 0.);
        let q = self.g.variation(23);
        let aspect = self.aspect;
        let wind = Crop::new(
            aspect,
            1.13 - 0.108 * settle + 0.487 * push,
            [0.43 + 0.34 * push, 0.26],
        );
        if path < 1. {
            self.plate(
                1,
                wind.uv,
                0.27 + 1.34 * push + 1.62 * (1. - settle),
                [
                    0.945 - 0.267 * push,
                    0.948 - 0.258 * push,
                    1. - 0.107 * push,
                    cover,
                ],
            );
            self.stems(
                43,
                0.91,
                cover * (1. - path) * 0.75,
                0.053 * settle + 0.32 * push,
                true,
            );
        }
        let zoom = 1. + 0.067 * (1. - sky) + 0.12 * (1. - march) + 0.42 * (1. - release);
        let trail = Crop::new(aspect, zoom, [0.743, 0.695 - 0.49 * sky]);
        if path > 0. {
            self.plate(2, trail.uv, 1.91 * (1. - release), [1., 1., 1., path]);
            self.swallows(trail, t - 21.5, sky * path, true);
        }

        // Keep the seed pod on the same pixel as the pin through the splice.
        let join = [aspect * (0.50 + 0.012 * (q - 0.5)), 0.467];
        let radius = 0.745 * (aspect / 1.776).clamp(0.69, 1.1);
        let turn = 0.048 * (t - 12.5);
        if t < 12.59 {
            let enter = smooth(5.1, 7.66, t);
            let stem = 1. - smooth(10.15, 11.54, t);
            let x = aspect * (0.741 + 0.072 * (q - 0.5)) + 0.039 * air + 0.165 * (1. - enter);
            let y = 0.493 + 0.021 * air - 0.083 * (1. - enter);
            let flower = Lens {
                center: [mix(x, join[0], push), mix(y, join[1], push)],
                radius: mix(
                    (0.223 + 0.075 * settle + 0.011 * air) * aspect.min(1.33) / 1.33,
                    radius,
                    push,
                ),
                pitch: (1.113 + 0.077 * air) * (1. - push),
                roll: (-0.34 + 0.129 * air) * (1. - push),
                spin: turn - 0.112 * (1. - push),
            };
            self.flower(
                flower,
                smooth(5.92, 6.68, t) * (1. - smooth(12.517, 12.59, t)),
                1.6 * (1. - enter),
                air,
                stem,
            );
            self.stems(
                15,
                0.435,
                0.52 * cover * (1. - push),
                0.11 * settle + push * 0.19,
                true,
            );
        }
        if pivot > 0. && gone < 1. {
            let height = (0.635 - 0.243 * march) * aspect.min(1.25) / 1.25;
            let stride = self.g.clock * 4.86 + self.g.variation(13) * 6.;
            let [x, y] = trail.screen(0.821 - 0.099 * march, 0.839 - 0.173 * march);
            let head = [
                x.min(aspect * 0.798) + 0.008 * stride.sin(),
                (y - 0.985 * height).clamp(0.172, 0.37) + 0.006 * (2. * stride).cos(),
            ];
            let lens = Lens {
                center: [
                    mix(join[0], head[0], release),
                    mix(join[1], head[1], release),
                ],
                radius: mix(radius * 1.041, height * 0.281, release),
                pitch: release * (1.002 + 0.048 * air),
                roll: release * (0.254 + 0.052 * air),
                spin: turn * (1. - release) + release * (0.097 + 0.041 * air),
            };
            self.walker(lens, release, pivot * (1. - gone), 1.82 * gone, false);
        }
        if path > 0. {
            let breath = (1. - (2. * gone - 1.).abs()).powi(2);
            self.soft(
                [aspect * (0.911 - 0.217 * gone), 0.48],
                [0.65, 0.83],
                0.,
                tint(0xffedbf, 0.46 * breath),
            );
            self.stems(64, 0.235, path * 0.81, 0.126 * march + 0.06 * sky, false);
        }
        self.dust(0.84 * cover * (1. - 0.72 * push + 0.72 * release));
    }
}

pub(super) fn compose(out: &mut Vec<Vertex>, g: Garden, dimensions: [f32; 2]) -> [f32; 4] {
    let t = g.t;
    let aspect = dimensions[0] / dimensions[1];
    let mut scene = Scene {
        out,
        aspect,
        pixel: 1. / dimensions[1],
        g,
    };
    let grass = smooth(5.04, 6.59, t);
    let trail = smooth(13.21, 15.23, t);
    let return_to_field = smooth(30.51, 31.94, t);
    if grass < 1. {
        scene.distant(1.);
    }
    if grass > 0. {
        match g.direction.take {
            Take::Parasol => scene.close_up(grass, trail),
            Take::Grove => scene.grove(grass),
            Take::Poppies => scene.poppies(grass),
        }
    }
    // Pre-roll the following chapter so that a long instrumental has no
    // discontinuity at the seam, even on a different crop or wind direction.
    let split = scene.out.len();
    let next = Garden {
        index: g.index.saturating_add(1),
        direction: g.next,
        t: 0.,
        ..g
    };
    if return_to_field > 0. {
        scene.g = next;
        scene.distant(return_to_field);
    }
    let [cy, rx, ry, opacity] = g.caption;
    if opacity > 0.001 {
        scene.shade([aspect * 0.5, cy], [rx, ry * 0.54], opacity);
    }
    for (i, v) in scene.out.iter_mut().enumerate() {
        v.position[0] /= aspect;
        let direction = if i < split { g.direction } else { g.next };
        if direction.mirror {
            v.position[0] = 1. - v.position[0];
        }
    }
    let phase = g.variation(3) * 6.;
    let tone = mix(g.variation(14), next.variation(14), return_to_field) - 0.5;
    let afterglow = smooth(18., 26., t) * (1. - return_to_field);
    let light = 0.082 * (1. - (2. * smooth(21.72, 22.93, t) - 1.).abs()).powi(2);
    [
        g.clock,
        mix(phase, next.variation(3) * 6., return_to_field),
        0.88 * tone + 0.42 * afterglow,
        light,
    ]
}

#[cfg(test)]
mod tests {
    use super::super::super::Direction;
    use super::*;

    #[test]
    fn meshes_stay_finite_across_all_shots_and_aspect_ratios() {
        let mut vertices = Vec::new();
        for size in [[320., 180.], [544., 210.], [720., 1040.], [2560., 1080.]] {
            for (i, take) in [Take::Parasol, Take::Grove, Take::Poppies]
                .into_iter()
                .enumerate()
            {
                for &t in &[
                    0., 5.74, 6.4, 8.3, 12.45, 12.53, 14., 16.5, 21.7, 22.5, 26., 31.43,
                ] {
                    let mut g = Garden::instrumental(126, t as f64, false);
                    g.t = t;
                    g.direction = Direction {
                        take,
                        mirror: i == 1,
                    };
                    vertices.clear();
                    let colours = compose(&mut vertices, g, size);
                    assert!(colours.into_iter().all(f32::is_finite));
                    assert!(vertices.len() >= 6 && vertices.len() < 65536);
                    assert_eq!(vertices.len() % 3, 0);
                    assert!(
                        vertices
                            .iter()
                            .all(|v| v.position.into_iter().all(f32::is_finite)
                                && v.position[2] > 0.
                                && v.tint[3] >= 0.
                                && v.tint[3] <= 1.)
                    );
                }
            }
        }
    }
}

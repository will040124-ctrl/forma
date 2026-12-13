//! Coordinates are in screen heights. Positive Z points towards the eye.
//! Draw far-to-near within each mesh since some impasto edges are translucent.
use super::super::smooth;
use super::{Garden, Vertex};

pub(super) type Point = [f32; 2];
pub(super) type Tint = [f32; 4];
pub(super) const WHITE: Tint = [1.; 4];

pub(super) fn tint(hex: u32, a: f32) -> Tint {
    [
        (hex >> 16) as f32 / 255.,
        ((hex >> 8) & 255) as f32 / 255.,
        (hex & 255) as f32 / 255.,
        a,
    ]
}

pub(super) fn mix(a: f32, b: f32, u: f32) -> f32 {
    a + (b - a) * u
}

pub(super) fn rot([x, y]: Point, a: f32) -> Point {
    let (s, c) = a.sin_cos();
    [c * x - s * y, s * x + c * y]
}

pub(super) fn offset([x, y]: Point, [u, v]: Point) -> Point {
    [x + u, y + v]
}

#[derive(Clone, Copy)]
pub(super) struct Lens {
    pub center: Point,
    pub radius: f32,
    pub pitch: f32,
    pub roll: f32,
    pub spin: f32,
}

impl Lens {
    fn project(self, x: f32, y: f32, z: f32) -> (Point, f32) {
        let (s, c) = self.pitch.sin_cos();
        let depth = 1. - 0.118 * (y * s + z * c);
        let k = self.radius / depth;
        (
            offset(self.center, rot([k * x, k * (y * c - z * s)], self.roll)),
            depth,
        )
    }
}

pub(super) struct Scene<'a> {
    pub out: &'a mut Vec<Vertex>,
    pub aspect: f32,
    pub pixel: f32,
    pub g: Garden,
}

fn point(p: Point, uv: Point, layer: u32, tint: Tint) -> Vertex {
    Vertex {
        position: [p[0], p[1], 1.],
        layer,
        uv,
        light: 1.,
        focus: 0.,
        tint,
    }
}

impl Scene<'_> {
    fn grid(&mut self, nx: usize, ny: usize, mut sample: impl FnMut(f32, f32) -> Vertex) {
        debug_assert!(nx <= 48);
        let mut prev = [point([0.; 2], [0.; 2], 6, WHITE); 49];
        let mut left = prev[0];
        for iy in 0..=ny {
            let mut above_left = prev[0];
            for (ix, above) in prev.iter_mut().enumerate().take(nx + 1) {
                let v = sample(ix as f32 / nx as f32, iy as f32 / ny as f32);
                if ix > 0 && iy > 0 {
                    self.out
                        .extend_from_slice(&[above_left, *above, left, left, *above, v]);
                }
                above_left = *above;
                *above = v;
                left = v;
            }
        }
    }

    pub fn plate(&mut self, layer: u32, crop: [f32; 4], focus: f32, colour: Tint) {
        let width = self.aspect;
        self.grid(1, 1, |u, v| {
            let uv = [crop[0] + u * crop[2], crop[1] + v * crop[3]];
            let mut p = point([u * width, v], uv, layer, colour);
            p.focus = focus;
            p
        });
    }

    pub fn soft(&mut self, center: Point, radii: Point, roll: f32, colour: Tint) {
        self.grid(1, 1, |u, v| {
            let p = rot([(2. * u - 1.) * radii[0], (2. * v - 1.) * radii[1]], roll);
            point(offset(center, p), [u, v], 7, colour)
        });
    }

    pub fn shade(&mut self, center: Point, span: Point, opacity: f32) {
        let feather = 0.141;
        let radii = [span[0] + feather, span[1] + feather];
        self.grid(1, 1, |u, v| {
            let p = [(2. * u - 1.) * radii[0], (2. * v - 1.) * radii[1]];
            let mut vertex = point(offset(center, p), p, 9, tint(0x18203a, 0.33 * opacity));
            vertex.light = span[0];
            vertex.focus = span[1];
            vertex
        });
    }

    /// A quadratic stem or stroke. Width follows the changing normal, not
    /// the screen axes, so a blade never fattens as it bends in the wind.
    pub fn stroke(&mut self, path: [Point; 3], widths: Point, ink: Tint, n: usize) {
        let [a, b, c] = path;
        // Conserve the coverage of subpixel strokes as the camera moves.
        let min_width = 1.86 * self.pixel;
        self.grid(1, n, |u, v| {
            let p = [mix(a[0], b[0], v), mix(a[1], b[1], v)];
            let q = [mix(b[0], c[0], v), mix(b[1], c[1], v)];
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let width = mix(widths[0], widths[1], v);
            let coverage = width.max(min_width);
            let mut ink = ink;
            ink[3] *= width / coverage;
            let k = (u - 0.5) * coverage / (dx * dx + dy * dy).sqrt().max(1e-6);
            point(
                [mix(p[0], q[0], v) - k * dy, mix(p[1], q[1], v) + k * dx],
                [u, v],
                8,
                ink,
            )
        });
    }

    pub fn triangle(&mut self, p: [Point; 3], ink: Tint) {
        self.out.extend(p.map(|v| point(v, [0.; 2], 6, ink)));
    }

    pub fn flower(&mut self, lens: Lens, alpha: f32, focus: f32, air: f32, stem: f32) {
        let t = self.g.clock;
        if stem > 0.001 {
            let [x, y] = lens.center;
            let r = lens.radius;
            let middle = [x + 0.69 * r, y + 1.11 * r];
            let base = [x + r * 0.5, y + 2.61 * r];
            let start = [x - 0.012 * r, y - 0.11 * r];
            self.stroke(
                [start, middle, base],
                [0.032 * r, 0.021 * r],
                tint(0x332b25, alpha * stem),
                13,
            );
            let shift = |p: Point| [p[0] + 0.007 * r, p[1]];
            self.stroke(
                [shift(start), shift(middle), shift(base)],
                [0.011 * r, 0.006 * r],
                tint(0xffdf92, alpha * stem * 0.67),
                13,
            );
        }
        let n = if lens.radius < 0.1 { 9 } else { 35 };
        // Six uneven folds around a cupped corolla. The seed pod stays at
        // the origin while the thin outer petals take the gust first.
        self.grid(n, n, |u, v| {
            let [x, y] = rot([(u - 0.499) * 2.056, (v - 0.458) * 2.056], lens.spin);
            let r = (x * x + y * y).sqrt();
            let phi = y.atan2(x);
            let lip = smooth(0.26, 1., r);
            let fold = (phi * 6. + 0.5 * (phi * 3.).cos()).cos();
            let flutter = (phi * 4.2 + t * 3.32 - 1.7 * r).sin() * air;
            let z = lip * (0.325 + 0.051 * fold + 0.045 * flutter) - 0.047 * smooth(0.04, 0.32, r);
            let (p, depth) = lens.project(x + lip * 0.018 * flutter, y, z);
            let mut vertex = point(p, [u, v], 3, [0.954, 0.98, 1., alpha]);
            vertex.position[2] = depth;
            vertex.focus = focus;
            vertex.light = 0.945
                + lip * (0.039 * fold + 0.055 * flutter - 0.067 * y)
                + 0.048 * lens.pitch.sin() * x;
            vertex
        });
    }

    fn canopy(&mut self, lens: Lens, opacity: f32, focus: f32, tone: f32) {
        let n = if lens.radius < 0.07 { 8 } else { 29 };
        // The brass pin and the centre of the poppy share the same origin.
        // Map the silk over a twelve-rib cone with a little sag between ribs.
        self.grid(n, n, |u, v| {
            let [x, y] = rot([(u - 0.500) * 2.26, (v - 0.485) * 2.26], lens.spin);
            let phi = y.atan2(x);
            let rib = ((phi - lens.spin) * 12.).cos();
            let r = (x * x + y * y).sqrt();
            let z = -r * (0.292 + 0.119 * r - 0.018 * rib);
            let (p, depth) = lens.project(x, y, z);
            let mut vertex = point(p, [u, v], 4, [0.982, 0.956, 0.985, opacity]);
            vertex.position[2] = depth;
            vertex.focus = focus;
            vertex.light = tone + 0.024 * rib * r - 0.103 * y * lens.pitch.sin();
            vertex
        });
    }

    /// Animate the figure about the foot on the ground. The raised hand
    /// holds the shaft throughout the change in viewing angle. The shoulder
    /// counter-rotates to the stride. The skirt has a separate billowing hem.
    pub fn walker(&mut self, lens: Lens, reveal: f32, opacity: f32, focus: f32, far: bool) {
        let g = self.g;
        let t = g.clock;
        let gait = t * 4.86 + g.variation(13) * 6.;
        let (swing, reach) = gait.sin_cos();
        let bob = 0.009 * (gait * 2.).cos();
        let h = lens.radius / 0.281;
        let width = h * 2. / 3.;
        let lift = (0.067 + 0.295 * reveal) * h;
        let hand = offset(lens.center, rot([0., lift], lens.roll * 0.53));
        let back = (1. - reveal) * 0.245;
        let base = [
            hand[0] - width * 0.521 + h * back,
            hand[1] - 0.185 * h * reveal,
        ];
        let feet = [
            base[0] + width * 0.348,
            base[1] + h * (0.36 + 0.62 * reveal - bob),
        ];
        let cast = opacity * reveal;
        if cast > 0.001 {
            let c = [feet[0] - 0.181 * h, feet[1] + 0.002 * h];
            self.soft(
                c,
                [0.45 * h, 0.070 * h],
                -0.095,
                tint(0x332955, 0.67 * cast),
            );
            self.soft(
                feet,
                [0.118 * h, 0.034 * h],
                0.,
                tint(0x221e3c, 0.80 * cast),
            );
        }
        let pole = offset(hand, rot([0., 0.084 * h], lens.roll * 0.53));
        self.stroke(
            [lens.center, hand, pole],
            [0.009 * h, 0.008 * h],
            tint(0x43201a, opacity),
            2,
        );
        let breeze = (t * 2.53 + g.variation(4) * 4.).sin();
        let key = if far {
            0.91
        } else {
            0.923 + 0.068 * (t * 1.76).sin()
        };
        let (nx, ny) = if far { (7, 11) } else { (27, 41) };
        self.grid(nx, ny, |u, v| {
            let skirt = smooth(0.32, 0.65, v);
            let hem = smooth(0.52, 0.86, v) * (1. - smooth(0.86, 0.94, v));
            let leg = smooth(0.85, 0.955, v);
            let shoulder = smooth(0.04, 0.22, u) * (1. - smooth(0.38, 0.55, u));
            let left = (1. - smooth(0.135, 0.23, u)) * smooth(0.26, 0.50, v);
            let radial = ((u - 0.35) / (0.19 + skirt * 0.18)).clamp(-1., 1.);
            let swing_angle = -0.081 * swing * (1. - skirt) + 0.078 * reach * skirt;
            let fold = (u * 22. - v * 4. + 0.21 * t).sin();
            let wind = (t * 3.41 - v * 7.4 - u * 4.9).sin() + 0.54 * breeze;
            let volume = (1. - radial * radial).sqrt() * (0.066 + 0.065 * skirt);
            let depth = volume + hem * (fold * 0.019 + 0.026 * wind) + 0.038 * left * reach;
            let walk = if u < 0.363 { reach } else { -reach };
            let x = (u - 0.35) * 2. / 3.
                + swing_angle * depth
                + 0.011 * shoulder * swing
                + left * 0.023 * reach
                + skirt * 0.013 * (gait - v * 2.).sin()
                + hem * 0.029 * wind;
            let y = v - bob * skirt
                + leg * (0.024 * walk - 0.016 * walk.max(0.))
                + hem * (0.019 * wind + 0.014 * fold)
                + 0.006 * shoulder * reach;
            let w = 1. + (1. - reveal) * 0.37 * y - 0.056 * depth;
            let p = [
                base[0] + width * 0.35 + h * x / w,
                base[1] + h * (y * (0.37 + 0.63 * reveal) - depth * (1. - reveal)) / w,
            ];
            let mut vertex = point(p, [u, v], 5, [1., 0.994, 1., opacity]);
            vertex.position[2] = w;
            vertex.light = key - 0.21 * (1. - smooth(0.14, 0.39, v))
                + 0.055 * hem * (wind + fold)
                + 0.033 * radial;
            vertex.focus = focus;
            vertex
        });
        self.canopy(lens, opacity, focus, key + 0.043);
    }
}

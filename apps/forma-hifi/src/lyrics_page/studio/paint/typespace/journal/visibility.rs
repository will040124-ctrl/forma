use super::*;

use super::structures::{drum, track, train_nose};
use smallvec::SmallVec;

// A perspective segment is linear in the image plane and in reciprocal
// depth. Intersect those four half-planes analytically so a moving train
// cuts a beam at the exact edge of its silhouette, even under magnification.
#[derive(Clone, Copy)]
struct Vertex {
    p: Pt,
    inv: f32,
}

impl Vertex {
    fn new(camera: &Projection, p: Site) -> Self {
        Self {
            p: camera.project(p),
            inv: camera.depth(p).recip(),
        }
    }
    fn along(self, other: Self, t: f32) -> Self {
        Self {
            p: between(self.p, other.p, t),
            inv: self.inv + (other.inv - self.inv) * t,
        }
    }
}
fn minus(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Pt, b: Pt) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

struct Face {
    origin: Vertex,
    // Inverse of the 2x2 basis at origin, for barycentric coordinates.
    u: Pt,
    v: Pt,
    dz: Pt,
    min: Pt,
    max: Pt,
    nearest: f32,
    glass: bool,
}

impl Face {
    fn new(a: Vertex, b: Vertex, c: Vertex, glass: bool) -> Option<Self> {
        let ab = minus(b.p, a.p);
        let ac = minus(c.p, a.p);
        let area = cross(ab, ac);
        if area.abs() < 0.01 {
            return None;
        }
        Some(Self {
            origin: a,
            u: mul(ac, area.recip()),
            v: mul(ab, -area.recip()),
            dz: [b.inv - a.inv, c.inv - a.inv],
            min: std::array::from_fn(|k| a.p[k].min(b.p[k]).min(c.p[k])),
            max: std::array::from_fn(|k| a.p[k].max(b.p[k]).max(c.p[k])),
            nearest: a.inv.max(b.inv).max(c.inv),
            glass,
        })
    }
    fn distances(&self, p: Vertex, bias: f32) -> [f32; 4] {
        let d = minus(p.p, self.origin.p);
        let s = cross(d, self.u);
        let t = cross(d, self.v);
        let surface = self.origin.inv + self.dz[0] * s + self.dz[1] * t;
        // Coincident ink belongs to its own surface, never behind it.
        [s, t, 1. - s - t, surface - p.inv * bias]
    }
    fn hidden(&self, a: Vertex, b: Vertex, bias: f32) -> Option<Pt> {
        if self.nearest <= a.inv.min(b.inv) * bias {
            return None;
        }
        for axis in 0..2 {
            if self.max[axis] < a.p[axis].min(b.p[axis])
                || self.min[axis] > a.p[axis].max(b.p[axis])
            {
                return None;
            }
        }
        let start = self.distances(a, bias);
        let end = self.distances(b, bias);
        let (mut lo, mut hi) = (0f32, 1f32);
        for i in 0..4 {
            let (s, e) = (start[i], end[i]);
            if s < 0. && e < 0. {
                return None;
            }
            if (s < 0.) != (e < 0.) {
                let k = s / (s - e);
                if s < 0. {
                    lo = lo.max(k);
                } else {
                    hi = hi.min(k);
                }
                if lo >= hi {
                    return None;
                }
            }
        }
        Some([lo, hi])
    }
}

pub(super) struct Visibility<'a> {
    camera: &'a Projection,
    faces: Vec<Face>,
}

impl<'a> Visibility<'a> {
    pub(super) fn new(camera: &'a Projection, slot: Slot, g: Gesture, pulse: f32) -> Self {
        let mut result = Self {
            camera,
            faces: Vec::with_capacity(if slot.subject == 5 { 192 } else { 54 }),
        };
        match slot.subject {
            4 => result.bridge(g, pulse),
            5 => result.observatory(),
            _ => result.pavilion(slot.subject),
        }
        result
    }

    fn panel(&mut self, points: [Site; 4], glass: bool) {
        let [a, b, c, d] = points.map(|p| Vertex::new(self.camera, p));
        for (v, w) in [(b, c), (c, d)] {
            if let Some(f) = Face::new(a, v, w, glass) {
                self.faces.push(f);
            }
        }
    }

    // Front and return, plus the roof slab. Set the window planes slightly
    // behind the mullions so a pencil hatch can finish inside its bay.
    fn room(&mut self, x: f32, z: f32, w: f32, d: f32, bottom: f32, top: f32) {
        let [x1, z1] = [x + w, z + d];
        self.panel(
            [[x, bottom, z], [x, bottom, z1], [x, top, z1], [x, top, z]],
            true,
        );
        self.panel(
            [[x, bottom, z], [x1, bottom, z], [x1, top, z], [x, top, z]],
            true,
        );
        self.panel(
            [[x, top, z], [x1, top, z], [x1, top, z1], [x, top, z1]],
            false,
        );
    }
    fn pavilion(&mut self, id: u8) {
        self.room(0.077, 0.105, 0.82, 0.858, 0.014, 0.219);
        self.panel(
            [
                [-0.054, 0.251, -0.014],
                [1.05, 0.251, -0.014],
                [1.05, 0.251, 1.166],
                [-0.054, 0.251, 1.166],
            ],
            false,
        );
        match id {
            1 => {
                self.room(0.114, 0.12, 0.84, 0.96, 0.25, 0.467);
                self.panel(
                    [
                        [-0.177, 0.284, 0.008],
                        [0.153, 0.284, 0.008],
                        [0.153, 0.284, 1.152],
                        [-0.177, 0.284, 1.152],
                    ],
                    false,
                );
            }
            2 => {
                self.room(0.038, 0.19, 0.33, 0.4, 0.253, 0.593);
                self.room(0.063, 0.222, 0.241, 0.24, 0.611, 0.716);
            }
            _ => {
                self.room(0.042, 0.029, 0.57, 0.77, 0.246, 0.493);
                self.room(0.41, 0.013, 0.34, 0.253, 0.238, 0.61);
            }
        }
    }

    fn bridge(&mut self, g: Gesture, pulse: f32) {
        for h in [0.203, 0.263] {
            self.panel(
                [
                    track(-0.815, h, -0.127),
                    track(1.06, h, -0.127),
                    track(1.06, h, 0.127),
                    track(-0.815, h, 0.127),
                ],
                false,
            );
        }
        self.panel(
            [
                track(-0.815, 0.203, -0.127),
                track(1.06, 0.203, -0.127),
                track(1.06, 0.263, -0.127),
                track(-0.815, 0.263, -0.127),
            ],
            false,
        );
        // Use the rolling stock's chainage, suspension travel, sloped cab
        // and separate cars. The gap at the gangway stays transparent.
        let nose = train_nose(g);
        for j in [0, 1] {
            let rear = j == 1;
            let a = nose + 0.371 * j as f32;
            let front = if rear { a } else { a + 0.043 };
            let end = a + 0.352;
            let reveal = ramp((g.written - 0.06 * j as f32) * 5.5);
            if reveal <= 0.001 {
                continue;
            }
            let p = |s, h: f32, d| track(s, 0.308 + (h - 0.308) * reveal + 0.0024 * pulse, d);
            let pair = |s, h, d: f32| [p(s, h, -d), p(s, h, d)];
            let outline = [
                pair(a, 0.308, 0.076),
                pair(a, 0.339, 0.076),
                pair(front, 0.401, 0.076),
                pair(front, 0.409, 0.059),
                pair(end, 0.409, 0.059),
                pair(end, 0.401, 0.076),
                pair(end, 0.308, 0.076),
            ];
            for i in 0..outline.len() {
                let [l, r] = outline[i];
                let [u, v] = outline[(i + 1) % outline.len()];
                self.panel([l, r, v, u], false);
            }
            for side in [0, 1] {
                let [a, b, c, d, e, f, g] = outline.map(|v| v[side]);
                self.panel([a, b, c, g], false);
                self.panel([c, d, e, f], false);
                self.panel([c, f, g, g], false);
            }
        }
    }

    fn observatory(&mut self) {
        // The front half of the cylindrical drum is glazed. Its curtain
        // sits behind the ribs, not across the rotating dial in front.
        let station = |i: i32| i as f32 * 0.2;
        for i in -8..8 {
            let a = station(i);
            let b = station(i + 1);
            self.panel(
                [
                    drum(a, 0.343, 0.),
                    drum(b, 0.343, 0.),
                    drum(b, 0.343, 0.286),
                    drum(a, 0.343, 0.286),
                ],
                true,
            );
        }
        // Leave room for the telescope. The gap through the spherical
        // cap widens toward its crown at constant physical slot width.
        let radius = 0.335;
        let hinge = 1.035;
        let point = |e: f32, side: f32, t: f32| {
            let (s, c) = e.sin_cos();
            let gap = (0.078 / (radius * c)).min(1.).asin();
            let limit = side * 1.62;
            let slit = side * ((hinge + side * gap) * side).min(1.62);
            drum(limit + (slit - limit) * t, radius * c, 0.286 + radius * s)
        };
        for i in 0..5 {
            let a = 0.255 * i as f32;
            let b = a + 0.255;
            for (side, n) in [(-1., 10), (1., 2)] {
                let mut prev = [point(a, side, 0.), point(b, side, 0.)];
                for j in 1..=n {
                    let t = j as f32 / n as f32;
                    let next = [point(a, side, t), point(b, side, t)];
                    self.panel([prev[0], prev[1], next[1], next[0]], false);
                    prev = next;
                }
            }
        }
    }

    pub(super) fn visible(
        &self,
        edge: Beam,
        layer: usize,
        dynamic: bool,
        mut draw: impl FnMut(f32, f32),
    ) {
        let (a, b) = (
            Vertex::new(self.camera, edge.a),
            Vertex::new(self.camera, edge.b),
        );
        // Extensions continue on the very same supporting line, including
        // its depth slope. The light double strike is displaced on paper.
        let (a, b) = if edge.echo {
            let (p, q) = self.camera.segment(edge);
            (Vertex { p, ..a }, Vertex { p: q, ..b })
        } else if edge.over > 0. {
            (a.along(b, -edge.over), a.along(b, 1. + edge.over))
        } else {
            (a, b)
        };
        let mut covered = SmallVec::<[Pt; 8]>::new();
        for face in &self.faces {
            let bias = if face.glass && layer == 0 && !dynamic {
                1.16
            } else if edge.echo || face.glass {
                1.012
            } else {
                1.003
            };
            if let Some(interval) = face.hidden(a, b, bias) {
                if interval == [0., 1.] {
                    return;
                }
                covered.push(interval);
            }
        }
        covered.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
        let mut cursor = 0f32;
        for [lo, hi] in covered {
            if lo > cursor + 0.00001 {
                draw(cursor, lo);
            }
            cursor = cursor.max(hi);
        }
        if cursor < 1. - 0.00001 {
            draw(cursor, 1.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_interpolates_reciprocal_depth_and_preserves_coplanar_ink() {
        let vertex = |x, y, inv| Vertex { p: [x, y], inv };
        let face = Face::new(
            vertex(0., 0., 1.),
            vertex(5., 0., 1.),
            vertex(0., 5., 1.),
            false,
        )
        .unwrap();
        let [s, t] = face
            .hidden(vertex(0., 1., 1.5), vertex(5., 1., 0.5), 1.)
            .unwrap();
        assert!((s - 0.5).abs() < 1e-5 && (t - 0.8).abs() < 1e-5);
        assert_eq!(
            face.hidden(vertex(0., 1., 1.), vertex(5., 1., 1.), 1.003),
            None
        );
    }

    #[test]
    fn a_passing_car_hides_the_far_hanger_but_not_the_window_or_the_near_hanger() {
        let slot = Slot {
            stock: Stock::Study,
            number: 1,
            subject: 4,
            at: 0.,
            side: 1.,
            script: Script::Lines,
            pair: false,
            second: false,
            rest: false,
        };
        let g = Gesture {
            travel: 0.5,
            written: 1.,
        };
        let camera = Projection::new([420., 240.], 900., slot, g, 0., 0.);
        let vis = Visibility::new(&camera, slot, g, 0.);
        let hanger = |offset| {
            let point = |h| track(train_nose(g) + 0.173, h, offset);
            let e = Beam {
                a: point(0.351),
                b: point(0.38),
                over: 0.,
                echo: false,
            };
            let mut visible = 0.;
            vis.visible(e, 2, false, |lo, hi| visible += hi - lo);
            visible
        };
        assert!(hanger(0.127) < 0.01);
        assert!(hanger(-0.076) > 0.99);
        assert!(hanger(-0.127) > 0.99);
    }
}

//! Compact world-space elevation model. The renderer and pointer sampling
//! evaluate the same coast at any zoom. No screen-sized hit mask.
use super::world::{Pt, World};

pub(super) const W: usize = 1440;
pub(super) const H: usize = 648;
pub(super) const COLORS: [u32; 8] = [
    0x239d83, 0x4d82c5, 0xe99a37, 0xd56551, 0x946bb5, 0x3d98a4, 0xaf8b61, 0x78848e,
];

pub(super) struct Shore {
    pub regions: [[f32; 4]; 8],
    pub hills: [[f32; 4]; 32],
    pub tones: [[f32; 4]; 8],
    pub count: usize,
}

fn hash(x: i32, y: i32) -> f32 {
    let mut t = (x as u32).wrapping_mul(0x23a4375d) ^ (y as u32).wrapping_mul(0x59d2f15d);
    t = (t ^ (t >> 16)).wrapping_mul(0x7feb352d);
    t = (t ^ (t >> 15)).wrapping_mul(0x846ca68b);
    (t ^ (t >> 16)) as f32 / u32::MAX as f32 - 0.5
}
fn soft(x: f32) -> f32 {
    x * x * (3. - 2. * x)
}
fn noise(x: f32, y: f32) -> f32 {
    let (a, b) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (soft(x - a as f32), soft(y - b as f32));
    (hash(a, b) * (1. - u) + hash(a + 1, b) * u) * (1. - v)
        + (hash(a, b + 1) * (1. - u) + hash(a + 1, b + 1) * u) * v
}
fn relief([x, y]: Pt) -> f32 {
    let (mut u, mut v) = (x * 16. + 3.5, y * 7.1 - 2.8);
    let (mut k, mut s) = (0.56, 0.);
    for _ in 0..5 {
        s += k * noise(u, v);
        (u, v) = (u * 1.64 - v * 1.29 + 16., u * 1.29 + v * 1.64 - 4.);
        k *= 0.54;
    }
    s
}

impl Shore {
    pub fn new(world: &World) -> Self {
        let mut out = Self {
            regions: [[0.; 4]; 8],
            hills: [[0.; 4]; 32],
            tones: [[0.; 4]; 8],
            count: world.regions.len(),
        };
        for (i, r) in world.regions.iter().enumerate() {
            let [cx, cy] = r.center;
            let [a, b] = r.axes;
            out.regions[i] = [cx, cy, 1. / a, 1. / b];
            let [red, green, blue] =
                [16, 8, 0].map(|s| ((COLORS[r.color] >> s) & 255) as f32 / 255.);
            out.tones[i] = [red, green, blue, 0.];
            // One headland per quadrant, placed at a real track. Cost per
            // fragment is bounded even for a library of hundreds of albums.
            for &song in &r.members {
                let (_, p) = world.locate(song).unwrap();
                let (x, y) = ((p[0] - cx) / a, (p[1] - cy) / b);
                let hill = &mut out.hills[4 * i + usize::from(x >= 0.) + 2 * usize::from(y >= 0.)];
                let d = x * x + y * y;
                if d > hill[3] {
                    *hill = [x, y, 0.56, d];
                }
            }
        }
        out
    }
    // Keep elevation in sync with atlas.hlsl. No screen-space displacement
    // affects the coastline, even while playing or changing the theme.
    fn elevation(&self, p: Pt) -> (usize, f32) {
        let mut height = -2.;
        let mut id = 0;
        for i in 0..self.count {
            let [x, y, a, b] = self.regions[i];
            let (u, v) = ((p[0] - x) * a, (p[1] - y) * b);
            let rr = u * u + v * v;
            if rr > 4. {
                continue;
            }
            let mut h = 0.93 - rr.sqrt();
            for &[hx, hy, z, _] in &self.hills[4 * i..4 * i + 4] {
                h = h.max(z - 1.28 * ((u - hx) * (u - hx) + (v - hy) * (v - hy)).sqrt());
            }
            if h > height {
                height = h;
                id = i;
            }
        }
        // Preserve the inhabited core (all sites have a radius <= .74).
        (id, height + relief(p).max(-0.17))
    }
    pub fn at(&self, pt: Pt) -> Option<usize> {
        if self.count == 0 || pt.iter().any(|&x| !(0.0..=1.0).contains(&x)) {
            return None;
        }
        let (id, h) = self.elevation(pt);
        (h >= 0.).then_some(id)
    }

    /// Portable fallback only. The native path never allocates this bitmap.
    pub fn raster(&self, day: bool) -> Vec<u8> {
        let sea = if day {
            [0.69, 0.84, 0.86]
        } else {
            [0.04, 0.11, 0.16]
        };
        let edge = if day {
            [1., 0.95, 0.78]
        } else {
            [0.12, 0.29, 0.34]
        };
        let mut data = Vec::with_capacity(W * H * 4);
        for y in 0..H {
            for x in 0..W {
                let (i, z) = self.elevation([x as f32 / W as f32, y as f32 / H as f32]);
                let tint = self.tones[i];
                let grad = (0.1 + 0.72 * (z * 9.).floor() / 9. + z * 0.2).clamp(0., 0.91);
                let grain = hash(x as i32, y as i32) * 0.025;
                for j in 0..3 {
                    let c = if z < 0. {
                        sea[j] + (edge[j] - sea[j]) * (1. + z * 1.8).max(0.).powi(2) * 0.53
                    } else {
                        edge[j] + (tint[j] - edge[j]) * grad
                    };
                    data.push(((c + grain) * 255.) as u8);
                }
                data.push(255);
            }
        }
        data
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Profile, world::Entry};
    use super::*;
    #[test]
    fn shore_reaches_every_song_and_rejects_water() {
        let world = World::build(
            (0..2000)
                .map(|song| Entry {
                    song,
                    p: Profile {
                        energy: (song % 11) as f32 / 10.,
                        bass: (song % 7) as f32 / 6.,
                        ..Default::default()
                    },
                    genre: None,
                })
                .collect(),
        );
        let coast = Shore::new(&world);
        assert_eq!(coast.at([0., 0.]), None);
        assert_eq!(coast.at([f32::NAN, 0.]), None);
        for (k, r) in world.regions.iter().enumerate() {
            assert_eq!(coast.at(r.center), Some(k));
            for &id in &r.members {
                assert_eq!(coast.at(world.locate(id).unwrap().1), Some(k));
            }
        }
    }
}

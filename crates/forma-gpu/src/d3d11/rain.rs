//! Wind-driven rain on the outside of a side window. Distances are relative to a
//! 720-unit high pane. Advance on a fixed clock so frame skips don't skip contacts.
//! The fog writing stays on the inside, independent of the moving film.
const H: f32 = 720.;
const HZ: f32 = 60.;
const CELL: f32 = 22.;
const MAX_RADIUS: f32 = 10.5;
const EMPTY: usize = usize::MAX;

struct Random(u32);
impl Random {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x >> 8) as f32 / 16777216.
    }
}

#[derive(Clone, Copy)]
struct Bead {
    x: f32,
    y: f32,
    r: f32,
    // Negative before contact. On contact, the footprint expands then recoils.
    age: f32,
    speed: f32,
    slope: f32,
    pin: f32,
    rough: f32,
    skew: f32,
    phase: f32,
    wake: f32,
}

impl Bead {
    fn new(x: f32, y: f32, r: f32, rng: &mut Random) -> Self {
        Self {
            x,
            y,
            r,
            age: 0.4,
            speed: 0.,
            slope: 0.38 + 0.62 * rng.next(),
            pin: 4.12 + 2.78 * rng.next(),
            rough: rng.next(),
            skew: rng.next() * 2. - 1.,
            phase: rng.next() * std::f32::consts::TAU,
            wake: 0.,
        }
    }

    // Similar sessile caps have volume proportional to radius cubed. Bias the
    // contact line toward the larger drop instead of snapping both to a midpoint.
    fn absorb(&mut self, other: Self) {
        let a = self.r.powi(3);
        let b = other.r.powi(3);
        let mix = b / (a + b);
        self.x += (other.x - self.x) * mix;
        self.y += (other.y - self.y) * mix;
        self.r = (a + b).cbrt().min(MAX_RADIUS);
        self.speed = self.speed.max(other.speed);
        self.age = self.age.min(0.09);
    }
}

struct Trace {
    x: f32,
    y: f32,
    slope: f32,
    r: f32,
    age: f32,
    life: f32,
}

pub(super) struct Pane {
    size: [usize; 2],
    width: f32,
    rng: Random,
    clock: Option<i64>,
    beads: Vec<Bead>,
    traces: Vec<Trace>,
    // Head / next linked lists for neighbours in a uniform grid.
    bins: Vec<usize>,
    next: Vec<usize>,
    cols: usize,
    budget: usize,
    arrivals: f32,
    pixels: Vec<[u8; 4]>,
}

impl Pane {
    pub(super) fn new(w: u32, h: u32) -> Self {
        let width = (w as f32 / h as f32).clamp(0.25, 5.) * H;
        let cols = (width / CELL).ceil() as usize + 4;
        let budget = (width * 3.6) as usize;
        Self {
            size: [w as usize, h as usize],
            width,
            rng: Random(0x2fac6a1d),
            clock: None,
            beads: Vec::with_capacity(budget),
            traces: Vec::with_capacity(budget),
            bins: vec![EMPTY; cols * ((H / CELL).ceil() as usize + 4)],
            next: vec![EMPTY; budget],
            cols,
            budget,
            arrivals: 0.,
            pixels: Vec::new(),
        }
    }

    fn reset(&mut self, tick: i64) {
        self.beads.clear();
        self.traces.clear();
        self.arrivals = 0.;
        self.rng = Random(0x2fac6a1d);
        // Pre-wet the window, including a few larger beads already in transit.
        for _ in 0..self.budget * 2 / 3 {
            let mut b = self.spawn();
            b.age = 0.4 + self.rng.next() * 6.;
            self.beads.push(b);
        }
        for _ in 0..45 {
            self.step()
        }
        self.clock = Some(tick);
    }

    fn spawn(&mut self) -> Bead {
        let rng = &mut self.rng;
        let x = rng.next() * self.width;
        let y = rng.next() * H;
        let radius = 0.74 + 1.72 * rng.next().powi(2) + 5.12 * rng.next().powi(12);
        let mut b = Bead::new(x, y, radius, rng);
        b.age = -0.085;
        b
    }

    fn step(&mut self) {
        let dt = 1. / HZ;
        self.arrivals += self.width * 0.21 * dt;
        while self.arrivals >= 1. {
            self.arrivals -= 1.;
            if self.beads.len() < self.budget {
                let b = self.spawn();
                self.beads.push(b);
                // Larger splashes arrive with a local cluster of fine spray.
                if b.r > 3.5 && self.beads.len() + 3 < self.budget {
                    for _ in 0..3 {
                        let dx = 28. * (self.rng.next() - 0.5);
                        let dy = 22. * (self.rng.next() - 0.5) - dx;
                        let mut speck = Bead::new(
                            (b.x + dx).clamp(0., self.width),
                            (b.y + dy).clamp(0., H),
                            0.7 + self.rng.next() * 0.85,
                            &mut self.rng,
                        );
                        speck.age = -0.075;
                        self.beads.push(speck);
                    }
                }
            }
        }
        for tr in &mut self.traces {
            tr.age += dt;
        }
        self.traces.retain(|tr| tr.age < tr.life);
        let count = self.beads.len();
        for i in 0..count {
            let mut b = self.beads[i];
            b.age += dt;
            if b.age >= 0. {
                // The large majority of the glass is pinned speckle. Below
                // minimum breakaway size only a fresh contact can move it.
                let evaporation = dt * (0.08 + 0.035 * b.rough);
                if b.speed == 0. && b.r < 3.2 && b.age > 0.10 {
                    b.r -= evaporation;
                    self.beads[i] = b;
                    continue;
                }
                // Airflow drags the cap towards the rear of the car. A pinned
                // contact line needs a larger push to start than to keep moving.
                let grip = b.pin + 0.90 * (b.x * 0.062 - b.y * 0.039 + b.phase).sin();
                let threshold = if b.speed > 15. { grip * 0.76 } else { grip };
                let drive = (b.r - threshold).max(0.);
                let goal = (drive * 76.).min(324.);
                b.speed += (goal - b.speed) * if goal > 0. { 0.16 } else { 0.25 };
                if b.speed < 0.5 {
                    b.speed = 0.;
                }
                let impact = (1. - b.age / 0.095).max(0.);
                let travel = (b.speed + impact * b.r * 23.) * dt;
                let wind = 0.86
                    + 0.26 * (b.y * 0.043 + b.phase).sin()
                    + 0.17 * (b.x * 0.088 - b.y * 0.025).cos();
                b.slope += (wind - b.slope) * 0.12;
                b.x -= travel * b.slope;
                b.y += travel;
                // Slow evaporation plus water lost to the trailing film.
                b.r -= evaporation + travel * 0.0036;
                b.wake += travel;
                if b.wake > 1.6 && b.speed > 12. && self.traces.len() < self.budget * 2 {
                    b.wake = 0.;
                    self.traces.push(Trace {
                        x: b.x,
                        y: b.y,
                        r: b.r * (0.37 + 0.17 * b.rough),
                        slope: b.slope,
                        age: 0.,
                        life: 0.8 + b.rough * 1.65,
                    });
                    if self.rng.next() < 0.10 && self.beads.len() < self.budget {
                        let r = 0.55 + self.rng.next() * 1.1;
                        let x = (b.x + b.r * b.slope * 1.24).min(self.width);
                        let mut satellite = Bead::new(x, b.y - 1.24 * b.r, r, &mut self.rng);
                        satellite.age = 3.;
                        self.beads.push(satellite);
                    }
                }
            }
            self.beads[i] = b;
        }
        self.beads
            .retain(|b| b.r > 0.42 && b.x > -12. && b.y < H + 12.);
        self.merge();
    }

    fn merge(&mut self) {
        self.bins.fill(EMPTY);
        for i in 0..self.beads.len() {
            let mut b = self.beads[i];
            if b.age < 0. {
                continue;
            }
            let x = (b.x / CELL).floor() as isize + 2;
            let y = (b.y / CELL).floor() as isize + 2;
            let k = (y as usize) * self.cols + x as usize;
            'scan: for row in [k - self.cols, k, k + self.cols] {
                for cell in row - 1..=row + 1 {
                    let mut j = self.bins[cell];
                    while j != EMPTY {
                        let a = self.beads[j];
                        if (a.x - b.x).powi(2) + (a.y - b.y).powi(2) < (0.9 * (a.r + b.r)).powi(2) {
                            if a.r >= b.r {
                                self.beads[j].absorb(b);
                            } else {
                                b.absorb(a);
                                self.beads[j] = b;
                            }
                            b.r = 0.;
                            break 'scan;
                        }
                        j = self.next[j];
                    }
                }
            }
            self.beads[i] = b;
            if b.r > 0. {
                self.next[i] = self.bins[k];
                self.bins[k] = i;
            }
        }
        self.beads.retain(|b| b.r > 0.);
    }

    fn advance(&mut self, seconds: f32) -> bool {
        let tick = (seconds * HZ).round() as i64;
        match self.clock {
            Some(last) if tick == last => return false,
            Some(last) if tick > last => {
                // A suspended window must not do minutes of catch-up on resume.
                for _ in 0..(tick - last).min(30) {
                    self.step();
                }
                self.clock = Some(tick);
            }
            _ => self.reset(tick),
        }
        true
    }

    // Both renderers use the exact same contacts and sub-frame exposure.
    fn marks(&self, mut emit: impl FnMut(f32, f32, f32, f32, f32, Mark<'_>)) {
        for tr in &self.traces {
            let f = 1. - tr.age / tr.life;
            emit(
                tr.x,
                tr.y,
                tr.r * (0.32 + 0.68 * f),
                tr.slope,
                2.1,
                Mark::Wake(f),
            );
        }
        for b in &self.beads {
            if b.age < 0. {
                // A short exposure ending at this bead's eventual point of impact.
                let fall = (9. + b.r * 2.9) * 1.5;
                let dy = b.age * 930. - fall * 0.5;
                let slope = 0.78 + 0.30 * b.slope;
                let r = (b.r * 0.27).min(0.95);
                emit(
                    b.x - dy * slope,
                    b.y + dy,
                    r,
                    slope,
                    fall / r,
                    Mark::Rain((1. + b.age * 7.) * b.r.min(3.) / 3.),
                );
            } else {
                let recoil = if b.age < 0.4 {
                    (-b.age * 18.).exp()
                } else {
                    0.
                };
                let spread = if recoil > 0. {
                    1. + 0.56 * recoil * (b.age * 56. - 0.7).cos()
                } else {
                    1.
                };
                let moving = b.speed / 290.;
                let stretch = 0.91 + 0.84 * b.rough + moving * 1.65 + recoil * 0.62;
                let r = b.r * spread / stretch.sqrt();
                emit(
                    b.x,
                    b.y,
                    r,
                    b.slope + b.skew * 0.38,
                    stretch,
                    Mark::Cap(b),
                );
            }
        }
    }

    pub(super) fn contacts(&mut self, seconds: f32) -> Vec<[f32; 8]> {
        self.advance(seconds);
        let scale = self.size[1] as f32 / H;
        let mut marks = Vec::with_capacity(self.beads.len() + self.traces.len());
        self.marks(|x, y, radius, slope, stretch, kind| {
            let (a, b, tag) = match kind {
                Mark::Cap(bead) => (bead.rough, bead.skew, 0.),
                Mark::Wake(fade) => (fade, 0., 1.),
                Mark::Rain(fade) => (fade, 0., 2.),
            };
            marks.push([x * scale, y * scale, radius * scale, slope, stretch, a, b, tag]);
        });
        marks
    }

    pub(super) fn frame(&mut self, seconds: f32) -> &[u8] {
        if self.advance(seconds) || self.pixels.is_empty() {
            let mut pixels = std::mem::take(&mut self.pixels);
            pixels.clear();
            pixels.resize(self.size[0] * self.size[1], [0; 4]);
            let scale = self.size[1] as f32 / H;
            self.marks(|x, y, radius, slope, stretch, kind| {
                paint(&mut pixels, self.size, scale, x, y, radius, slope, stretch, kind);
            });
            self.pixels = pixels;
        }
        bytemuck::cast_slice(&self.pixels)
    }
}

enum Mark<'a> {
    Cap(&'a Bead),
    Wake(f32),
    Rain(f32),
}

// R = water height, G = coverage, B = receding wet path, A = incident rain.
// Footprint distortion is fixed in the contact frame; no per-frame random wobble.
#[allow(clippy::too_many_arguments)]
fn paint(
    pixels: &mut [[u8; 4]],
    size: [usize; 2],
    scale: f32,
    x: f32,
    y: f32,
    r: f32,
    slope: f32,
    stretch: f32,
    mark: Mark,
) {
    let [w, h] = size;
    let (x, y, r) = (x * scale, y * scale, r * scale);
    let extent = r * stretch.max(1.) * 1.42 + 1.;
    let u0 = (x - extent) as usize;
    let v0 = (y - extent) as usize;
    let u1 = ((x + extent) as usize).min(w);
    let v1 = ((y + extent) as usize).min(h);
    let norm = (1. + slope * slope).sqrt().recip();
    let inv = norm / r.max(0.48);
    // Thin incident streaks can be tens of pixels long. Clip each scanline
    // to the slanted |u| <= 1.5 band before evaluating the exact footprint.
    // One extra pixel at either edge covers rounding of the projection.
    let half_band = 1.5 / inv + 1.;
    for j in v0..v1 {
        let dy = j as f32 + 0.5 - y;
        let (left, right) = if stretch > 2. {
            let center = x - slope * dy;
            (u0.max((center - half_band) as usize), u1.min((center + half_band) as usize))
        } else {
            (u0, u1)
        };
        for i in left..right {
            let dx = i as f32 + 0.5 - x;
            let mut u = (dx + slope * dy) * inv;
            let mut v = (dy - slope * dx) * inv / stretch;
            if u.abs() > 1.5 || v.abs() > 1.5 {
                continue;
            }
            let p = &mut pixels[j * w + i];
            match mark {
                Mark::Cap(b) => {
                    // The trailing shoulder pinches, the leading edge bulges.
                    // Two lobes and a skewed contact line break radial symmetry.
                    let bend = 0.38 * b.skew;
                    u += bend * (v * v - 0.22);
                    u *= 1. - (0.12 + 0.25 * b.rough) * v + 0.22 * b.skew * v * v;
                    v += (u * u - 0.27) * (b.rough - 0.5) * 0.62 + u * b.skew * 0.19;
                    let d = 1. - u * u - v * v + 0.09 * b.skew * (u * u - v * v) * u;
                    if d <= -0.45 {
                        continue;
                    }
                    let edge = (0.50 + d * r * 0.63).clamp(0., 1.) * r.min(1.);
                    let height = (d.max(0.) * 0.72 + d.max(0.).sqrt() * 0.28) * r * 22.;
                    p[0] = p[0].max(height as u8);
                    p[1] = p[1].max((255. * edge) as u8);
                }
                Mark::Wake(f) => {
                    let d = (1. - u * u - v * v).max(0.);
                    p[2] = p[2].max((d * f * 255.) as u8);
                }
                Mark::Rain(f) => {
                    let d = (1. - u * u - v * v).max(0.);
                    p[3] = p[3].max((d * f * 220.) as u8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagonal_motion_leaves_a_wake_but_pinned_water_stays_put() {
        let mut pane = Pane::new(640, 360);
        let fixed = Bead::new(130., 200., 1., &mut pane.rng);
        let mobile = Bead::new(650., 200., 8.5, &mut pane.rng);
        pane.beads.extend([fixed, mobile]);
        for _ in 0..8 {
            pane.step();
        }
        assert_eq!(pane.beads[0].x, fixed.x);
        assert_eq!(pane.beads[0].y, fixed.y);
        assert!(pane.beads[1].x < mobile.x && pane.beads[1].y > mobile.y);
        assert!(!pane.traces.is_empty());
    }

    #[test]
    fn irregular_contacts_are_not_interchangeable_discs() {
        let mut pane = Pane::new(64, 64);
        let mut b = Bead::new(32., 32., 7., &mut pane.rng);
        let mut footprint = |skew| {
            b.skew = skew;
            let mut pixels = vec![[0; 4]; 64 * 64];
            paint(
                &mut pixels,
                [64, 64],
                1.,
                32.,
                32.,
                7.,
                0.8,
                1.4,
                Mark::Cap(&b),
            );
            pixels.into_iter().map(|p| p[1] > 127).collect::<Vec<_>>()
        };
        let a = footprint(-0.95);
        let b = footprint(0.95);
        assert!(a.iter().zip(&b).filter(|(x, y)| x != y).count() > 30);
        assert!(!a.iter().eq(a.iter().rev()));
    }

    #[test]
    fn clipped_streaks_preserve_the_full_diagonal_footprint() {
        let (x, y, r, stretch) = (40.37, 38.93, 0.83, 27.);
        for slope in [-1.15_f32, 0.1, 0.94] {
            let mut pixels = vec![[0; 4]; 80 * 80];
            paint(&mut pixels, [80, 80], 1., x, y, r, slope, stretch, Mark::Rain(1.));
            let inv = (1. + slope * slope).sqrt().recip() / r;
            for (index, pixel) in pixels.iter().enumerate() {
                let dx = (index % 80) as f32 + 0.5 - x;
                let dy = (index / 80) as f32 + 0.5 - y;
                let u = (dx + slope * dy) * inv;
                let v = (dy - slope * dx) * inv / stretch;
                let expected = ((1. - u * u - v * v).max(0.) * 220.) as u8;
                assert_eq!(pixel[3], expected, "slope {slope}, pixel {index}");
            }
        }
    }

    #[test]
    fn touching_beads_coalesce_across_grid_boundaries() {
        let mut pane = Pane::new(640, 360);
        for (x, r) in [(21., 3.), (23., 4.)] {
            pane.beads.push(Bead::new(x, 15., r, &mut pane.rng));
        }
        pane.merge();
        assert_eq!(pane.beads.len(), 1);
        assert!((pane.beads[0].r.powi(3) - 91.).abs() < 0.001);
    }

    #[test]
    fn fixed_step_is_independent_of_render_cadence_and_freezes_on_pause() {
        let mut a = Pane::new(317, 191);
        let mut b = Pane::new(317, 191);
        a.frame(0.);
        b.frame(0.);
        for i in 1..12 {
            a.frame(i as f32 / HZ);
        }
        let wet = a.frame(0.2).to_vec();
        assert_eq!(a.frame(0.2), wet);
        assert_eq!(b.frame(0.2), wet);
        for c in 0..4 {
            assert!(wet.chunks_exact(4).any(|p| p[c] > 0));
        }
        for t in [0., 20., 21., 99999.] {
            a.frame(t);
        }
    }
}

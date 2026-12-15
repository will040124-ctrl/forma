//! A pair of reusable matte prints and a turntable sprite. No painting or
//! texture allocation on mouse movement, transport ticks or window resize.
use std::f32::consts::TAU;

pub(super) const W: usize = 1792;
pub(super) const H: usize = 928;
pub(super) const DISC: usize = 320;
type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let k = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

fn noise(x: usize, y: usize) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x517cc1b7) ^ (y as u32).wrapping_mul(0x9e3779b1);
    v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
    (v ^ (v >> 16)) as f32 / u32::MAX as f32 - 0.5
}

fn cut(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

fn dye(out: &mut [u8], col: Rgb, grain: f32, opacity: f32) {
    for i in 0..3 {
        out[i] = (col[i] + grain + 0.5) as u8;
    }
    out[3] = (opacity * 255. + 0.5) as u8;
}

// A ridge is a smooth density field cut with finer, asymmetrically spaced
// contours. Filtered edges keep the engraving legible at fractional DPI.
fn ridge(t: f32, spacing: f32, edge: f32) -> f32 {
    let u = (t + 0.5).rem_euclid(1.) - 0.5;
    let cut = (1. - u.abs() * spacing).max(0.);
    let emphasis = if (t.round() as i32).rem_euclid(6) == 0 {
        1.
    } else {
        0.48
    };
    cut * emphasis * edge
}

pub(super) fn field(day: bool) -> Vec<u8> {
    let (base, right, sea, edge, copper, mist) = if day {
        (
            [248., 246., 239.],
            [247., 246., 241.],
            [82., 136., 132.],
            [37., 108., 107.],
            [170., 107., 48.],
            [237., 206., 157.],
        )
    } else {
        (
            [16., 26., 31.],
            [22., 30., 35.],
            [38., 101., 107.],
            [119., 206., 200.],
            [249., 193., 118.],
            [118., 82., 59.],
        )
    };
    let mut data = vec![0u8; W * H * 4];
    // The field extends through the margins. Leave the library index quiet.
    for x in 0..W {
        let a = x as f32 / W as f32;
        let u = a / 0.72;
        let fade = 1. - cut((u - 0.75) / 0.27);
        let swell = (TAU * (0.86 * u - 0.035)).sin();
        let drift = (TAU * (u * 1.62 + 0.138)).sin();
        let fold = (TAU * (u * 2.15 - 0.20)).cos();
        let front = 0.81 - 0.52 * u - 0.061 * swell - 0.061 * drift + 0.068 * fold;
        let back = 0.36 + 0.30 * u - 0.108 * swell - 0.058 * drift;
        let seam = 0.65 - 0.29 * u + 0.092 * (TAU * (u + 0.112)).cos() - 0.086 * fold;
        let left = 0.58 + 0.42 * (u * TAU - 0.4).cos();
        for y in 0..H {
            let v = y as f32 / H as f32;
            let warp = (v - 0.5) * (v - 0.5) * 0.57 * fold;
            let t = (v - front + warp) / (0.245 + 0.104 * drift);
            let s = (v - back + warp) / (0.215 - 0.108 * fold);
            let g = (v - seam - warp) / (0.125 + 0.078 * swell);
            let a1 = cut(1. - t.abs() * 0.74);
            let a2 = cut(1. - s.abs() * 0.73);
            let a3 = cut(1. - g.abs() * 0.71);
            let mut ink = mix(base, mist, a3 * 0.46 + a2 * 0.20);
            ink = mix(ink, sea, 0.037 + 0.19 * a2 + 0.43 * a1);
            let roll = 0.5 + 0.5 * drift;
            let fine = ridge(s * 15. + 2.55 * s * s + 1.8 * fold, 7., a2);
            let deep = ridge(t * 17. - 4.2 * t * t + swell * 2.8, 7., a1);
            ink = mix(
                ink,
                edge,
                (fine * (0.17 + 0.36 * left) + deep * (0.88 - 0.23 * roll)).min(0.68),
            );
            let gilt = ridge(g * 8. + 2.1 * g * g, 8., a3);
            let crest = (1. - g.abs() * 92.).max(0.);
            ink = mix(
                ink,
                copper,
                (gilt * 0.90 + crest * 0.62) * (0.72 + 0.28 * roll),
            );
            let yfade = cut((v - 0.045) * 5.) * cut((0.86 - v) * 5.5);
            let center = cut(((u - 0.5) * 3.1).powi(2) + ((v - 0.5) * 3.7).powi(2));
            let tone = mix(base, right, cut((a - 0.45) * 3.));
            let col = mix(
                tone,
                ink,
                fade * (0.09 + 0.91 * yfade) * (0.33 + 0.67 * center),
            );
            let scatter = noise(x, y) * if day { 5. } else { 4. };
            dye(&mut data[(y * W + x) * 4..][..4], col, scatter, 1.);
        }
    }
    data
}

pub(super) fn disc() -> Vec<u8> {
    let mut data = vec![0u8; DISC * DISC * 4];
    for y in 0..DISC {
        for x in 0..DISC {
            let u = (x as f32 + 0.5) * 2. / DISC as f32 - 1.;
            let v = (y as f32 + 0.5) * 2. / DISC as f32 - 1.;
            let r = u.hypot(v);
            let angle = v.atan2(u);
            let spec = (angle + 0.94).cos().abs();
            let side = (angle - 0.54).cos().abs();
            let groove = (TAU * (r * 26. + 0.13 * (r * 44.).sin())).cos();
            let band = (r * 33.).sin();
            let f = (0.055 + 0.015 * band + 0.032 * groove)
                + (0.46 * spec.powi(12) + 0.21 * side.powi(14)) * (0.89 + 0.11 * groove);
            let vinyl = mix([6., 10., 14.], [190., 205., 208.], f);
            let brass = mix(
                [167., 94., 47.],
                [255., 220., 155.],
                0.46 - 0.3 * v + 0.16 * u + 0.075 * groove,
            );
            let col = match r {
                r if r > 0.982 => mix(
                    [33., 37., 39.],
                    [234., 219., 187.],
                    (0.22 - v * 0.19) + 0.58 * spec.powi(4),
                ),
                r if r > 0.950 => [10., 15., 17.],
                r if r > 0.938 || (0.411..0.424).contains(&r) => {
                    mix(vinyl, [245., 224., 179.], 0.29)
                }
                r if r > 0.42 => vinyl,
                r if r > 0.377 => mix(vinyl, [4., 8., 11.], 0.44),
                r if r > 0.366 => [255., 217., 154.],
                r if (0.256..0.27).contains(&r) => mix(brass, [105., 65., 31.], 0.32),
                _ => brass,
            };
            dye(
                &mut data[(y * DISC + x) * 4..][..4],
                col,
                noise(x, y) * 6.,
                1.,
            );
        }
    }
    data
}

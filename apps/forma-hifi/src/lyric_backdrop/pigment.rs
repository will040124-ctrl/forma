//! Artwork is sampled once by StageBackdropCache. Bake paper, pigment and
//! canvas tooth in the backdrop worker, never in a GPUI paint callback.
use super::StageBackdropMode::{self, *};
use gpui::{Hsla, Rgba, hsla, rgb};

pub(crate) fn mix(a: u32, b: u32, t: f32) -> u32 {
    let k = (t.clamp(0., 1.) * 256.) as u32;
    let rb = ((a & 0xff00ff) * (256 - k) + (b & 0xff00ff) * k) >> 8;
    let g = ((a & 0xff00) * (256 - k) + (b & 0xff00) * k) >> 8;
    (rb & 0xff00ff) | (g & 0xff00)
}

pub(crate) fn dye(album: [u32; 6], song: u64) -> [u32; 6] {
    // Keep the hue of the strongest swatch. A monochrome jacket gets a
    // restrained split tone instead of the undefined hue of neutral grey.
    let paints = album.map(|v| Hsla::from(rgb(v)));
    let mut key = paints[0];
    for c in paints {
        if c.s * (1. - (c.l - 0.5).abs()) > key.s * (1. - (key.l - 0.5).abs()) {
            key = c;
        }
    }
    let root = if key.s < 0.09 {
        ((song ^ (song >> 24)) % 997) as f32 / 997.
    } else {
        key.h
    };
    std::array::from_fn(|i| {
        let c = paints[i];
        let off = [0., -0.068, 0.048, 0.125, -0.12, 0.21][i];
        let h = if i == 0 {
            root
        } else if c.s < 0.09 || (c.h - root).abs() < 0.022 {
            root + off
        } else {
            c.h
        };
        let s = if key.s < 0.09 {
            0.32
        } else {
            c.s.clamp(0.48, 0.87)
        };
        let v: Rgba = hsla(
            h.rem_euclid(1.),
            s,
            [0.47, 0.33, 0.64, 0.56, 0.78, 0.48][i],
            1.,
        )
        .into();
        ((v.r * 255.) as u32) << 16 | ((v.g * 255.) as u32) << 8 | (v.b * 255.) as u32
    })
}
struct Rand(u64);
impl Rand {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / 16777216.
    }
}

fn rgba(v: u32) -> [u8; 4] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}
pub(crate) fn plate(
    mode: StageBackdropMode,
    tint: u32,
    album: [u32; 6],
    song: u64,
    w: u32,
    h: u32,
) -> Vec<u8> {
    if !matches!(mode, Travertine | Garden | Spectrum) {
        return super::atmosphere::type_paper(mode, tint, w, h);
    }
    let mut buf = vec![0; w as usize * h as usize * 4];
    if w == 0 || h == 0 {
        return buf;
    }
    let dye = dye(album, song);
    let mut rng = Rand(song ^ 0x87f3a012d2f4);
    let shift = rng.next() * 5.;
    let flip = rng.next() > 0.5;
    let scale = rng.next() * 0.55 + 0.75;
    let stone = mix(0xdbc6a4, dye[2], 0.11);
    let sky = mix(0x89b9de, dye[4], 0.26);
    let mut garden = Vec::new();
    if mode == Garden {
        garden.reserve(w as usize * h as usize);
    }
    for j in 0..h {
        let y = j as f32 / h as f32;
        let horizon = 0.675 + 0.021 * shift.sin();
        for i in 0..w {
            let u = i as f32 / w as f32;
            let x = if flip { 1. - u } else { u };
            let a = super::atmosphere::field(6. * x + shift, 4. * y);
            let b = super::atmosphere::field(21. * x + a, 15. * y + shift);
            let c = match mode {
                Travertine => {
                    let layer = x * 0.59 - y * 0.82 + 0.105 * a + 0.039 * b;
                    let v = (layer * 15. + shift).sin().abs();
                    let grain = super::atmosphere::field(130. * x, 230. * y + layer);
                    let stone = mix(stone, 0xfff9e9, 0.45 + 0.37 * a + 0.17 * b);
                    let vein = 0.20 / (1. + (v * 19.).powi(2)) + 0.08 * (1. - grain);
                    mix(
                        stone,
                        0x966542,
                        vein + if grain < 0.091 { 0.16 } else { 0. },
                    )
                }
                Spectrum => {
                    let bend = 1.52 * x + 0.43 * (y * 3.8 + shift).cos() + 0.18 * a;
                    let first = mix(dye[0], dye[1], bend);
                    let next = mix(dye[3], dye[5], y + 0.2 * b);
                    let col = mix(first, next, (y * scale + 0.28 * x + 0.12 * a).powi(2));
                    mix(
                        0x060713,
                        col,
                        0.16 + 0.16 * (bend * 4.).cos().abs() + 0.042 * b,
                    )
                }
                Garden => {
                    let light = 0.5 + 0.38 * (x * 3.5 + shift * 0.33).sin();
                    let cloud = (a * 0.70 + b * 0.30 - 0.36) * 1.6;
                    let air = mix(mix(sky, 0xffebd0, y * 1.38), 0xfffbee, cloud + 0.03);
                    let hill = horizon - 0.11 * a + 0.047 * (x * 7. + shift).sin();
                    let ground = horizon + 0.078 * (x * 4.7 + shift).sin() + 0.025 * b;
                    let mut color = if y < hill {
                        air
                    } else if y < ground {
                        mix(mix(0x71929a, 0x718674, b), 0xd5d5ae, a * 0.7)
                    } else {
                        let field = mix(0x4a805f, 0xcad16a, 0.60 * a + 0.26 * light + 0.21 * b);
                        mix(field, 0x3f7067, (y - ground) * 1.95 - 0.28 * a)
                    };
                    // Cypress silhouettes, clustered along the edge of a field.
                    for (k, dx, ht) in [(0., 0.093, 0.53), (1., 0.17, 0.37), (2., 0.90, 0.21)] {
                        let center = dx + 0.039 * (shift + k).cos() - 0.045 * (y - 0.43);
                        let distance = (x - center).abs();
                        let radius = (0.038 + 0.014 * b) * scale;
                        let f = (ground - y) / (ht * (0.94 + 0.12 * shift.cos()));
                        if f > 0.
                            && f < 1.
                            && distance
                                < radius
                                    * (1. - (f * 1.8 - 0.86).powi(2)).max(0.).sqrt()
                                    * (0.64 + 0.55 * b)
                        {
                            color = mix(0x164e58, 0x7d9a61, 0.58 * b + 0.24 * a);
                        }
                    }
                    let haze = (1. - ((x - 0.51) * 2.3).powi(2) - ((y - 0.48) * 3.5).powi(2))
                        .clamp(0., 1.);
                    color = mix(color, 0xfff5d4, haze * 0.56);
                    color = mix(color, dye[if y > ground { 3 } else { 4 }], 0.088);
                    garden.push(color);
                    color
                }
                _ => unreachable!(),
            };
            let n = (j * w + i) as usize * 4;
            buf[n..n + 4].copy_from_slice(&rgba(c));
        }
    }
    if mode == Garden {
        let scale = (w as f32 / 1024.).clamp(0.25, 1.6);
        // Scumble broken complementary colours with short, bristled strokes.
        for (pass, num) in [9500, 28000, 33000].into_iter().enumerate() {
            for _ in 0..num {
                let x = (rng.next() * w as f32) as i32;
                let y = (rng.next() * h as f32) as i32;
                let v = y as f32 / h as f32;
                let mut col = garden[(x + y * w as i32) as usize];
                let flower = v > 0.705 && rng.next() < 0.046 + (v - 0.70) * 0.28;
                let direction = if flower {
                    -1.1
                } else if v > 0.65 {
                    -0.78 + 0.57 * (x as f32 / w as f32 * 7. + shift).cos()
                } else {
                    0.21 * (x as f32 / w as f32 * 5. + shift).sin()
                };
                let len = scale * [23., 10., 5.][pass] * (0.40 + rng.next() * 0.85);
                let half = (scale * [7., 3.6, 1.6][pass] * (0.48 + rng.next() * 0.59)).max(1.);
                let angle = direction + (rng.next() - 0.5) * if flower { 2.7 } else { 1.16 };
                let (sy, sx) = angle.sin_cos();
                let pigments = [0xfff9e8, 0x818bcc, 0x7fc3b5, 0xf9bb93, 0xffeded, dye[4]];
                let pick = (rng.next() * 6.) as usize;
                col = if flower {
                    [0xeb5846, 0xffead8, 0xe97d60, 0xfac04e, 0xa983be, dye[0]][pick]
                } else {
                    mix(col, pigments[pick], rng.next() * 0.38)
                };
                let c = rgba(col);
                let half = half.ceil() as i32;
                for dv in -half..=half {
                    let l = (len
                        * (0.62 + 0.35 * rng.next() - 0.25 * (dv as f32 / half as f32).abs()))
                        as i32;
                    let opacity = 0.38 + rng.next() * 0.56;
                    for du in -l..=l {
                        let ix = x + (du as f32 * sx - dv as f32 * sy).round() as i32;
                        let iy = y + (du as f32 * sy + dv as f32 * sx).round() as i32;
                        if ix < 0 || iy < 0 || ix >= w as i32 || iy >= h as i32 {
                            continue;
                        }
                        let idx = (ix + iy * w as i32) as usize * 4;
                        for k in 0..3 {
                            let old = buf[idx + k] as f32;
                            buf[idx + k] = (old + (c[k] as f32 - old) * opacity) as u8;
                        }
                    }
                }
            }
        }
    }
    for (i, p) in buf.chunks_exact_mut(4).enumerate() {
        let tooth = if mode == Garden {
            ((i % w as usize) % 3) as f32 * 2.6 - 2.6
        } else {
            0.
        };
        let noise =
            tooth + (rng.next() + rng.next() - 1.) * if mode == Spectrum { 7. } else { 14. };
        for c in &mut p[..3] {
            *c = (*c as f32 + noise).clamp(0., if mode == Spectrum { 99. } else { 255. }) as u8;
        }
    }
    buf
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_swatches_and_song_both_change_the_print() {
        let warm = [0x912219, 0x6530aa, 0xff7d32, 0xc60f5c, 0xffd0bf, 0x312345];
        let cool = [0x197389, 0x4864c0, 0x50bb80, 0x549ace, 0xabcde5, 0xcfccfa];
        for mode in [Travertine, Garden, Spectrum] {
            let image = |colors: [u32; 6], id| plate(mode, colors[2], colors, id, 128, 72);
            let a = image(warm, 32);
            assert_eq!(a, image(warm, 32));
            assert_ne!(a, image(cool, 32));
            assert_ne!(a, image(warm, 33));
            let mut lum = 0f64;
            for j in 24..44 {
                for i in 40..88 {
                    let k = (j * 128 + i) * 4;
                    lum +=
                        0.2126 * a[k] as f64 + 0.7152 * a[k + 1] as f64 + 0.0722 * a[k + 2] as f64;
                }
            }
            lum /= 960.;
            if mode == Spectrum {
                assert!(lum < 96.);
            } else {
                assert!(lum > 153., "{mode:?} {lum}");
            }
        }
    }
    #[test]
    fn grey_and_missing_covers_are_stable_and_chromatic() {
        assert_ne!(dye([0x737373; 6], 1), dye([0x737373; 6], 227));
        for col in [0, 0x737373, 0xffffff] {
            let d = dye([col; 6], 8);
            assert_ne!(d[0], d[1]);
            assert_eq!(d, dye([col; 6], 8));
        }
    }
}

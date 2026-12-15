//! One grain plate is baked when artwork or size changes. The moving light
//! is painted directly on the GPU, clipped to the same shape as the player.
//! The motion is a function of the playhead, including gaps and reverse seeks.
use super::*;
use crate::lyrics_page::LoadedLyrics;

#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub(crate) struct Light {
    seconds: f32,
    sweep: f32,
    accent: f32,
    air: f32,
}

fn smooth(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

impl Light {
    pub(crate) fn at(lyrics: Option<&LoadedLyrics>, now: f64, reduced: bool) -> Self {
        if reduced || !now.is_finite() {
            return Self::default();
        }
        let t = now as f32;
        let mut sweep = 0.18 * (0.31 * t).sin();
        let mut accent = 0.;
        let mut air = 0.;
        if let Some(lyrics) = lyrics
            && !lyrics.lines.is_empty()
        {
            let index = lyrics.active(now + 0.19).unwrap_or(0);
            let l = &lyrics.lines[index];
            let orient = |i: usize| (i as f32 * 2.32 + 0.48).cos();
            let lag = (now - l.start) as f32;
            let span = ((l.end - l.start) as f32 * 0.45).clamp(0.42, 1.22);
            let fraction = smooth((lag + 0.19) / span);
            let previous = orient(index.saturating_sub(1));
            let next = orient(index);
            let beat = lyrics.progress(index, now);
            sweep += previous + (next - previous) * fraction;
            accent = (1. - smooth(lag.abs() / 0.65)) * smooth((lag + 0.19) / 0.26);
            air = (std::f32::consts::PI * beat).sin() * (if l.is_chorus { 1. } else { 0.63 });
        }
        Self {
            seconds: t,
            sweep,
            accent,
            air,
        }
    }

    pub(crate) fn layer(self, mode: StageBackdropMode, radius: Pixels) -> AnyElement {
        let t = self.seconds;
        let s = self.sweep;
        let e = self.accent;
        let a = self.air;
        let deg = (t * 0.25).sin();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let mut wash = |angle: f32, rgb24: u32, opacity: f32, start: f32, end: f32| {
                    if opacity <= 0.001 {
                        return;
                    }
                    let ink = Hsla::from(rgb(rgb24));
                    let gradient = linear_gradient(
                        angle.rem_euclid(360.),
                        linear_color_stop(ink.opacity(opacity), start),
                        linear_color_stop(ink.opacity(0.), end),
                    );
                    forma_ui::paint_squircle_fill(
                        window,
                        bounds,
                        f32::from(radius),
                        CONTINUOUS_RECT_SMOOTHNESS,
                        gradient,
                    );
                };
                use StageBackdropMode::*;
                match mode {
                    Newsprint => {
                        // Two moving planes sharing a knife-edge crease.
                        let edge = 0.27 + s * 0.167;
                        let angle = 114. + deg * 6. + s * 8.;
                        wash(angle, 0x735138, 0.125 + 0.044 * a, edge - 0.19, edge);
                        wash(
                            angle + 180.,
                            0xfffaf3,
                            0.54,
                            1. - edge - 0.001,
                            1. - edge + 0.002,
                        );
                        wash(angle + 180., 0xa68462, 0.21, 0.024, 0.17 - s * 0.081);
                        wash(
                            angle - 8.,
                            0xa87542,
                            0.057,
                            edge * 0.55,
                            edge * 0.55 + 0.003,
                        );
                    }
                    Midnight => {
                        // A slow indigo to blue transit; starlight stays warm.
                        wash(
                            143. + 13. * s,
                            0x583670,
                            0.37 + 0.098 * a,
                            -0.03,
                            0.49 + 0.27 * s,
                        );
                        wash(
                            302. - 12. * s,
                            0x215284,
                            0.46 + 0.08 * e,
                            0.,
                            0.49 - 0.26 * s,
                        );
                        wash(32. + deg * 25., 0x01051a, 0.55, 0.02, 0.57);
                    }
                    Duotone => {
                        // Two sides of a passing darkroom shutter.
                        let axis = 104. + 4. * deg;
                        let edge = 0.21 + 0.17 * s;
                        wash(axis, 0xdf2a1a, 0.57 + 0.17 * e, edge - 0.3, edge + 0.05);
                        wash(axis, 0xff5534, 0.20 + 0.1 * a, edge - 0.12, edge);
                        wash(
                            axis + 180.,
                            0x03030b,
                            0.75,
                            0.22 - edge * 0.42,
                            0.36 - edge * 0.35,
                        );
                        wash(
                            axis + 180.,
                            0xfd3a11,
                            0.67 + 0.15 * a,
                            -0.05,
                            0.22 - 0.12 * s,
                        );
                    }
                    Aqua => {
                        // The actual horizon follows the shot. This plate carries
                        // only the high sky, so cuts never leave a second seam.
                        wash(176. + 8. * s, 0x020921, 0.55, 0., 0.53);
                        wash(336. + 9. * s, 0x007d85, 0.19 + 0.04 * a, 0.08, 0.57);
                    }
                    Garden => {
                        wash(
                            141. + 18. * deg,
                            0xfff5d2,
                            0.22 + 0.07 * a,
                            0.04,
                            0.44 + 0.14 * s,
                        );
                    }
                    Travertine => {
                        wash(
                            49. + 6. * deg,
                            0xbb9764,
                            0.17 + 0.06 * e,
                            0.,
                            0.44 + 0.12 * s,
                        );
                    }
                    Spectrum => {
                        wash(175. + 18. * s, 0x090512, 0.38, 0.12, 0.49 + 0.09 * a);
                    }
                    Resonance => {
                        let rotation = 13. * deg + 6. * s;
                        wash(
                            139. + rotation,
                            0x254987,
                            0.62 + 0.11 * a,
                            -0.09,
                            0.58 + 0.14 * s,
                        );
                        wash(
                            316. + rotation,
                            0x23616c,
                            0.51 + 0.12 * e,
                            0.,
                            0.47 - 0.18 * s,
                        );
                        wash(219. - rotation, 0x070617, 0.66, 0.04, 0.49 + 0.09 * a);
                    }
                    _ => {}
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element()
    }
}

// Integer hashing keeps grain stationary across seeks, devices and frames.
#[inline]
fn noise(x: u32, y: u32) -> f32 {
    let mut h = (x.wrapping_mul(0xa8c92117)) ^ y.wrapping_mul(0xb46c8aa3);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846ca68b);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

#[inline]
pub(super) fn field(x: f32, y: f32) -> f32 {
    // The added offset keeps cell indices positive for the warped domain.
    let x = x + 191.;
    let y = y + 193.;
    let (i, j) = (x as u32, y as u32);
    let (s, t) = (smooth(x.fract()), smooth(y.fract()));
    let a = mix_value(noise(i, j), noise(i + 1, j), s);
    let b = mix_value(noise(i, j + 1), noise(i + 1, j + 1), s);
    mix_value(a, b, t)
}

#[inline]
fn mist(x: f32, y: f32) -> f32 {
    let a = field(x, y);
    let b = field(x * 1.58 - y * 1.3 + 1.45, x * 1.3 + y * 1.58);
    let c = field(x * 3.91 + y * 1.26, x * 1.26 - y * 3.91);
    let d = field(x * 7.32 + 4.81, y * 8.64 + 3.29);
    a * 0.52 + b * 0.26 + c * 0.14 + d * 0.08
}

pub(crate) fn type_paper(mode: StageBackdropMode, tint: u32, width: u32, height: u32) -> Vec<u8> {
    use StageBackdropMode::*;
    if matches!(mode, Travertine | Garden | Spectrum) {
        return super::pigment::plate(mode, tint, [tint; 6], 0, width, height);
    }
    let (base, light, mix, grain) = match mode {
        Newsprint => (0xd6cfc3, 0xfffdf6, 0.021, 8.6),
        Midnight => (0x01051a, 0x305590, 0.087, 4.4),
        Duotone => (0x0d0815, 0xc0312e, 0.044, 9.2),
        Aqua => (0x040b20, 0x106178, 0.027, 9.0),
        Coast => (0x0a1a3b, 0x355e63, 0., 3.5),
        Resonance => (0x05091a, 0x14676e, 0.054, 3.5),
        _ => unreachable!("typographic stages only"),
    };
    let a = hex_to_raw_vec4(base, 1.);
    let b = mix_vec4(hex_to_raw_vec4(light, 1.), hex_to_raw_vec4(tint, 1.), mix);
    let mut rgba = vec![0; width as usize * height as usize * 4];
    if width == 0 {
        return rgba;
    }
    let (lo, hi) = if mode == Newsprint {
        (201., 255.)
    } else {
        (0., 99.)
    };
    for (iy, row) in rgba.chunks_exact_mut(width as usize * 4).enumerate() {
        let y = iy as f32 / height as f32;
        let dy = y - 0.47;
        for (ix, dst) in row.chunks_exact_mut(4).enumerate() {
            let x = ix as f32 / width as f32;
            let dx = x - 0.51;
            let n = noise(ix as u32, iy as u32);
            let speck = noise(ix as u32 + 802, iy as u32 + 541);
            let mut grit = (n + speck - 1.) * grain;
            let mut bloom = [0.; 3];
            let tone = match mode {
                Newsprint => {
                    // Sparse, slanted kozo fibres and several burnished folds.
                    let fibre = field(x * 58., y * 630. + x * 88.);
                    let fleck = field(x * 201. - y * 59., y * 44.);
                    grit += 2.9 * (fibre - 0.5) + 1.6 * (fleck - 0.5);
                    if fibre > 0.84 && fleck < 0.27 {
                        grit -= 11.;
                    }
                    let seam = x + 0.294 * y;
                    let r = (seam - 0.903).abs();
                    let fold = if seam > 0.903 {
                        0.36 * (1. - smooth(r / 0.118))
                    } else {
                        -0.14 * (1. - smooth(r / 0.25))
                    };
                    let wrinkle = if x - 0.68 * y > 0.525 { 0.17 } else { 0. };
                    0.845 - 0.55 * (dx * dx + dy * dy) + 0.09 * (field(9. * x, 6. * y) - 0.5)
                        - fold
                        - wrinkle
                }
                Midnight => {
                    // A slightly torn ribbon of galactic dust. The brighter
                    // point stars are vector-drawn, away from these grains.
                    let m = mist(x * 4.1, y * 2.70);
                    let d = dy + 0.67 * dx + 0.57 * (m - 0.48);
                    let cloud = mist(x * 8.1 + m, y * 5.4 + m);
                    let veil = 1. / (1. + d * d * 29.);
                    let halo = 1. / (1. + d * d * 6.);
                    let filaments = mist(x * 32. + cloud * 2., y * 18. + m * 2.);
                    let dust = veil * (0.22 + 0.96 * (filaments - 0.28).max(0.)) * cloud;
                    bloom = [dust * 45., dust * 17., dust * 11.];
                    if n > 0.9987 && speck > 0.2 {
                        grit += speck * (25. + 58. * halo);
                    }
                    0.043 + 0.27 * halo + 0.63 * dust
                }
                Duotone => {
                    let track = x + 0.268 * y;
                    let gate = 1. - smooth(((track - 0.99).abs()) / 0.185);
                    let falloff = 1. - smooth(0.07 + (1. - x) * 1.72);
                    let emulsion = field(x * 6.2 + 0.42 * y, y * 2.1);
                    let thin = (1. - smooth((track - 1.105).abs() * 520.)) * 0.56;
                    let scratch = if noise(ix as u32, 2048) > 0.997 && y < 0.83 && y > 0.13 {
                        3.
                    } else {
                        0.
                    };
                    grit += scratch;
                    bloom = [thin * 24., thin * 38., thin * 17.];
                    0.025 + 0.11 * emulsion + gate * 0.16 + falloff * 0.276 + thin * 0.26
                }
                Coast => {
                    let horizon = 1. - (y - 0.68).abs() * 1.45;
                    let glint = field(16. * x, 165. * y);
                    if y < 0.68 { horizon * 0.92 } else { horizon * 0.48 + glint * 0.26 }
                }
                Aqua => {
                    let plume = mist(3.3 * x + 0.8 * y, 3.7 * y);
                    let wash = mist(8.6 * x + plume, 13. * y + 1.8 * plume);
                    let silk = field(14. * x + 2.5 * plume, 92. * y);
                    grit += 3. * (silk - 0.5);
                    let glow = (1. - 1.82 * (y - 0.59).abs()).max(0.);
                    0.06 + 0.60 * glow + 0.38 * (plume - 0.5) + 0.14 * wash
                }
                Resonance => {
                    let f = dy - (4.9 * x - 1.4).sin() * 0.234;
                    let g = dy + (4.8 * x - 0.32).sin() * 0.195;
                    let strand = 0.5 + 0.5 * (f * 310. + x * 14.).sin();
                    let film = 0.67 + 0.25 * field(x * 3., g * 34.) + 0.08 * strand;
                    let glint = 1. / (1. + (f * 16.).powi(2));
                    let violet = 1. / (1. + (g * 8.).powi(2));
                    bloom = [violet * 20., violet * 6., violet * 39.];
                    (0.059 + 0.28 / (1. + f * f * 24.) + 0.29 * glint) * film
                }
                _ => unreachable!(),
            };
            let color = mix_vec4(a, b, tone.clamp(0., 1.));
            for c in 0..3 {
                dst[c] = (255. * color[c] + grit + bloom[c] + 0.5).clamp(lo, hi) as u8;
            }
            dst[3] = 255;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics_page::LoadedLine;
    #[test]
    fn light_follows_phrasing_and_reduced_motion_is_still() {
        let lyrics = LoadedLyrics {
            word_timed: false,
            lines: (0..4)
                .map(|n| LoadedLine {
                    start: 2. * n as f64,
                    end: 2. * (n + 1) as f64,
                    ..Default::default()
                })
                .collect(),
        };
        let frame = |t| Light::at(Some(&lyrics), t, false);
        let a = frame(1.);
        let b = frame(3.);
        assert_ne!(a, b);
        assert_eq!(a, frame(1.));
        assert_eq!(
            Light::at(Some(&lyrics), 1., true),
            Light::at(Some(&lyrics), 3., true)
        );
        assert_eq!(Light::at(None, f64::NAN, false), Light::default());
        assert!((frame(1.80999).sweep - frame(1.81001).sweep).abs() < 0.015);
    }

    #[test]
    fn plates_have_unique_grain_and_do_not_shimmer() {
        let mut plates = Vec::new();
        for mode in StageBackdropMode::ALL
            .into_iter()
            .filter(|m| m.is_kinetic())
        {
            let bytes = type_paper(mode, 0xb35642, 93, 67);
            assert_eq!(bytes, type_paper(mode, 0xb35642, 93, 67));
            assert!(bytes.chunks_exact(4).any(|p| p != &bytes[..4]));
            assert!(!plates.contains(&bytes));
            plates.push(bytes);
        }
        assert_eq!(plates.len(), 9);
    }
}

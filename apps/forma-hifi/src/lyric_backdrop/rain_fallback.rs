//! Rain glass for machines without a working native layer or GPU readback.
//! The backdrop worker keeps a single dry plate and a small diffusion sample.
//! The moving pen uses the same R8 mask and coverage stamp as the native pane.
use super::{atmosphere::field, mix_value};
use forma_gpu::{BlurredBackdrop, NebbiaCover, NebbiaWipe};
use forma_scene::{Frame, Look};
use image::{Rgba, RgbaImage, imageops};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Default)]
pub(super) struct Glass(Option<Plate>);

struct Plate {
    size: [u32; 2],
    cover: Option<u64>,
    look: Look,
    rgba: Vec<u8>,
    blur: Arc<BlurredBackdrop>,
}

impl Glass {
    pub(super) fn render(
        &mut self,
        size: [u32; 2],
        cover: Option<NebbiaCover<'_>>,
        wipe: Option<NebbiaWipe<'_>>,
        score: Frame,
        playing: bool,
        stamps: &AtomicU64,
    ) -> (Vec<u8>, Arc<BlurredBackdrop>) {
        let stamp = cover.map(|art| art.stamp);
        // Freeze the weather during transport. Paused edits and seeks still
        // resample the score. Never key a still image on elapsed song time.
        let look = lighting(score);
        if self
            .0
            .as_ref()
            .is_none_or(|p| p.size != size || p.cover != stamp || (!playing && p.look != look))
        {
            let [w, h] = size;
            let city = lights(size, cover, look);
            let blur = Arc::new(BlurredBackdrop {
                width: city.width(),
                height: city.height(),
                stamp: stamps.fetch_add(1, Ordering::Relaxed),
                rgba: imageops::fast_blur(&city, 4.).into_raw(),
            });
            let mut rgba = imageops::resize(&city, w, h, imageops::FilterType::Triangle).into_raw();
            condensation(&mut rgba, size, look);
            self.0 = Some(Plate {
                size,
                cover: stamp,
                look,
                rgba,
                blur,
            });
        }
        let plate = self.0.as_ref().unwrap();
        let mut rgba = plate.rgba.clone();
        if let Some(pen) = wipe {
            write(&mut rgba, pen, look);
        }
        (rgba, plate.blur.clone())
    }
}

fn lighting(score: Frame) -> Look {
    let (a, b, t) = (score.from, score.to, score.mix[0]);
    let blend = |a: [f32; 4], b: [f32; 4]| std::array::from_fn(|i| mix_value(a[i], b[i], t));
    let mut look = if t < 0.5 { a } else { b };
    look.kind[3] = 0.;
    look.eye = blend(a.eye, b.eye);
    look.grade = blend(a.grade, b.grade);
    look.sun = blend(a.sun, b.sun);
    look.optics = blend(a.optics, b.optics);
    look.weather = blend(a.weather, b.weather);
    look.fog = blend(a.fog, b.fog);
    look.ink = blend(a.ink, b.ink);
    look
}

// Distant headlamps and their stretched reflections on wet asphalt. Sample
// this soft layer at quarter resolution and keep the pane itself sharp.
fn lights([width, height]: [u32; 2], art: Option<NebbiaCover<'_>>, look: Look) -> RgbaImage {
    const LAMPS: &[(f32, f32, f32, [f32; 3])] = &[
        (0.05, 0.64, 0.046, [154., 171., 186.]),
        (0.14, 0.45, 0.018, [255., 163., 88.]),
        (0.25, 0.53, 0.024, [93., 133., 163.]),
        (0.36, 0.64, 0.019, [221., 36., 29.]),
        (0.41, 0.64, 0.018, [209., 31., 19.]),
        (0.43, 0.38, 0.013, [241., 174., 97.]),
        (0.55, 0.60, 0.016, [178., 188., 195.]),
        (0.58, 0.65, 0.006, [234., 189., 99.]),
        (0.73, 0.52, 0.046, [72., 132., 182.]),
        (0.85, 0.45, 0.017, [217., 157., 91.]),
        (0.91, 0.62, 0.022, [173., 184., 191.]),
        (0.96, 0.62, 0.021, [165., 178., 186.]),
    ];
    let aspect = width as f32 / height as f32;
    let (w, h) = (width.div_ceil(4), height.div_ceil(4));
    let art = art
        .and_then(|src| RgbaImage::from_raw(src.width, src.height, src.rgba.to_vec()))
        .filter(|src| src.width() > 0 && src.height() > 0)
        .map(|src| imageops::fast_blur(&src, 5.));
    let zoom = look.eye[3].clamp(0.6, 2.4);
    RgbaImage::from_fn(w, h, |x, y| {
        let u = (x as f32 + 0.5) / w as f32;
        let v = (y as f32 + 0.5) / h as f32;
        let px = (u - 0.5) / zoom + 0.5 + look.eye[0] * 0.03;
        let py = (v - 0.5) / zoom + 0.5 + (look.eye[1] - 1.5) * 0.05;
        let haze = 0.5 + 0.5 * field(u * 5., v * 4.);
        let light = (1. - 1.8 * (v - 0.51).abs()).max(0.) * haze;
        let edge = 1. - (u - 0.5).abs().powi(2) * 1.4;
        let mut color = [20. + 64. * light, 32. + 85. * light, 43. + 95. * light];
        if let Some(art) = &art {
            let (aw, ah) = (art.width() as f32, art.height() as f32);
            let scale = (aw / aspect).min(ah);
            let src = art.get_pixel(
                (aw * 0.5 + (u - 0.5) * scale * aspect) as u32,
                (ah * 0.5 + (v - 0.5) * scale) as u32,
            );
            for i in 0..3 {
                color[i] = color[i] * 0.50 + src[i] as f32 * 0.49;
            }
        } else {
            let ripple = field(px * 19., py * 156.);
            for &(lx, ly, r, tint) in LAMPS {
                let radius = r * (0.85 + 0.2 * look.optics[0]);
                let dx = (px - lx) * aspect / radius;
                let dy = (py - ly) / radius;
                let d2 = dx * dx + dy * dy;
                let glow = 0.90 / (1. + 1.4 * d2 * d2) + 0.15 / (1. + 0.06 * d2);
                let reflection = if py > 0.69 {
                    let d = dx + 1.4 * (ripple - 0.5);
                    ripple * 0.52 * look.optics[1] / (1. + d * d + (py - 0.69) * 9.)
                } else {
                    0.
                };
                for i in 0..3 {
                    color[i] += tint[i] * (glow + reflection);
                }
            }
        }
        let mist = (look.weather[0] - 0.5) * 24. + (haze - 0.75) * 12.;
        let mut pixel = [255; 4];
        for i in 0..3 {
            let lit = (color[i] + mist) * edge * look.sun[3].sqrt() * look.grade[i] * look.grade[3];
            pixel[i] = mix_value(lit, look.fog[i] * 255., look.fog[3]) as u8;
        }
        Rgba(pixel)
    })
}

// A soft dark lens with an upper glint and a narrow caustic along its foot.
fn bead(rgba: &mut [u8], [w, h]: [u32; 2], x: f32, y: f32, radius: f32, stretch: f32, look: Look) {
    let r = radius.max(0.7);
    let ry = r * stretch.clamp(0.9, 2.);
    let tilt = (look.weather[1] * 0.36).clamp(-0.65, 0.65);
    let center = ((h - 1).min(y as u32) * w + (w - 1).min(x as u32)) as usize * 4;
    let sample = rgba.len() - 4 - center;
    let through: [u8; 3] = std::array::from_fn(|i| rgba[sample + i]);
    for j in (y - ry) as u32..((y + ry).ceil() as u32).min(h) {
        let v = (j as f32 + 0.5 - y) / ry;
        let cx = x - tilt * ry * v;
        for i in (cx - r) as u32..((cx + r).ceil() as u32).min(w) {
            let u = (i as f32 + 0.5 - cx) / r;
            let d = u * u + v * v;
            if d >= 1. {
                continue;
            }
            let gloss = ((u - look.sun[0] * 0.72).powi(2) + (v - look.sun[1] * 0.9).powi(2)) * 23.;
            let rim = (v - 0.38).max(0.) * d * 146.;
            let shine = (130. / (1. + gloss * gloss) + rim) * look.optics[1];
            let a = ((1. - d) * r).min(1.);
            let k = (j * w + i) as usize * 4;
            for c in 0..3 {
                let base = rgba[k + c] as f32;
                let lens =
                    mix_value(base, through[c] as f32, 0.4 * look.optics[2]) * (0.71 - 0.39 * d);
                rgba[k + c] = mix_value(base, lens + shine, a) as u8;
            }
        }
    }
}

fn condensation(rgba: &mut [u8], size: [u32; 2], look: Look) {
    let [w, h] = size;
    let mut state = 0x3a84_357bu32 ^ look.weather[3].to_bits();
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    };
    for pixel in rgba.chunks_exact_mut(4) {
        let grain = (random() - 0.5) * 7.;
        for c in &mut pixel[..3] {
            *c = (*c as f32 + grain) as u8;
        }
    }
    let slope = (look.weather[1] * 0.36).clamp(-0.65, 0.65);
    let wet = look.weather[2].clamp(0., 1.);
    for _ in 0..(w as f32 * 1.65 * wet) as usize {
        let x = random() * w as f32;
        let y = random() * h as f32;
        let r = (0.0019 + 0.008 * random().powi(6)) * h as f32;
        if r > 2.1 && random() < 0.43 {
            let length = r * (3. + random() * 18.);
            for j in 0..length as u32 {
                let dy = j as f32;
                if dy > y {
                    break;
                }
                let pos = (x + dy * slope + (dy * 0.15).sin() * 0.45) as u32;
                if pos >= w {
                    break;
                }
                let k = ((y as u32).min(h - 1).saturating_sub(j) * w + pos) as usize * 4;
                let opacity = 1. - dy / length;
                for c in &mut rgba[k..k + 3] {
                    *c = (*c as f32 * (1. - 0.26 * opacity)) as u8;
                }
            }
        }
        bead(rgba, size, x, y, r, 0.9 + 0.65 * random(), look);
    }
}

fn write(rgba: &mut [u8], pen: NebbiaWipe<'_>, look: Look) {
    let w = pen.width as usize;
    for (k, &alpha) in pen.mask.iter().enumerate() {
        if alpha == 0 {
            continue;
        }
        let t = alpha as f32 / 255.;
        let edge = 4. * t * (1. - t);
        let above = pen.mask[k.saturating_sub(w)] as f32;
        let below = pen.mask[(k + w).min(pen.mask.len() - 1)] as f32;
        let cheek = edge * (0.16 * (above - below) + 6.);
        for i in 0..3 {
            let bg = rgba[k * 4 + i] as f32;
            let cleared = bg * 0.24 + 3.;
            let pigment = look.ink[i] * 255.;
            let glyph = match look.kind[2] as u8 {
                1 => pigment,
                2 => bg + pigment,
                _ => cleared,
            };
            rgba[k * 4 + i] = (mix_value(bg, glyph, t * look.ink[3]) + cheek) as u8;
        }
    }
    let h = pen.height as f32;
    for drop in pen.extra_drops {
        let [x, y, r, stretch] = drop.shape;
        bead(
            rgba,
            [pen.width, pen.height],
            x * pen.width as f32,
            y * h,
            r * h,
            stretch,
            look,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn still_clock_ignores_playhead_but_reloads_themes_during_playback() {
        use crate::lyric_backdrop::night::Scene;
        use forma_scene::{Quality, Theme};

        let mut scene = Scene::default();
        let mut score = Frame::default();
        scene.configure(None, Quality::Eco, 0., 60., false, Some(score));
        assert!(scene.changed(true, true));
        let _ = scene.request();
        score.mix[3] += 1.;
        scene.configure(None, Quality::Eco, 1., 60., false, Some(score));
        assert!(!scene.changed(true, true));
        assert!(scene.changed(true, false));
        assert!(scene.changed(false, true));
        let theme = Theme::parse(br#"{"version":2,"name":"Mist","surface":"rain","duration":40,"shots":[{"at":0,"keys":[{"at":0,"wet":1},{"at":40}]}]}"#).unwrap();
        scene.configure(
            Some(Arc::new(theme)),
            Quality::Eco,
            1.,
            60.,
            false,
            Some(score),
        );
        assert!(scene.changed(true, true));
        let _ = scene.request();
        assert!(!scene.changed(true, true));
    }

    #[test]
    fn rain_still_is_textured_and_ink_does_not_burn_into_the_glass() {
        let mut glass = Glass::default();
        let stamps = AtomicU64::new(1);
        let score = Frame::default();
        let size = [320, 180];
        let (dry, sample) = glass.render(size, None, None, score, false, &stamps);
        assert_eq!(dry.len(), 320 * 180 * 4);
        assert_eq!((sample.width, sample.height), (80, 45));
        assert!(dry.chunks_exact(4).all(|p| p[3] == 255));
        let green = dry.chunks_exact(4).map(|p| p[1]);
        assert!(green.clone().max().unwrap() - green.min().unwrap() > 80);
        let mut mask = vec![0; 320 * 180];
        let center = 90 * 320 + 160;
        mask[center] = 255;
        let ink = NebbiaWipe {
            width: size[0],
            height: size[1],
            mask: &mask,
            extra_drops: &[],
            spotlight: [0.; 4],
        };
        let (written, same) = glass.render(size, None, Some(ink), score, true, &stamps);
        assert!(Arc::ptr_eq(&sample, &same));
        assert!(written[4 * center + 1] < dry[4 * center + 1]);
        let (clean, _) = glass.render(size, None, None, score, false, &stamps);
        assert!(clean == dry);
        assert_eq!(stamps.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn rain_plate_reacts_to_paused_scene_edits_cover_and_resize_but_not_transport_time() {
        let mut glass = Glass::default();
        let stamps = AtomicU64::new(1);
        let mut score = Frame::default();
        let size = [160, 96];
        let (first, sample) = glass.render(size, None, None, score, false, &stamps);
        score.from.kind[3] = 75.;
        let (_, later) = glass.render(size, None, None, score, false, &stamps);
        assert!(Arc::ptr_eq(&sample, &later));
        score.from.sun[3] = 0.3;
        let (_, playing) = glass.render(size, None, None, score, true, &stamps);
        assert!(Arc::ptr_eq(&sample, &playing));
        let (dimmed, paused) = glass.render(size, None, None, score, false, &stamps);
        assert!(dimmed != first);
        assert_ne!(paused.stamp, sample.stamp);
        let red = [255, 0, 0, 255].repeat(16 * 16);
        let blue = [0, 0, 255, 255].repeat(16 * 16);
        let cover = NebbiaCover {
            width: 16,
            height: 16,
            rgba: &red,
            stamp: 11,
        };
        let (warm, _) = glass.render(size, Some(cover), None, score, true, &stamps);
        let cover = NebbiaCover {
            rgba: &blue,
            stamp: 12,
            ..cover
        };
        let (cool, _) = glass.render(size, Some(cover), None, score, true, &stamps);
        let k = 4 * (48 * 160 + 80);
        assert!(warm[k] > cool[k] && warm[k + 2] < cool[k + 2]);
        let (portrait, _) = glass.render([96, 160], Some(cover), None, score, true, &stamps);
        assert!(portrait != cool);
        assert_eq!(stamps.load(Ordering::Relaxed), 6);
    }
}

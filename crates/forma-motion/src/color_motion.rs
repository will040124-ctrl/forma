//! Perceptual OKLCH color and palette spring motion.

use crate::{MotionPreset, MotionValue};
use std::f32::consts::PI;

fn srgb_to_linear(channel: u8) -> f32 {
    let s = f32::from(channel) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(linear: f32) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

fn linear_to_oklab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
    let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
    let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;
    let l_ = l.max(0.0).cbrt();
    let m_ = m.max(0.0).cbrt();
    let s_ = s.max(0.0).cbrt();
    [
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
    ]
}

fn oklab_to_hex(l: f32, a: f32, b: f32) -> u32 {
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;
    let r = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
    let g = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
    let bl = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;
    (u32::from(linear_to_srgb(r)) << 16)
        | (u32::from(linear_to_srgb(g)) << 8)
        | u32::from(linear_to_srgb(bl))
}

/// Interpolates between two `0xRRGGBB` sRGB colors along the shortest OKLCH arc.
pub fn blend_oklch_hex(from: u32, to: u32, t: f32) -> u32 {
    if !t.is_finite() || t <= 0.0 {
        return from;
    }
    if t >= 1.0 {
        return to;
    }
    let to_lch = |hex: u32| {
        let r = srgb_to_linear(((hex >> 16) & 0xff) as u8);
        let g = srgb_to_linear(((hex >> 8) & 0xff) as u8);
        let b = srgb_to_linear((hex & 0xff) as u8);
        let [l, a, b_lab] = linear_to_oklab(r, g, b);
        (l, a.hypot(b_lab), b_lab.atan2(a))
    };
    let (l0, c0, mut h0) = to_lch(from);
    let (l1, c1, mut h1) = to_lch(to);
    if c0 < 0.001 && c1 < 0.001 {
        let lum = l0 + (l1 - l0) * t;
        return oklab_to_hex(lum, 0.0, 0.0);
    }
    if c0 < 0.001 {
        h0 = h1;
    }
    if c1 < 0.001 {
        h1 = h0;
    }
    let hue = h0 + ((h1 - h0 + PI).rem_euclid(2.0 * PI) - PI) * t;
    let chroma = c0 + (c1 - c0) * t;
    let lum = l0 + (l1 - l0) * t;
    oklab_to_hex(lum, chroma * hue.cos(), chroma * hue.sin())
}

/// Spring-driven single color transition in perceptual OKLCH space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OklchColorMotion {
    from: u32,
    to: u32,
    mix: MotionValue,
}

impl OklchColorMotion {
    pub fn new(initial: u32) -> Self {
        Self {
            from: initial,
            to: initial,
            mix: MotionValue::new(1.0, MotionPreset::Gentle).with_bounded_spring(),
        }
    }

    pub fn retarget(&mut self, target: u32) {
        if target == self.to {
            return;
        }
        self.from = self.value();
        self.to = target;
        if self.mix.is_reduced() {
            self.mix.jump_to(1.0);
        } else {
            self.mix.jump_to(0.0);
            self.mix.retarget(1.0);
        }
    }

    pub fn jump_to(&mut self, color: u32) {
        self.from = color;
        self.to = color;
        self.mix.jump_to(1.0);
    }

    pub fn set_reduced(&mut self, reduced: bool) {
        self.mix.set_reduced(reduced);
        if reduced {
            self.from = self.to;
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        self.mix.step(dt)
    }

    pub fn value(&self) -> u32 {
        if self.mix.is_settled() {
            return self.to;
        }
        blend_oklch_hex(self.from, self.to, self.mix.value().clamp(0.0, 1.0))
    }

    pub fn target(&self) -> u32 {
        self.to
    }

    pub fn is_settled(&self) -> bool {
        self.mix.is_settled()
    }
}

/// Multi-stop perceptual OKLCH palette spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaletteMotion<const N: usize> {
    channels: [OklchColorMotion; N],
}

impl<const N: usize> PaletteMotion<N> {
    pub fn new(initial: [u32; N]) -> Self {
        Self {
            channels: std::array::from_fn(|i| OklchColorMotion::new(initial[i])),
        }
    }

    pub fn retarget(&mut self, targets: [u32; N]) {
        for (ch, target) in self.channels.iter_mut().zip(targets) {
            ch.retarget(target);
        }
    }

    pub fn jump_to(&mut self, targets: [u32; N]) {
        for (ch, target) in self.channels.iter_mut().zip(targets) {
            ch.jump_to(target);
        }
    }

    pub fn set_reduced(&mut self, reduced: bool) {
        for ch in &mut self.channels {
            ch.set_reduced(reduced);
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let mut active = false;
        for ch in &mut self.channels {
            active |= ch.step(dt);
        }
        active
    }

    pub fn values(&self) -> [u32; N] {
        std::array::from_fn(|i| self.channels[i].value())
    }

    pub fn is_settled(&self) -> bool {
        self.channels.iter().all(OklchColorMotion::is_settled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_motion_converges_and_preserves_neutral_gray() {
        let mid_gray = blend_oklch_hex(0x202020, 0xd0d0d0, 0.5);
        assert_eq!(mid_gray >> 16, mid_gray & 0xff);
        assert_eq!((mid_gray >> 8) & 0xff, mid_gray & 0xff);

        let mut motion = OklchColorMotion::new(0x1f3a93);
        motion.retarget(0xc83e4d);
        assert!(!motion.is_settled());
        for _ in 0..180 {
            motion.step(1.0 / 60.0);
        }
        assert!(motion.is_settled());
        assert_eq!(motion.value(), 0xc83e4d);
        assert!(!motion.step(1.0 / 60.0));
    }

    #[test]
    fn palette_motion_snaps_in_reduced_motion() {
        let mut pal = PaletteMotion::new([0x112233, 0x445566, 0x778899]);
        pal.set_reduced(true);
        pal.retarget([0xabcdef, 0x123456, 0xfedcba]);
        assert!(pal.is_settled());
        assert_eq!(pal.values(), [0xabcdef, 0x123456, 0xfedcba]);
    }
}

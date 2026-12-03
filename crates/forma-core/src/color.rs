//! Perceptually aware color utilities: sRGB <-> linear, Oklab interpolation.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl LinearRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub fn from_srgb8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: srgb_to_linear(r as f32 / 255.0),
            g: srgb_to_linear(g as f32 / 255.0),
            b: srgb_to_linear(b as f32 / 255.0),
            a: a as f32 / 255.0,
        }
    }

    pub fn from_srgb_hex(hex: u32, alpha: f32) -> Self {
        Self::from_srgb8(
            ((hex >> 16) & 0xff) as u8,
            ((hex >> 8) & 0xff) as u8,
            (hex & 0xff) as u8,
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    pub fn to_srgb8(self) -> [u8; 4] {
        [
            (linear_to_srgb(self.r.clamp(0.0, 1.0)) * 255.0).round() as u8,
            (linear_to_srgb(self.g.clamp(0.0, 1.0)) * 255.0).round() as u8,
            (linear_to_srgb(self.b.clamp(0.0, 1.0)) * 255.0).round() as u8,
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }

    pub fn luminance(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// `srgb_to_linear` for an 8-bit channel from a 256-entry table. Per-pixel
/// compositing loops call this millions of times; `powf` dominates otherwise.
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    use std::sync::OnceLock;
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| srgb_to_linear(i as f32 / 255.0)))[v as usize]
}

/// `linear_to_srgb` through a 4096-entry lerped table. The residual error is
/// far below one 8-bit step, so this is exact for image output.
pub fn linear_to_srgb_fast(c: f32) -> f32 {
    use std::sync::OnceLock;
    const N: usize = 4096;
    static LUT: OnceLock<Vec<f32>> = OnceLock::new();
    let lut = LUT.get_or_init(|| (0..=N).map(|i| linear_to_srgb(i as f32 / N as f32)).collect());
    if c <= 0.0 {
        return 0.0;
    }
    if c >= 1.0 {
        return 1.0;
    }
    let t = c * N as f32;
    let i = t as usize;
    let f = t - i as f32;
    lut[i] + (lut[i + 1] - lut[i]) * f
}

/// Oklab coordinates (Björn Ottosson, 2020).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

pub fn linear_to_oklab(c: LinearRgba) -> Oklab {
    let l = 0.412_221_47 * c.r + 0.536_332_55 * c.g + 0.051_445_995 * c.b;
    let m = 0.211_903_5 * c.r + 0.680_699_5 * c.g + 0.107_396_96 * c.b;
    let s = 0.088_302_46 * c.r + 0.281_718_85 * c.g + 0.629_978_7 * c.b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    Oklab {
        l: 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        a: 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        b: 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    }
}

pub fn oklab_to_linear(c: Oklab) -> LinearRgba {
    let l_ = c.l + 0.396_337_78 * c.a + 0.215_803_76 * c.b;
    let m_ = c.l - 0.105_561_346 * c.a - 0.063_854_17 * c.b;
    let s_ = c.l - 0.089_484_18 * c.a - 1.291_485_5 * c.b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    LinearRgba {
        r: 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        g: -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        b: -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        a: 1.0,
    }
}

/// Interpolates two colors in Oklab, keeping alpha linear.
pub fn oklab_mix(a: LinearRgba, b: LinearRgba, t: f32) -> LinearRgba {
    let t = t.clamp(0.0, 1.0);
    let oa = linear_to_oklab(a);
    let ob = linear_to_oklab(b);
    let mut out = oklab_to_linear(Oklab {
        l: oa.l + (ob.l - oa.l) * t,
        a: oa.a + (ob.a - oa.a) * t,
        b: oa.b + (ob.b - oa.b) * t,
    });
    out.a = a.a + (b.a - a.a) * t;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_roundtrip() {
        for v in [0u8, 1, 17, 128, 200, 255] {
            let linear = srgb_to_linear(v as f32 / 255.0);
            let back = (linear_to_srgb(linear) * 255.0).round() as i32;
            assert!((back - v as i32).abs() <= 1, "v={v} back={back}");
        }
    }

    #[test]
    fn oklab_roundtrip_gray() {
        let c = LinearRgba::new(0.2, 0.2, 0.2, 1.0);
        let back = oklab_to_linear(linear_to_oklab(c));
        assert!((back.r - 0.2).abs() < 1e-3);
        assert!((back.g - 0.2).abs() < 1e-3);
        assert!((back.b - 0.2).abs() < 1e-3);
    }

    #[test]
    fn oklab_mix_midpoint_is_plausible() {
        let black = LinearRgba::from_srgb_hex(0x000000, 1.0);
        let white = LinearRgba::from_srgb_hex(0xffffff, 1.0);
        let mid = oklab_mix(black, white, 0.5).to_srgb8();
        assert!(mid[0] > 90 && mid[0] < 165, "mid luma {}", mid[0]);
    }

    #[test]
    fn fast_transfer_matches_exact_within_one_step() {
        for v in 0..=255u8 {
            let exact = srgb_to_linear(v as f32 / 255.0);
            assert!((srgb_u8_to_linear(v) - exact).abs() < 1e-6);
        }
        for i in 0..=1000 {
            let c = i as f32 / 1000.0;
            let diff = (linear_to_srgb_fast(c) - linear_to_srgb(c)).abs() * 255.0;
            assert!(diff < 1.0, "c={c} diff={diff}");
        }
    }
}

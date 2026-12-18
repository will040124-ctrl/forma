//! Mix drafting inks once per view. Keep graphite legible on a light sheet
//! even when the two jacket swatches are very bright or nearly identical.
use super::*;
use crate::lyric_backdrop::pigment::mix;
use crate::visual::wcag_contrast_ratio as ratio;

#[derive(Clone, Copy)]
pub(super) struct Draft {
    pub paints: Pigments,
    pub focus: u32,
    pub guide: u32,
}

fn bounds(c: u32) -> (u32, u32) {
    let [r, g, b] = [16, 8, 0].map(|n| (c >> n) & 255);
    (r.min(g).min(b), r.max(g).max(b))
}

// Re-wet dark cover colours without losing their hue. Only the diluted
// wash uses these strong colours directly, never the lyric foreground.
fn tint(c: u32) -> u32 {
    let (lo, hi) = bounds(c);
    if hi - lo < 14 {
        return c;
    }
    let mut result = 0;
    for shift in [16, 8, 0] {
        let value = (((c >> shift) & 255) - lo) * 183 / (hi - lo) + 36;
        result |= value << shift;
    }
    mix(c, result, 0.66)
}

fn ink(colour: u32, base: u32, paper: u32, contrast: f32) -> u32 {
    let mut colour = colour;
    for _ in 0..10 {
        if ratio(colour, paper) >= contrast {
            return colour;
        }
        colour = mix(colour, base, 0.174);
    }
    base
}

impl Draft {
    pub fn from_cover(cover: [u32; 6]) -> Self {
        let source = Pigments::from_cover(cover);
        let mono = cover.iter().all(|&c| {
            let (lo, hi) = bounds(c);
            hi - lo < 14
        });
        let field = tint(source.field);
        let spot = if mono {
            0x656565
        } else {
            let (lo, hi) = bounds(source.spot);
            if hi - lo < 20 {
                mix(field, 0x222128, 0.42)
            } else {
                tint(source.spot)
            }
        };
        let stock = if mono { 0xf9f8f5 } else { 0xfffbed };
        let paper = mix(stock, field, 0.106);
        let graphite = if mono { 0x171717 } else { 0x161719 };
        let nib = ink(mix(graphite, field, 0.31), graphite, paper, 8.0);
        let focus = ink(field, graphite, paper, 5.25);
        let guide = ink(spot, graphite, paper, 5.8);
        Self {
            paints: Pigments {
                ink: nib,
                paper,
                field,
                spot,
            },
            focus,
            guide,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn either_pen_can_sign_a_sheet_even_on_extreme_covers() {
        for cover in [
            [0; 6],
            [0xffffff; 6],
            [0xffff00; 6],
            [0x0000ff; 6],
            [0x0efa2e; 6],
            [0x777777; 6],
            [0xed0031, 0xfdd65f, 0x0043aa, 0x203322, 0xef340a, 0x730581],
        ] {
            let d = Draft::from_cover(cover);
            for pen in [d.paints.ink, d.focus, d.guide] {
                assert!(ratio(pen, d.paints.paper) >= 5.);
            }
        }
        let red = Draft::from_cover([0xeb301f; 6]);
        let blue = Draft::from_cover([0x205abc; 6]);
        assert_ne!(red.paints.paper, blue.paints.paper);
        assert_ne!(red.focus, blue.focus);
        assert_ne!(red.paints.ink, blue.paints.ink);
    }
}

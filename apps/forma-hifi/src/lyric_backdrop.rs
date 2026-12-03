//! Track-specific lighting for the lyric stage. The renderer uses a handful
//! of native primitives and does not allocate a texture per song.

use gpui::{
    Bounds, ContentMask, Hsla, IntoElement, Pixels, Rgba, bounds, canvas, fill, linear_color_stop,
    linear_gradient, point, prelude::*, rgb, size,
};

#[derive(Clone, Copy)]
struct Composition {
    axis: f32,
    phase_offset: f32,
    reach: f32,
}

impl Composition {
    fn from_seed(seed: u64) -> Self {
        let sample = |shift: u32| ((seed >> shift) & 255) as f32 / 255.0;
        Self {
            axis: 70.0 + 240.0 * sample(0),
            phase_offset: std::f32::consts::TAU * sample(16),
            reach: 0.56 + 0.25 * sample(24),
        }
    }
}

const LOOP_SECONDS: f32 = 96.0;

#[derive(Clone, Copy)]
struct Flow {
    offset: [[f32; 2]; 2],
    reach: [f32; 2],
}

impl Composition {
    fn flow(self, seconds: f32) -> Flow {
        let phase = (seconds.rem_euclid(LOOP_SECONDS) / LOOP_SECONDS) * std::f32::consts::TAU;
        let first = 3.0 * phase + self.phase_offset;
        let second = 2.0 * phase - self.phase_offset;
        Flow {
            offset: [
                [0.23 * first.cos() + 0.05 * second.sin(), 0.17 * first.sin()],
                [
                    0.20 * second.sin(),
                    -0.19 * second.cos() + 0.05 * first.cos(),
                ],
            ],
            reach: [self.reach + 0.11 * second.cos(), 0.73 + 0.11 * first.sin()],
        }
    }
}

fn mix_value(from: f32, to: f32, mix: f32) -> f32 {
    from + (to - from) * mix
}

fn wash_region(area: Bounds<Pixels>, offset: [f32; 2]) -> Bounds<Pixels> {
    let (width, height) = (area.size.width, area.size.height);
    bounds(
        point(
            area.origin.x + width * (offset[0] - 0.38),
            area.origin.y + height * (offset[1] - 0.38),
        ),
        size(width * 1.76, height * 1.76),
    )
}

fn tint(color: u32, lightness: f32, opacity: f32) -> Hsla {
    let mut ink: Hsla = rgb(color).into();
    // Adjust exposure for readable lyrics and keep the hue and chroma
    // sampled from the actual artwork.
    ink.l = (lightness + (ink.l - 0.5) * 0.12).clamp(0.06, 0.98);
    ink.s = ink.s.min(0.74);
    ink.a = opacity;
    ink
}

pub fn lyric_accent(cover: u32, light_theme: bool) -> u32 {
    let tint = tint(cover, if light_theme { 0.31 } else { 0.75 }, 1.0);
    let rgb = Rgba::from(tint);
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(rgb.r) << 16) | (byte(rgb.g) << 8) | byte(rgb.b)
}

pub fn stage(
    from: u64,
    to: u64,
    mix: f32,
    colors: [u32; 3],
    light: bool,
    seconds: f32,
) -> impl IntoElement {
    let from = Composition::from_seed(from);
    let to = Composition::from_seed(to);
    let mix = mix.clamp(0.0, 1.0);
    let axis_delta = (to.axis - from.axis + 540.0).rem_euclid(360.0) - 180.0;
    let axis = from.axis + axis_delta * mix;
    let old = from.flow(seconds);
    let new = to.flow(seconds);
    canvas(
        |_, _, _| (),
        move |area, _, window, _| {
            let (pale, deep, middle, accent) = if light {
                (0.98, 0.71, 0.76, 0.91)
            } else {
                (0.29, 0.07, 0.35, 0.19)
            };
            let base = linear_gradient(
                axis,
                linear_color_stop(tint(colors[0], deep, 1.0), 0.0),
                linear_color_stop(tint(colors[2], pale, 1.0), 1.0),
            );
            window.paint_quad(fill(area, base));
            window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                window.with_unsnapped_paint(|window| {
                    for (index, (angle, color, lightness, alpha)) in [
                        (axis + 108.0, colors[1], middle, 0.58),
                        (axis + 242.0, colors[2], accent, 0.48),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let offset = std::array::from_fn(|component| {
                            mix_value(
                                old.offset[index][component],
                                new.offset[index][component],
                                mix,
                            )
                        });
                        let reach = mix_value(old.reach[index], new.reach[index], mix);
                        let wash = linear_gradient(
                            angle,
                            linear_color_stop(tint(color, lightness, alpha), 0.0),
                            linear_color_stop(tint(color, lightness, 0.0), reach),
                        );
                        window.paint_quad(fill(wash_region(area, offset), wash));
                    }
                });
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drift_loops_with_no_jump_in_position_or_velocity() {
        let composition = Composition::from_seed(0x3012_abc5_8615);
        let start = composition.flow(0.0);
        let end = composition.flow(LOOP_SECONDS);
        assert_eq!(start.offset, end.offset);
        assert_eq!(start.reach, end.reach);
        let before = composition.flow(LOOP_SECONDS - 0.01);
        let after = composition.flow(0.01);
        for (index, offset) in start.offset.iter().enumerate() {
            for component in 0..2 {
                let left = offset[component] - before.offset[index][component];
                let right = after.offset[index][component] - offset[component];
                assert!((left - right).abs() < 0.00002);
            }
        }
    }

    #[test]
    fn shading_preserves_grayscale_and_cover_hue() {
        for lightness in [0.14, 0.48, 0.90] {
            let gray = Rgba::from(tint(0x808080, lightness, 1.0));
            assert_eq!(gray.r, gray.g);
            assert_eq!(gray.g, gray.b);
            let cover: Hsla = rgb(0xbc502a).into();
            let shaded = tint(0xbc502a, lightness, 1.0);
            assert_eq!(shaded.h, cover.h);
        }
    }

    #[test]
    fn tracks_sharing_grayscale_art_keep_distinct_compositions() {
        let first = 0x0101_6050_4030;
        let second = 0x0000_9070_4120;
        let a = Composition::from_seed(first);
        let b = Composition::from_seed(second);
        assert_ne!(a.phase_offset, b.phase_offset);
        assert_ne!(a.reach, b.reach);
    }
}

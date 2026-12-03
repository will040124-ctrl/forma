//! A small analytical surface for cards that do not need live refraction.

use forma_core::color::LinearRgba;
use forma_material::AetherPreset;
use std::f32::consts::TAU;

use gpui::{
    Background, Corners, IntoElement, Rgba, canvas, fill, linear_color_stop, linear_gradient,
    prelude::*, px, rgb,
};

/// Lighting layers drawn with the platform renderer over one rounded shape.
/// No intermediate image, texture cache or secondary graphics device is needed.
#[derive(Clone, Copy)]
pub struct CardFinish {
    base: Background,
    light: Background,
    flow: Option<([u32; 3], f32, f32)>,
    light_theme: bool,
    base_opacity: f32,
    ambient_time: f32,
    gloss: f32,
    axis: f32,
    reflection: Option<(f32, f32)>,
}

impl CardFinish {
    pub fn from_preset(preset: AetherPreset, tint: u32, light_theme: bool) -> Self {
        Self::make(preset, [tint; 3], light_theme, false)
    }

    /// Uses the artwork's primary, secondary and highlight colors across the
    /// surface while keeping the preset's lighting direction and contrast.
    pub fn from_album_palette(preset: AetherPreset, colors: [u32; 3], light_theme: bool) -> Self {
        Self::make(preset, colors, light_theme, true)
    }

    fn make(preset: AetherPreset, colors: [u32; 3], light_theme: bool, artwork: bool) -> Self {
        let (light, shade, angle, tint_strength, gloss) = match (light_theme, preset) {
            (true, AetherPreset::Clear) => (0xfffefa, 0xe6ebe9, 152.0, 0.09, 0.73),
            (true, AetherPreset::Nebula) => (0xfaf7ff, 0xe3dcec, 146.0, 0.14, 0.61),
            (true, AetherPreset::Void) => (0xf0f1f4, 0xcfd6df, 161.0, 0.08, 0.36),
            (true, AetherPreset::Lumen) => (0xfffcf2, 0xece2cf, 150.0, 0.12, 0.75),
            (true, AetherPreset::Orbit) => (0xf4faf9, 0xd4e5e4, 132.0, 0.13, 0.58),
            (false, AetherPreset::Clear) => (0x25343c, 0x152025, 152.0, 0.08, 0.32),
            (false, AetherPreset::Nebula) => (0x393348, 0x242234, 146.0, 0.10, 0.36),
            (false, AetherPreset::Void) => (0x212a37, 0x131923, 161.0, 0.07, 0.23),
            (false, AetherPreset::Lumen) => (0x3e362d, 0x251e19, 150.0, 0.10, 0.35),
            (false, AetherPreset::Orbit) => (0x26424a, 0x1b282f, 132.0, 0.09, 0.28),
        };
        let strength = if artwork {
            tint_strength + 0.23
        } else {
            tint_strength
        };
        let tone = |hex, tint, weight| {
            let [r, g, b, _] = LinearRgba::from_srgb_hex(hex, 1.0)
                .lerp(LinearRgba::from_srgb_hex(tint, 1.0), weight)
                .to_srgb8();
            rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
        };
        let sheen = tone(
            if light_theme { 0xffffff } else { 0x829bad },
            colors[2],
            if artwork { 0.27 } else { 0.0 },
        );
        Self {
            base: linear_gradient(
                angle,
                linear_color_stop(tone(light, colors[2], strength * 0.62), 0.0),
                linear_color_stop(tone(shade, colors[1], strength), 1.0),
            ),
            light: linear_gradient(
                angle + 52.0,
                linear_color_stop(
                    Rgba {
                        a: if artwork { gloss * 0.50 } else { gloss },
                        ..if artwork {
                            tone(
                                if light_theme { 0xfffaf5 } else { 0x829bad },
                                colors[0],
                                0.36,
                            )
                        } else {
                            sheen
                        }
                    },
                    0.0,
                ),
                linear_color_stop(Rgba { a: 0.0, ..sheen }, 0.86),
            ),
            flow: None,
            base_opacity: 1.0,
            ambient_time: 0.0,
            gloss,
            axis: angle,
            reflection: None,
            light_theme,
        }
    }

    /// Blends full-surface color washes along independently drifting axes.
    pub fn with_album_flow(mut self, colors: [u32; 3], seconds: f32, strength: f32) -> Self {
        self.flow = Some((colors, seconds, strength.clamp(0.0, 1.0)));
        self
    }

    /// Transmit the underlying scene through the lighting layers. The normal
    /// is a signed, normalized pointer direction in the card's own space.
    pub fn with_glass(mut self, opacity: f32, normal: [f32; 2], reveal: f32) -> Self {
        self.base_opacity = opacity.clamp(0.0, 1.0);
        let x = normal[0].clamp(-1.0, 1.0);
        let y = normal[1].clamp(-1.0, 1.0);
        self.reflection = Some((124.0 + 29.0 * x - 17.0 * y + 18.0 * reveal,
            (0.56 + 0.25 * x + 0.12 * y).clamp(0.12, 0.94)));
        self
    }

    /// Set the scene time for the traveling reflection.
    pub fn with_ambient_light(mut self, seconds: f32) -> Self {
        self.ambient_time = seconds;
        self
    }

    pub fn into_element(self, radius: f32) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let corners = Corners::all(px(radius.max(0.0)));
                if let Some((colors, seconds, strength)) = self.flow {
                    let phase = seconds * TAU / 48.0;
                    let (neutral, dark, middle, light): (f32, f32, f32, f32) = if self.light_theme {
                        (0.87, 0.69, 0.79, 0.95)
                    } else {
                        (0.23, 0.13, 0.24, 0.36)
                    };
                    let grade = |color, target: f32| {
                        let mut tint: gpui::Hsla = rgb(color).into();
                        tint.l = neutral + (target - neutral) * strength;
                        tint.s = (tint.s * 1.24).min(0.73);
                        Rgba::from(tint)
                    };
                    let primary_axis = self.axis + 42.0 * phase.sin();
                    let primary = linear_gradient(
                        primary_axis,
                        linear_color_stop(grade(colors[2], light), 0.0),
                        linear_color_stop(grade(colors[0], dark), 1.0),
                    );
                    window.paint_quad(fill(bounds, primary.opacity(self.base_opacity)).corner_radii(corners));

                    let accent = grade(colors[1], middle);
                    let accent_axis = 275.0 + 54.0 * (phase + 1.2).sin();
                    let accent_end = 0.78 + 0.16 * (2.0 * phase - 0.3).cos();
                    let sweep = linear_gradient(
                        accent_axis,
                        linear_color_stop(
                            Rgba {
                                a: self.gloss * strength,
                                ..accent
                            },
                            0.0,
                        ),
                        linear_color_stop(Rgba { a: 0.0, ..accent }, accent_end),
                    );
                    window.paint_quad(fill(bounds, sweep.opacity(self.base_opacity)).corner_radii(corners));
                } else {
                    window.paint_quad(fill(bounds, self.base.opacity(self.base_opacity)).corner_radii(corners));
                }

                window.paint_quad(fill(bounds, self.light.opacity(self.base_opacity)).corner_radii(corners));
                if let Some((angle, extent)) = self.reflection {
                    let highlight = rgb(0xfffff9);
                    let phase = self.ambient_time * TAU / 32.0;
                    let angle = angle + 23.0 * phase.sin();
                    let extent = (extent + 0.14 * (phase + 0.8).cos()).clamp(0.12, 0.98);
                    let amount = self.gloss * if self.light_theme { 0.31 } else { 0.23 };
                    let edge_light = linear_gradient(angle,
                        linear_color_stop(highlight.opacity(amount), 0.0),
                        linear_color_stop(highlight.opacity(0.0), extent));
                    window.paint_quad(fill(bounds, edge_light).corner_radii(corners));
                }
            },
        )
        .size_full()
    }
}

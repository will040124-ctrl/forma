//! A small analytical surface for cards that do not need live refraction.

use forma_core::color::LinearRgba;
use forma_geometry::CONTINUOUS_RECT_SMOOTHNESS;
use forma_material::AetherPreset;
use std::f32::consts::TAU;

use gpui::{
    Background, IntoElement, Pixels, Rgba, Size, canvas, linear_color_stop, linear_gradient,
    prelude::*, rgb,
};

/// Express stops against the whole surface projection, even when GPUI
/// switches which dimension it uses to normalize the gradient axis.
pub fn projected_gradient_stops(size: Size<Pixels>, angle: f32, offset: [f32; 2], stops: [f32; 2]) -> [f32; 2] {
    let width = f32::from(size.width).max(1.0);
    let height = f32::from(size.height).max(1.0);
    let (sin, cos) = (angle - 90.0).to_radians().sin_cos();
    let longest = width.max(height);
    let (x, y) = (cos * width / longest, sin * height / longest);
    let extent = if x.abs() > y.abs() { width } else { height };
    let normalization = x.hypot(y) * extent;
    let span = (x.abs() * width + y.abs() * height) / normalization;
    let shift = (x * width * offset[0] + y * height * offset[1]) / normalization;
    stops.map(|stop| 0.5 + (stop - 0.5) * span + shift)
}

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
                let smoothness = CONTINUOUS_RECT_SMOOTHNESS;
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
                    let (sin, cos) = phase.sin_cos();
                    let primary_axis = self.axis + 16.0 * sin;
                    let [start, end] = projected_gradient_stops(
                        bounds.size, primary_axis, [0.16 * cos, 0.12 * sin], [-0.12, 1.12],
                    );
                    let primary = linear_gradient(
                        primary_axis,
                        linear_color_stop(grade(colors[2], light), start),
                        linear_color_stop(grade(colors[0], dark), end),
                    );
                    crate::paint_squircle_fill(
                        window,
                        bounds,
                        radius,
                        smoothness,
                        primary.opacity(self.base_opacity),
                    );

                    let accent = grade(colors[1], middle);
                    let (accent_sin, accent_cos) = (phase + 1.2).sin_cos();
                    let accent_axis = self.axis + 128.0 + 18.0 * accent_sin;
                    let accent_end = 0.91 + 0.10 * (2.0 * phase - 0.3).cos();
                    let [start, end] = projected_gradient_stops(
                        bounds.size, accent_axis, [0.34 * accent_sin, 0.24 * accent_cos], [-0.20, accent_end],
                    );
                    let sweep = linear_gradient(
                        accent_axis,
                        linear_color_stop(
                            Rgba {
                                a: self.gloss * strength,
                                ..accent
                            },
                            start,
                        ),
                        linear_color_stop(Rgba { a: 0.0, ..accent }, end),
                    );
                    crate::paint_squircle_fill(
                        window,
                        bounds,
                        radius,
                        smoothness,
                        sweep.opacity(self.base_opacity),
                    );
                } else {
                    crate::paint_squircle_fill(
                        window,
                        bounds,
                        radius,
                        smoothness,
                        self.base.opacity(self.base_opacity),
                    );
                }

                let mouse = window.mouse_position();
                let pointer_hover = bounds.contains(&mouse);
                let (ptr_nx, ptr_ny) = if pointer_hover {
                    let bw = f32::from(bounds.size.width).max(1.0);
                    let bh = f32::from(bounds.size.height).max(1.0);
                    let nx = ((f32::from(mouse.x) - f32::from(bounds.origin.x)) / bw * 2.0 - 1.0).clamp(-1.0, 1.0);
                    let ny = ((f32::from(mouse.y) - f32::from(bounds.origin.y)) / bh * 2.0 - 1.0).clamp(-1.0, 1.0);
                    (nx, ny)
                } else {
                    (0.0, 0.0)
                };

                crate::paint_squircle_fill(
                    window,
                    bounds,
                    radius,
                    smoothness,
                    self.light.opacity(self.base_opacity),
                );
                if let Some((angle, extent)) = self.reflection {
                    let highlight = rgb(0xfffff9);
                    let phase = self.ambient_time * TAU / 32.0;
                    let angle = angle + 23.0 * phase.sin() + ptr_nx * 24.0 - ptr_ny * 14.0;
                    let extent = (extent + 0.14 * (phase + 0.8).cos()).clamp(0.12, 0.98);
                    let [start, end] = projected_gradient_stops(bounds.size, angle, [0.0, 0.0], [0.0, extent]);
                    let amount = self.gloss * if self.light_theme { 0.31 } else { 0.23 }
                        + if pointer_hover { 0.05 } else { 0.0 };
                    let edge_light = linear_gradient(angle,
                        linear_color_stop(highlight.opacity(amount), start),
                        linear_color_stop(highlight.opacity(0.0), end));
                    crate::paint_squircle_fill(window, bounds, radius, smoothness, edge_light);
                }
                // Layer 2 specular top-edge bevel (gives Liquid Glass physical thickness)
                let bevel_alpha = self.base_opacity * if self.light_theme { 0.34 } else { 0.14 };
                let top_bevel = linear_gradient(
                    180.0,
                    linear_color_stop(rgb(0xffffff).opacity(bevel_alpha), 0.0),
                    linear_color_stop(rgb(0xffffff).opacity(0.0), 0.18),
                );
                crate::paint_squircle_fill(window, bounds, radius, smoothness, top_bevel);

                // Subtle bottom inner shade for floating glass depth
                let shade_alpha = self.base_opacity * if self.light_theme { 0.055 } else { 0.18 };
                let bottom_lip = linear_gradient(
                    0.0,
                    linear_color_stop(rgb(0x000000).opacity(shade_alpha), 0.0),
                    linear_color_stop(rgb(0x000000).opacity(0.0), 0.14),
                );
                crate::paint_squircle_fill(window, bounds, radius, smoothness, bottom_lip);

                let _ = pointer_hover;
            },
        )
        .size_full()
    }
}

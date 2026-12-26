//! One broad source above the left edge. A protruding shoulder catches
//! the light on that side, whereas a recess shades it. Keep the contact
//! shadow even when pressed; only the cast shadow depends on elevation.
use forma_material::{Porcelain, PorcelainShape};
use forma_theme::ControlPalette;
use gpui::{
    Bounds, BoxShadow, Canvas, Corners, Pixels, Rgba, Window, canvas, fill, linear_color_stop,
    linear_gradient, prelude::*, px, rgb,
};

pub(crate) fn blend(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn shadow(x: f32, y: f32, blur: f32, spread: f32, ink: Rgba) -> BoxShadow {
    BoxShadow::new(px(x), px(y), ink.into())
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

fn radius(b: Bounds<Pixels>, r: f32) -> Pixels {
    px(r.max(0.)).min(b.size.width / 2.).min(b.size.height / 2.)
}

fn lit_fill(b: Bounds<Pixels>, r: Pixels, from: Rgba, to: Rgba, w: &mut Window) {
    let gradient = linear_gradient(151., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
    // Inset shadows use circular radii. The app-wide superellipse default
    // would leave dark arcs inside the bevel at Windows fractional scale.
    w.paint_quad_with_corner_exponent(fill(b, gradient).corner_radii(r), 2.);
}

#[derive(Clone, Copy)]
pub(crate) struct Cap {
    pub base: Rgba,
    pub hover: f32,
    pub pressure: f32,
    pub opacity: f32,
}

impl Cap {
    pub fn neutral(p: ControlPalette) -> Self {
        let base = if p.is_dark() {
            blend(rgb(p.card), rgb(0x5b554d), 0.61)
        } else {
            blend(rgb(p.card), rgb(0xefece7), 0.79)
        };
        Self {
            base,
            hover: 0.,
            pressure: 0.,
            opacity: 1.,
        }
    }

    pub fn paint(self, b: Bounds<Pixels>, r: f32, w: &mut Window) {
        let shape = if b.size.width < b.size.height * 0.92 {
            PorcelainShape::Fader
        } else if r >= f32::from(b.size.height) * 0.43 {
            PorcelainShape::Command
        } else {
            PorcelainShape::Floating
        };
        let light = self.base.g >= 0.50;
        let control = Porcelain::new(shape, self.pressure, self.hover, self.opacity);
        if !forma_gpui::paint_porcelain(w, b, light, control) {
            self.surface(b, Corners::all(radius(b, r)), true, w);
        }
    }

    pub fn thumb(self, b: Bounds<Pixels>, w: &mut Window) {
        self.surface(b, Corners::all(radius(b, 99.)), true, w)
    }

    pub(super) fn joined(self, b: Bounds<Pixels>, first: bool, last: bool, w: &mut Window) {
        let outside = radius(b, 9.);
        let inside = radius(b, 2.15);
        let left = if first { outside } else { inside };
        let right = if last { outside } else { inside };
        let corners = Corners {
            top_left: left,
            bottom_left: left,
            top_right: right,
            bottom_right: right,
        };
        self.surface(b, corners, false, w);
    }

    fn surface(self, b: Bounds<Pixels>, radii: Corners<Pixels>, separate: bool, w: &mut Window) {
        if self.opacity < 0.002 || b.is_empty() {
            return;
        }
        let opacity = self.opacity.clamp(0., 1.);
        let pressure = self.pressure.clamp(0., 1.);
        let height = (1. + self.hover * 0.095) * (1. - 0.86 * pressure);
        let dark = (self.base.r + self.base.g * 2. + self.base.b) < 2.;
        let shade = if dark { rgb(0x0b0909) } else { rgb(0x423424) };
        let light = rgb(0xffffff);
        let small = b.size.height <= px(23.);
        let scale = if small { 0.76 } else { 1. };
        let reach = scale * height;
        // Separating these layers prevents the familiar dark perimeter of
        // a single, high-opacity shadow, especially on a pale background.
        if separate {
            w.paint_drop_shadows(
                b,
                radii,
                &[
                    shadow(
                        0.3,
                        0.7,
                        1.35,
                        -0.22,
                        shade.opacity(opacity * if dark { 0.39 } else { 0.24 }),
                    ),
                    shadow(
                        1.23 * reach,
                        2.45 * reach,
                        1.45 + 3.15 * reach,
                        -0.55 - 0.50 * reach,
                        shade.opacity(opacity * height * if dark { 0.47 } else { 0.245 }),
                    ),
                ],
            );
        }
        let base = blend(
            self.base,
            light,
            self.hover * if dark { 0.066 } else { 0.54 },
        );
        let from = blend(base, light, (if dark { 0.057 } else { 0.88 }) * height);
        let to = blend(base, shade, if dark { 0.105 } else { 0.043 });
        let gradient = linear_gradient(
            151.,
            linear_color_stop(from.opacity(opacity), 0.),
            linear_color_stop(to.opacity(opacity), 1.),
        );
        w.paint_quad_with_corner_exponent(fill(b, gradient).corner_radii(radii), 2.);
        let edge = if dark { 0.19 } else { 0.105 };
        let highlight = if dark { 0.19 } else { 0.84 };
        let light_edge = blend(light.opacity(highlight), shade.opacity(edge), pressure);
        let lower = blend(shade.opacity(edge), light.opacity(0.06), pressure);
        w.paint_inset_shadows(
            b,
            radii,
            &[
                shadow(
                    0.8,
                    1.15,
                    1.45 + pressure,
                    -0.18,
                    light_edge.opacity(opacity),
                )
                .inset(),
                shadow(-0.75, -1.15, 1.85, -0.23, lower.opacity(opacity)).inset(),
            ],
        );
    }
}

/// Paint a neutral, non-interactive cap. Supply the real control's press
/// progress, from resting (0) to down (1), for custom vector controls.
pub fn paint_keycap(b: Bounds<Pixels>, r: f32, p: ControlPalette, pressure: f32, w: &mut Window) {
    Cap {
        pressure,
        ..Cap::neutral(p)
    }
    .paint(b, r, w)
}

pub(crate) fn well(
    b: Bounds<Pixels>,
    r: f32,
    dark: bool,
    base: Rgba,
    strength: f32,
    w: &mut Window,
) {
    if b.is_empty() {
        return;
    }
    let r = radius(b, r);
    let radii = Corners::all(r);
    let shade = if dark { rgb(0x030505) } else { rgb(0x453727) };
    let light = rgb(0xffffff);
    let rim = light.opacity(if dark { 0.08 } else { 0.56 });
    w.paint_drop_shadows(b, radii, &[shadow(0.6, 1., 1.25, -0.25, rim)]);
    let from = blend(base, shade, if dark { 0.105 } else { 0.028 });
    let to = blend(base, light, if dark { 0.022 } else { 0.105 });
    lit_fill(b, r, from, to, w);
    w.paint_inset_shadows(
        b,
        radii,
        &[
            shadow(1., 1.7, 3.6, -0.42, shade.opacity(strength)).inset(),
            shadow(-0.65, -0.7, 2., -0.35, rim.opacity(0.62)).inset(),
        ],
    );
}

/// A single shallow recess shared by all options, with no individual frames.
pub fn paint_control_well(b: Bounds<Pixels>, r: f32, p: ControlPalette, w: &mut Window) {
    let dark = p.is_dark();
    let base = if dark {
        blend(rgb(p.card), rgb(p.canvas), 0.36)
    } else {
        blend(rgb(p.card), rgb(0xd2cbc1), 0.88)
    };
    well(b, r, dark, base, if dark { 0.3 } else { 0.11 }, w)
}

/// A shallow seat within an existing material. No second background.
pub fn instrument_panel(
    p: ControlPalette,
    radius: f32,
    material: forma_material::SurfaceMaterial,
) -> Canvas<()> {
    let profile = forma_material::SurfaceInset::instrument(!p.is_dark(), material);
    canvas(
        |_, _, _| {},
        move |b, _, w, _| forma_gpui::paint_surface_inset(w, b, radius, profile),
    )
    .absolute()
    .inset_0()
}

/// Freestanding ceramic sheet for hosts that have no surrounding shell.
/// Use instrument_panel for a group inside an existing surface.
pub fn control_panel(p: ControlPalette, r: f32) -> Canvas<()> {
    let finish =
        forma_material::SurfaceMaterialConfig::new(forma_material::SurfaceMaterial::CeramicMatte)
            .with_readability(1.);
    canvas(
        |_, _, _| {},
        move |b, _, w, _| forma_gpui::paint_surface_material(w, b, r, finish, p, None),
    )
    .absolute()
    .inset_0()
}

//! The raised edge and its shadow use the exact glyphs GPUI measured for the
//! foreground. That keeps font fallback, kerning and ellipses in register.
use crate::{ReliefMotion, relief::blend};
use forma_theme::ControlPalette;
use gpui::{
    App, Bounds, DecorationRun, Div, Element, ElementId, FontWeight, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Rgba, SharedString, TextLayout, Visibility, Window, div,
    point, prelude::*, px, rgb,
};

/// A command owns its whole legend's travel, including any surrounding icons.
pub(crate) fn relief_label(
    label: String,
    ink: u32,
    palette: ControlPalette,
    motion: ReliefMotion,
) -> impl IntoElement {
    div().min_w_0().truncate().child(Lettering {
        text: label.into(),
        ink,
        palette,
        motion,
        finish: Finish::Command,
    })
}

pub(super) fn rail_label(
    label: String,
    ink: u32,
    palette: ControlPalette,
    motion: ReliefMotion,
    reserve_width: bool,
) -> Div {
    let text = SharedString::from(label);
    // Leave paint room around descenders at the bottom of a full stroke.
    // The label stays centred within the fixed-height hit area.
    let visible = div().min_w_0().py(px(3.)).truncate().child(Lettering {
        text: text.clone(),
        ink,
        palette,
        motion,
        finish: Finish::Raised,
    });
    if !reserve_width {
        return visible;
    }
    // A fitted row or adjacent icon must not move when the weight changes.
    // The normal equal-width and sidebar paths need no extra measurement.
    let mut measure = div()
        .min_w_0()
        .py(px(3.))
        .overflow_hidden()
        .whitespace_nowrap()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text);
    measure.style().visibility = Some(Visibility::Hidden);
    div()
        .relative()
        .min_w_0()
        .max_w_full()
        .child(measure)
        .child(visible.absolute().inset_0().text_center())
}

pub(super) fn printed_label(label: String, palette: ControlPalette, motion: ReliefMotion) -> Div {
    div().min_w_0().truncate().child(Lettering {
        text: label.into(),
        ink: palette.text,
        palette,
        motion,
        finish: Finish::Printed,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Finish {
    Command,
    Raised,
    Printed,
}

struct Lettering {
    text: SharedString,
    ink: u32,
    palette: ControlPalette,
    motion: ReliefMotion,
    finish: Finish,
}

struct Bevel {
    upper: Rgba,
    lower: Rgba,
    shadow: Rgba,
}

fn bevel(dark: bool, hover: f32, depth: f32) -> Bevel {
    // A stroke passes through the plane of the glass on its way down. Let
    // the two facets disappear there, then light the opposite edge of the cut.
    let height = 1. - 2. * depth.clamp(0., 1.);
    let lift = height.max(0.);
    let edge = height.abs() * (1. + 0.22 * hover * lift);
    let light = rgb(0xfffcf4).opacity(edge * if dark { 0.17 } else { 0.68 });
    let shade = if dark { rgb(0x000105) } else { rgb(0x372c2a) };
    let contact = shade.opacity(edge * if dark { 0.43 } else { 0.145 });
    Bevel {
        upper: if height < 0. { contact } else { light },
        lower: if height < 0. { light } else { contact },
        shadow: shade.opacity(lift * (1. + hover) * if dark { 0.095 } else { 0.036 }),
    }
}

fn muted_ink(palette: ControlPalette, dark: bool, hover: f32, press: f32) -> Rgba {
    let rest = if dark { 0.33 } else { 0.19 };
    blend(
        rgb(palette.text_muted),
        rgb(palette.text),
        rest + 0.22 * hover + 0.23 * press,
    )
}

impl Element for Lettering {
    type RequestLayoutState = TextLayout;
    type PrepaintState = ();

    // The parent tab/button is the sole named accessibility target.
    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, TextLayout) {
        self.text.request_layout(id, inspector, w, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut TextLayout,
        w: &mut Window,
        cx: &mut App,
    ) {
        self.text.prepaint(id, inspector, bounds, layout, w, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut TextLayout,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        if bounds.is_empty() {
            return;
        }
        let lines = layout.line_layouts();
        let [line] = lines.as_slice() else {
            let _ = layout.paint_foreground(w, cx);
            return;
        };
        let line = &line.unwrapped_layout;
        let state = self.motion.pose();
        let palette = self.palette;
        let dark = palette.is_dark();
        let bevel = bevel(dark, state.hover, state.depth);
        let navigation = self.finish != Finish::Command;
        let ink = if navigation || self.ink == palette.text_muted {
            let muted = muted_ink(palette, dark, state.hover, state.press);
            if navigation {
                blend(muted, rgb(self.ink), state.selection)
            } else {
                muted
            }
        } else {
            rgb(self.ink)
        };
        // Keep the face on native device pixels at fractional Windows scales.
        // Only the horizontal component of the tiny bevel needs subpixel AA.
        let dy = if self.finish == Finish::Raised {
            w.pixel_snap(px(state.offset_y()))
        } else {
            px(0.)
        };
        let origin = bounds.origin + point(px(0.), dy);
        let align = w.text_style().text_align;
        let step = w.pixel_snap(px(0.72)).max(px(1. / w.scale_factor()));
        let line_height = layout.line_height();
        let mut paint = |x: f32, y: f32, color: Rgba| {
            if color.a < 0.002 {
                return;
            }
            let _ = line.paint(
                origin + point(step * x, step * y),
                line_height,
                align,
                Some(bounds.size.width),
                &[DecorationRun {
                    len: line.len as u32,
                    color: color.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                w,
                cx,
            );
        };
        // Color emoji carry their own pigment. Repainting a colored glyph
        // for each edge would leave a fully opaque copy on either side.
        if self.finish != Finish::Printed
            && !line
                .runs
                .iter()
                .any(|r| r.glyphs.iter().any(|g| g.is_emoji))
        {
            paint(0.75, 2., bevel.shadow);
            paint(0.25, 1., bevel.lower);
            paint(-0.25, -1., bevel.upper);
        }
        paint(0., 0., ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_theme::contrast_ratio;

    #[test]
    fn lettering_casts_a_shadow_only_above_the_surface() {
        for dark in [false, true] {
            let rest = bevel(dark, 0., 0.);
            let hover = bevel(dark, 1., 0.);
            let flush = bevel(dark, 1., 0.5);
            let selected = bevel(dark, 0., forma_material::Porcelain::LATCH);
            let pressed = bevel(dark, 1., 1.);
            assert!(rest.upper.r > rest.lower.r);
            assert!(hover.shadow.a > rest.shadow.a && rest.shadow.a > 0.);
            assert_eq!([flush.upper.a, flush.lower.a, flush.shadow.a], [0.; 3]);
            assert!(selected.upper.r < selected.lower.r);
            assert_eq!([selected.shadow.a, pressed.shadow.a], [0., 0.]);
            assert!(pressed.lower.a > selected.lower.a);
        }
    }

    #[test]
    fn muted_ink_remains_legible_before_the_hover_and_press_feedback() {
        for (palette, glass) in [
            (ControlPalette::LIGHT, 0xd3e1ed),
            (ControlPalette::DARK, 0x393e47),
        ] {
            let contrast = |hover, press| {
                let ink = muted_ink(palette, palette.is_dark(), hover, press);
                contrast_ratio(u32::from(ink) >> 8, glass)
            };
            assert!(contrast(0., 0.) >= 4.5);
            assert!(contrast(1., 0.) > contrast(0., 0.));
            assert!(contrast(1., 1.) >= contrast(1., 0.));
        }
    }
}

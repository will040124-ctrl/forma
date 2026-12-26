//! A short horizontal volume control. The index cut, pointer and stored
//! value all use the same centre, even on the narrowest dock.
use crate::{relief::Cap, support::well_finish};
use forma_material::SurfaceInset;
use forma_theme::{ControlPalette, contrast_ratio};
use gpui::{
    Background, Bounds, LineCap, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Window, fill,
    point, px, rgb, size,
};

const SLOT: f32 = 3.6;
const LEVEL: f32 = 1.9;
pub(crate) const PLAYER_GRIP: (f32, f32) = (11., 16.);

#[cfg(all(test, target_os = "windows"))]
mod sweep;

fn enamel(p: ControlPalette) -> u32 {
    // The same index must read on both a glaze and a translucent substrate.
    if contrast_ratio(p.accent, p.card).min(contrast_ratio(p.accent, p.canvas)) >= 4.5 {
        p.accent
    } else {
        p.text
    }
}

fn groove(b: Bounds<Pixels>, press: f32) -> Bounds<Pixels> {
    let w = f32::from(b.size.width);
    let h = f32::from(b.size.height);
    let center = b.center() + point(px(0.), px(0.035 * h * press));
    Bounds::centered_at(
        center,
        size(px((w * 0.135).min(1.6)), px((h * 0.4).min(8.))),
    )
}

// The straight sides of tiny quads are clipped at pixel centres on D3D.
// Moving a 1.485 dp mark would alternately show one and two full columns.
// A round-capped stroke preserves the same outer dimensions while allowing
// the anti-aliased fringe to travel across pixel boundaries.
fn paint_index(window: &mut Window, mark: Bounds<Pixels>, ink: impl Into<Background>) {
    let width = mark.size.width.min(mark.size.height);
    let end = point(px(0.), (mark.size.height - width) * 0.5);
    let mut stroke = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_cap: LineCap::Round,
        line_width: f32::from(width),
        ..Default::default()
    }));
    stroke.move_to(mark.center() - end);
    stroke.line_to(mark.center() + end);
    if let Ok(path) = stroke.build() {
        window.paint_path(path, ink);
    }
}

/// Paint a ceramic thumb at the supplied bounds, including its contact
/// shadow. The vertical incision stays centred on the indicated time or level.
pub fn paint_ceramic_thumb(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    palette: ControlPalette,
    hover: f32,
    press: f32,
) {
    if bounds.is_empty() {
        return;
    }
    let press = press.clamp(0., 1.);
    let hover = hover.clamp(0., 1.);
    let cap = Cap {
        pressure: press,
        hover,
        ..Cap::neutral(palette)
    };
    window.with_unsnapped_paint(|w| {
        // The ceramic light field already includes the shoulder and the cast.
        cap.paint(bounds, f32::from(bounds.size.width) * 0.36, w);
        let mark = groove(bounds, press);
        // A recessed cut catches the light only on the lower right lip.
        let lip = Bounds::new(mark.origin + point(px(0.34), px(0.52)), mark.size);
        let dark = palette.is_dark();
        let bounce = rgb(0xfffdf8).opacity(if dark { 0.33 } else { 0.91 });
        paint_index(w, lip, bounce);
        let ink = rgb(enamel(palette)).opacity(0.85 + 0.09 * hover);
        paint_index(w, mark, well_finish(ink, true));
    });
}

fn thumb(start: Point<Pixels>, width: f32, norm: f32) -> Bounds<Pixels> {
    let center = start + point(px(width * norm.clamp(0., 1.)), px(0.));
    Bounds::centered_at(center, size(px(PLAYER_GRIP.0), px(PLAYER_GRIP.1)))
}

pub(super) fn paint(
    window: &mut Window,
    start: Point<Pixels>,
    width: f32,
    norm: f32,
    palette: ControlPalette,
    hover: f32,
    press: f32,
) {
    if !width.is_finite() || width <= 0. || !norm.is_finite() {
        return;
    }
    paint_player_rail(window, start, width, Some(norm), palette, hover, press);
    paint_ceramic_thumb(window, thumb(start, width, norm), palette, hover, press);
}

/// Centre-to-centre length, with a round end on each side. A disabled or
/// empty transport can keep the channel without an active enamel segment.
pub(crate) fn paint_player_rail(
    window: &mut Window,
    start: Point<Pixels>,
    width: f32,
    ratio: Option<f32>,
    palette: ControlPalette,
    hover: f32,
    press: f32,
) {
    if !width.is_finite() || width <= 0. {
        return;
    }
    let channel = |length: Pixels, height: f32| {
        let radius = px(height * 0.5);
        Bounds::new(
            start - point(radius, radius),
            size(length + px(height), px(height)),
        )
    };
    window.with_unsnapped_paint(|w| {
        let mut slot = SurfaceInset::selector_channel(!palette.is_dark());
        if palette.is_dark() {
            // The dock can be nearly black. Return a little of the light on
            // the floor and far wall without outlining the entire channel.
            slot.floor = 0x777574;
            slot.coverage = 0.22;
            slot.reflection = 0.53;
            slot.occlusion = 0.59;
        }
        forma_gpui::paint_surface_inset(w, channel(px(width), SLOT), SLOT * 0.5, slot);
        if let Some(t) = ratio.filter(|t| t.is_finite() && *t > 0.) {
            let span = px(width * t.min(1.));
            let intensity = 0.86 + 0.08 * hover.clamp(0., 1.) + 0.06 * press.clamp(0., 1.);
            let ink = rgb(enamel(palette)).opacity(intensity);
            let level = fill(channel(span, LEVEL), well_finish(ink, false));
            w.paint_quad(level.corner_radii(px(LEVEL * 0.5)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slider::{THUMB, THUMB_RADIUS};

    #[test]
    fn full_travel_aligns_the_index_and_contains_the_shadow() {
        for width in [36., 98., 108., 312.] {
            let start = point(px(THUMB_RADIUS), px(17.));
            let travel = width - THUMB;
            for t in [0., 0.01, 0.25, 0.5, 0.98, 1.] {
                let cap = thumb(start, travel, t);
                let padding = cap.size.height * 0.2;
                assert!(cap.left() >= padding && cap.right() + padding <= px(width));
                for press in [0., 0.5, 1.] {
                    let cut = groove(cap, press);
                    assert!(cap.contains(&cut.origin) && cap.contains(&cut.bottom_right()));
                    let x = f32::from(cut.center().x - start.x);
                    assert!((x - t * travel).abs() < 0.0001);
                }
            }
        }
    }

    #[test]
    fn low_contrast_accents_use_the_palettes_readable_ink() {
        for mut p in [ControlPalette::LIGHT, ControlPalette::DARK] {
            p.accent = p.card;
            assert_eq!(enamel(p), p.text);
            p.accent = if p.is_dark() { 0xf6c091 } else { 0x25514b };
            assert_eq!(enamel(p), p.accent);
        }
    }

    #[gpui::test]
    fn smallest_dock_still_accepts_fine_steps_and_drags_to_both_stops(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::TactileSlider;
        use forma_theme::ControlMetrics;
        use gpui::{FocusHandle, Modifiers, MouseButton, div, prelude::*};
        use std::{cell::Cell, rc::Rc};

        struct Panel {
            focus: FocusHandle,
            drag: Rc<Cell<bool>>,
            value: f32,
        }
        impl Render for Panel {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let volume = TactileSlider::<Self>::new(
                    "compact-volume".into(),
                    self.value,
                    0.,
                    1.,
                    &self.focus,
                    self.drag.clone(),
                    |panel, value, _, cx| {
                        panel.value = value;
                        cx.notify();
                    },
                )
                .fill(true)
                .volume_fader()
                .step(0.01)
                .reduced_motion(true)
                .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx);
                div().w(px(36.)).child(volume)
            }
        }
        let (panel, win) = cx.add_window_view(|_, cx| Panel {
            focus: cx.focus_handle(),
            drag: Rc::new(Cell::new(false)),
            value: 0.,
        });
        win.update(|w, _| w.activate_window());
        win.run_until_parked();
        let at = |x| point(px(x), px(17.));
        let mods = Modifiers::default();
        let left = MouseButton::Left;
        win.simulate_mouse_down(at(1.), left, mods);
        win.simulate_mouse_move(at(35.), left, mods);
        win.update(|_, cx| assert_eq!(panel.read(cx).value, 1.));
        win.simulate_mouse_move(at(1.), left, mods);
        win.simulate_mouse_up(at(1.), left, mods);
        win.update(|_, cx| assert_eq!(panel.read(cx).value, 0.));
        win.simulate_keystrokes("right shift-right");
        win.update(|w, cx| {
            let p = panel.read(cx);
            assert!(p.focus.is_focused(w));
            assert!(!p.drag.get());
            assert!((p.value - 0.05).abs() < 0.0001);
        });
    }
}

//! A common thumb for the virtual list and free-form scroll area. The
//! caller owns the offset. Only the point grabbed on the thumb is retained.
use crate::{feedback::interaction, relief::{Cap, blend}, support::sub_id};
use forma_interaction::ScrollModel;
use forma_theme::ControlPalette;
use gpui::{
    App, Bounds, DispatchPhase, Div, ElementId, FocusHandle, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Stateful, Window, canvas, div, point,
    prelude::*, px, rgb, size,
};
use std::{cell::Cell, rc::Rc};

const TRACK_WIDTH: f32 = 10.;

#[derive(Clone, Copy)]
struct Track {
    height: f32,
    top: f32,
    length: f32,
}

impl Track {
    fn new(scroll: ScrollModel, height: f32) -> Self {
        let (top, length) = scroll.thumb(height, 28_f32.min(height * 0.8));
        Self { height, top, length }
    }

    // Clicking the track seeks by fraction. Grabbing the actual thumb
    // preserves the offset between the pointer and its leading edge.
    fn grab(self, y: f32) -> (f32, Option<f32>) {
        if (self.top..=self.top + self.length).contains(&y) {
            (y - self.top, None)
        } else {
            let ratio = (y / self.height).clamp(0., 1.);
            (ratio * self.length, Some(ratio))
        }
    }

    fn drag(self, y: f32, grip: f32) -> f32 {
        ((y - grip) / (self.height - self.length).max(f32::EPSILON)).clamp(0., 1.)
    }
}

pub(crate) fn scrollbar(
    id: &ElementId,
    scroll: ScrollModel,
    height: f32,
    palette: ControlPalette,
    reduced: bool,
    focus: &FocusHandle,
    seek: impl Fn(&Option<f32>, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let track = Track::new(scroll, height);
    let focus = focus.clone();
    let seek = Rc::new(seek);
    let outside = Rc::new(Cell::new(false));
    let held = outside.clone();
    div()
        .id(sub_id(id, "track"))
        .absolute()
        .right(px(2.))
        .top_0()
        .w(px(TRACK_WIDTH))
        .h(px(height))
        .cursor_pointer()
        .child(canvas(
            |b, w, _| w.insert_hitbox(b, HitboxBehavior::Normal).id,
            move |b, hit, w, _| {
                // A drag survives a rerender, moving outside the gutter and
                // even the release being consumed by an overlaid panel.
                let grip = w.with_global_id("grip".into(), |id, w| {
                    w.with_element_state(id, |old: Option<Rc<Cell<Option<f32>>>>, _| {
                        let grip = old.unwrap_or_default();
                        (grip.clone(), grip)
                    })
                });
                held.set(grip.get().is_some() && !hit.is_hovered(w));
                let down = grip.clone();
                let pressed = seek.clone();
                w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                    if phase != DispatchPhase::Bubble || e.button != MouseButton::Left || !hit.is_hovered(w) {
                        return;
                    }
                    focus.focus(w, cx);
                    let (anchor, ratio) = track.grab(f32::from(e.position.y - b.top()));
                    down.set(Some(anchor));
                    pressed(&ratio, w, cx);
                    cx.stop_propagation();
                });
                let moving = grip.clone();
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let Some(anchor) = moving.get() else { return };
                    if e.pressed_button != Some(MouseButton::Left) {
                        moving.set(None);
                        w.refresh();
                        return;
                    }
                    let ratio = track.drag(f32::from(e.position.y - b.top()), anchor);
                    seek(&Some(ratio), w, cx);
                });
                w.on_mouse_event(move |e: &MouseUpEvent, phase, w, _| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left && grip.take().is_some() {
                        w.refresh();
                    }
                });
            },
        ).absolute().inset_0())
        .child(interaction(false, reduced, move |b, state, w| {
            // A captured drag still holds this thumb when the pointer
            // crosses into the adjacent content.
            let hover = state.hover.max(f32::from(outside.get()));
            let width = px(if state.reduced { 4. } else { 4. + 1.5 * hover });
            let thumb = Bounds::new(
                point(b.center().x - width / 2., b.top() + px(track.top)),
                size(width, px(track.length)),
            );
            let mut cap = Cap::neutral(palette);
            cap.base = blend(cap.base, rgb(palette.text_muted), 0.58);
            cap.hover = hover;
            cap.pressure = state.press.max(f32::from(outside.get()));
            cap.opacity = 0.76 + 0.24 * hover;
            cap.thumb(thumb, w);
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScrollArea;
    use forma_theme::ControlMetrics;
    use gpui::{Context, FocusHandle, Render, TestAppContext};

    #[test]
    fn grab_keeps_the_exact_contact_point_and_track_clicks_seek_by_ratio() {
        let mut scroll = ScrollModel::new(100., 1_000.);
        scroll.scroll_to(450.);
        let track = Track::new(scroll, 100.);
        assert_eq!((track.top, track.length), (36., 28.));
        for y in [36., 40., 50., 63.] {
            let (grip, seek) = track.grab(y);
            assert_eq!(seek, None);
            assert_eq!(track.drag(y, grip), 0.5);
            assert_eq!(track.drag(-20., grip), 0.);
            assert_eq!(track.drag(120., grip), 1.);
        }
        let (grip, seek) = track.grab(75.);
        assert_eq!(seek, Some(0.75));
        assert_eq!(track.drag(75., grip), 0.75);
    }

    #[gpui::test]
    fn thumb_drag_survives_repaint_and_release_outside_the_gutter(cx: &mut TestAppContext) {
        struct View(FocusHandle, Rc<Cell<ScrollModel>>);
        impl Render for View {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                ScrollArea::<Self>::new(
                    "scroll".into(), self.1.get(), &self.0, |s, delta, _, cx| {
                        let mut model = s.1.get();
                        model.scroll_by(delta);
                        s.1.set(model);
                        cx.notify();
                    },
                )
                .size(220., 100.)
                .content_height(500.)
                .reduced_motion(true)
                .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx)
            }
        }
        let state = Rc::new(Cell::new(ScrollModel::new(100., 500.)));
        let (_, window) = cx.add_window_view(|_, cx| View(cx.focus_handle(), state.clone()));
        let left = MouseButton::Left;
        window.simulate_mouse_down(point(px(212.), px(10.)), left, Default::default());
        assert_eq!(state.get().offset, 0.);
        window.simulate_mouse_move(point(px(270.), px(46.)), left, Default::default());
        assert!((state.get().offset - 200.).abs() < 0.1);
        window.simulate_mouse_move(point(px(290.), px(82.)), left, Default::default());
        assert_eq!(state.get().offset, 400.);
        window.simulate_mouse_up(point(px(290.), px(82.)), left, Default::default());
        window.simulate_mouse_move(point(px(212.), px(10.)), left, Default::default());
        assert_eq!(state.get().offset, 400.);
        window.simulate_keystrokes("home");
        assert_eq!(state.get().offset, 0.);
    }
}

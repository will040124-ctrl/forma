//! Keep each control's footprint stable. A single input sample drives the
//! face, not a second animation on top of the label or a second selected mark.
use forma_material::{Porcelain, SurfaceInset};
use forma_motion::TimedTransition;
use gpui::{
    Bounds, DispatchPhase, Div, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Stateful, Window, canvas, fill, prelude::*, px, rgb,
};
use std::{cell::Cell, rc::Rc, time::Instant};
mod emboss;
mod keyboard;
mod legend;
pub use emboss::{ReliefKind, ReliefMotion, ReliefPose};
pub(crate) use legend::Travel;

#[derive(Default)]
struct Input {
    over: Cell<bool>,
    down: Cell<bool>,
    tapped: Cell<bool>,
    key_down: Cell<bool>,
    key_tapped: Cell<bool>,
}

impl Input {
    fn begin(&self) {
        self.down.set(true);
        self.tapped.set(true);
    }

    fn release(&self) -> bool {
        self.down.replace(false)
    }

    fn cancel(&self) {
        self.release();
        self.tapped.set(false);
    }
}

#[derive(Default)]
struct Feedback {
    pulse_left: f32,
    input: Rc<Input>,
    last: Option<Instant>,
    hover: TimedTransition,
    press: TimedTransition,
    travel: TimedTransition,
    selection: TimedTransition,
}

impl Feedback {
    fn advance(&mut self, selected: bool, dt: f32, reduced: bool) -> bool {
        // Integrate a minimum pulse in real time. A click completed between two
        // paints gets the same trajectory as a held click, including its release.
        let tapped = self.input.tapped.replace(false) | self.input.key_tapped.replace(false);
        if reduced {
            self.pulse_left = 0.;
        } else if tapped {
            self.pulse_left = 0.046;
        }
        let dt = dt.max(0.);
        let pulse = self.pulse_left.min(dt);
        self.pulse_left -= pulse;
        if pulse > 0. {
            self.press.step(true, 0.076, pulse, false);
            self.travel.step(true, 0.076, pulse, false);
        }
        let down = self.input.down.get() || self.input.key_down.get() || self.pulse_left > 0.;
        let over = self.input.over.get();
        self.hover
            .step(over, if over { 0.105 } else { 0.145 }, dt, reduced)
            | self
                .press
                .step(down, if down { 0.076 } else { 0.132 }, dt - pulse, reduced)
            // Do not reverse when a click becomes a committed choice.
            // Only the final part of the stroke is released in that case.
            | self.travel.step(down || selected, if down || selected { 0.076 } else { 0.132 }, dt - pulse, reduced)
            | self.selection.step(selected, 0.175, dt, reduced)
            | (self.pulse_left > 0.)
    }

    fn choice_depth(&self) -> f32 {
        Porcelain::choice_depth(self.travel.value(), self.press.value())
    }
}

/// Progress values are uniform across buttons, switches and custom rows.
/// Only refresh while moving, and paint the first mounted frame at rest.
#[derive(Default, Clone, Copy)]
pub(crate) struct Response {
    pub hover: f32,
    pub press: f32,
    pub choice_depth: f32,
    pub selection: f32,
    pub reduced: bool,
}

pub(crate) fn interaction(
    selected: bool,
    reduced: bool,
    paint: impl FnOnce(Bounds<Pixels>, Response, &mut Window) + 'static,
) -> impl IntoElement {
    measured_interaction(selected, reduced, |_| {}, paint)
}

/// Let a row learn every key's final layout before drawing a shared recess.
pub(crate) fn measured_interaction(
    selected: bool,
    reduced: bool,
    measure: impl FnOnce(Bounds<Pixels>) + 'static,
    paint: impl FnOnce(Bounds<Pixels>, Response, &mut Window) + 'static,
) -> impl IntoElement {
    feedback_layer(selected, reduced, None, measure, paint)
}

pub(crate) fn button_interaction(
    button: Stateful<Div>,
    focus: Option<&gpui::FocusHandle>,
    selected: bool,
    reduced: bool,
    paint: impl FnOnce(Bounds<Pixels>, Response, &mut Window) + 'static,
) -> Stateful<Div> {
    let Some(focus) = focus else {
        return button.child(interaction(selected, reduced, paint));
    };
    let (button, keys) = keyboard::Binding::attach(button, focus);
    button.child(feedback_layer(selected, reduced, Some(keys), |_| {}, paint))
}

fn feedback_layer(
    selected: bool,
    reduced: bool,
    keys: Option<keyboard::Binding>,
    measure: impl FnOnce(Bounds<Pixels>) + 'static,
    paint: impl FnOnce(Bounds<Pixels>, Response, &mut Window) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, w, _| {
            measure(bounds);
            w.insert_hitbox(bounds, HitboxBehavior::Normal).id
        },
        move |b, hit, w, cx| {
            let inside = hit.is_hovered(w);
            let over = inside && !w.last_input_was_touch() && !w.last_input_was_keyboard();
            let reduced = reduced || cx.reduce_motion();
            let (response, input) = w.with_global_id("feedback".into(), |id, w| {
                w.with_element_state(id, |prior: Option<Feedback>, w| {
                    let new = prior.is_none();
                    let mut state = prior.unwrap_or_default();
                    state.input.over.set(over);
                    keyboard::connect(keys, &state.input, w);
                    if !inside && state.input.down.get() {
                        state.input.cancel();
                    }
                    let now = Instant::now();
                    let dt = state.last.map_or(1. / 120., |last| {
                        now.saturating_duration_since(last).as_secs_f32().min(0.05)
                    });
                    let moving = state.advance(selected, dt, new || reduced);
                    state.last = moving.then_some(now);
                    if moving {
                        w.request_animation_frame();
                    }
                    let response = Response {
                        hover: state.hover.value(),
                        press: state.press.value(),
                        choice_depth: state.choice_depth(),
                        selection: state.selection.value(),
                        reduced,
                    };
                    ((response, state.input.clone()), state)
                })
            });
            // A normal hitbox respects occluding menus and scroll clips. Read
            // release in capture so dragging off the button cannot latch it.
            let down = input.clone();
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, _| {
                if phase == DispatchPhase::Capture
                    && e.button == MouseButton::Left
                    && hit.is_hovered(w)
                {
                    down.begin();
                    w.refresh();
                }
            });
            let up = input.clone();
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, _| {
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left && up.release()
                {
                    w.refresh();
                }
            });
            w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, _| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let inside = hit.is_hovered(w);
                let lost =
                    input.down.get() && (!inside || e.pressed_button != Some(MouseButton::Left));
                if lost {
                    input.cancel();
                }
                if lost
                    || (inside && !w.last_input_was_touch() && !w.last_input_was_keyboard()) != over
                {
                    w.refresh();
                }
            });
            if !b.is_empty() {
                paint(b, response, w);
            }
        },
    )
    .absolute()
    .inset_0()
}

pub trait ControlFeedback {
    /// Observe keyboard travel only on this exact focus target. GPUI keeps
    /// ownership of activation and of the existing click listener.
    fn relief_feedback_with_focus(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        kind: ReliefKind,
        motion: ReliefMotion,
        focus: &gpui::FocusHandle,
    ) -> Self;

    /// Attach once, before the legend. The hand, material and vector
    /// layers all read one sample. Only the outer host handles events.
    fn relief_feedback(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        kind: ReliefKind,
        motion: ReliefMotion,
    ) -> Self;

    /// Centre a porcelain transport button under a custom glyph without
    /// changing the host's focus target, hit area or click semantics.
    fn disc_feedback(self, palette: forma_theme::ControlPalette, reduced: bool) -> Self;

    /// Attach a swatch as a child. Surrounding captions share the button's
    /// hit area while only the measured preview receives inset lighting.
    fn sample_feedback(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        swatch: Div,
        material: crate::GlassSheet,
    ) -> Self;
    /// A shared physical face for selected filters and option keys.
    fn key_feedback(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        radius: f32,
    ) -> Self;
    /// Use a stable element ID and attach only to enabled controls. Reduced
    /// motion retains instantaneous hover, press and selection feedback.
    fn feedback(self, ink: u32, selected: bool, reduced: bool) -> Self;
    fn feedback_radius(self, ink: u32, selected: bool, reduced: bool, radius: f32) -> Self;
}

impl ControlFeedback for Stateful<Div> {
    fn relief_feedback_with_focus(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        kind: ReliefKind,
        motion: ReliefMotion,
        focus: &gpui::FocusHandle,
    ) -> Self {
        button_interaction(
            self,
            Some(focus),
            selected,
            reduced,
            move |bounds, state, w| {
                motion.paint(w, bounds, palette, kind, state);
            },
        )
    }

    fn relief_feedback(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        kind: ReliefKind,
        motion: ReliefMotion,
    ) -> Self {
        self.child(interaction(selected, reduced, move |bounds, state, w| {
            motion.paint(w, bounds, palette, kind, state);
        }))
    }

    fn disc_feedback(self, palette: forma_theme::ControlPalette, reduced: bool) -> Self {
        self.relief_feedback(palette, false, reduced, ReliefKind::Disc, ReliefMotion::default())
    }

    fn sample_feedback(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        swatch: Div,
        material: crate::GlassSheet,
    ) -> Self {
        let sample = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measured = sample.clone();
        let measure = canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
            .absolute()
            .inset_0();
        self.child(swatch.relative().child(measure))
            .child(interaction(selected, reduced, move |b, state, w| {
                material.paint_sample(w, sample.get().intersect(&b), palette, state);
            }))
    }

    fn key_feedback(
        self,
        palette: forma_theme::ControlPalette,
        selected: bool,
        reduced: bool,
        radius: f32,
    ) -> Self {
        self.child(interaction(selected, reduced, move |b, state, w| {
            let inset = SurfaceInset::choice(!palette.is_dark(), state.choice_depth, state.hover);
            forma_gpui::paint_surface_inset(w, b, radius, inset);
        }))
    }

    fn feedback(self, ink: u32, selected: bool, reduced: bool) -> Self {
        self.feedback_radius(ink, selected, reduced, 9.)
    }

    fn feedback_radius(self, ink: u32, selected: bool, reduced: bool, radius: f32) -> Self {
        self.child(interaction(selected, reduced, move |b, state, w| {
            // Timelines and adjoining colour strips are continuous. A lip
            // would introduce a false seam between consecutive samples.
            if radius > 0. && b.size.height > px(12.) && b.size.width > px(12.) {
                let inset = SurfaceInset::row(ink, state.choice_depth, state.hover);
                forma_gpui::paint_surface_inset(w, b, radius, inset);
                return;
            }
            let alpha = 0.095 * state.selection
                + (0.068 - 0.032 * state.selection) * state.hover
                + 0.085 * state.press;
            if alpha > 0.001 {
                let r = px(radius).min(b.size.width / 2.).min(b.size.height / 2.);
                w.paint_quad(fill(b, rgb(ink).opacity(alpha)).corner_radii(r));
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choices_remain_below_the_surface_after_release_and_reselect() {
        for hz in [60, 90, 120, 144] {
            let mut f = Feedback::default();
            let dt = 1. / hz as f32;
            assert!(!f.advance(true, 0., true));
            assert_eq!(f.choice_depth(), Porcelain::LATCH);
            f.input.begin();
            for _ in 0..hz / 5 {
                f.advance(true, dt, false);
                assert!(f.choice_depth() >= Porcelain::LATCH);
            }
            assert_eq!(f.choice_depth(), 1.);
            f.input.release();
            for _ in 0..hz / 4 {
                f.advance(true, dt, false);
                assert!(f.choice_depth() >= Porcelain::LATCH);
            }
            assert_eq!(f.choice_depth(), Porcelain::LATCH);
            f.advance(false, 0.3, false);
            assert_eq!(f.choice_depth(), 0.);
            f.input.begin();
            f.input.release();
            for _ in 0..hz / 3 {
                f.advance(true, dt, false);
            }
            assert_eq!(f.choice_depth(), Porcelain::LATCH);
            f.advance(false, 0., true);
            assert_eq!(f.choice_depth(), 0.);
        }
    }

    #[test]
    fn pressing_another_choice_then_dragging_out_keeps_only_the_original_down() {
        let (mut old, mut new) = (Feedback::default(), Feedback::default());
        old.advance(true, 0., true);
        new.input.begin();
        new.advance(false, 0.1, false);
        new.input.cancel();
        new.advance(false, 0.3, false);
        assert_eq!(
            (old.choice_depth(), new.choice_depth()),
            (Porcelain::LATCH, 0.)
        );
        for _ in 0..3 {
            new.advance(true, 0.025, false);
            old.advance(false, 0.025, false);
            old.advance(true, 0.016, false);
            new.advance(false, 0.016, false);
        }
        old.advance(false, 0.3, false);
        new.advance(true, 0.3, false);
        assert_eq!(
            (old.choice_depth(), new.choice_depth()),
            (0., Porcelain::LATCH)
        );
    }

    #[test]
    fn feedback_reverses_handles_short_clicks_and_settles() {
        let mut f = Feedback::default();
        f.input.over.set(true);
        f.input.tapped.set(true);
        assert!(f.advance(true, 0.04, false));
        assert!(f.press.value() > 0. && f.hover.value() > 0.);
        let progress = f.selection.value();
        assert!(progress > 0. && progress < 1.);
        f.input.over.set(false);
        f.advance(false, 0., false);
        assert_eq!(f.selection.value(), progress);
        assert!(!f.advance(false, 0.5, false));
        assert_eq!(
            (f.hover.value(), f.press.value(), f.selection.value()),
            (0., 0., 0.)
        );
        assert!(!f.advance(true, 0., true));
        assert_eq!(f.selection.value(), 1.);
    }

    #[test]
    fn a_quick_tap_has_the_same_envelope_at_60_and_120_hz() {
        fn sample(hz: i32) -> [f32; 3] {
            let mut f = Feedback::default();
            f.input.tapped.set(true);
            [0; 3].map(|_| {
                for _ in 0..hz / 20 {
                    f.advance(false, 1. / hz as f32, false);
                }
                f.press.value()
            })
        }
        let a = sample(60);
        let b = sample(120);
        assert!(a[0] > 0.25 && a[1] > 0. && a[2] < a[1]);
        for (x, y) in a.into_iter().zip(b) {
            assert!((x - y).abs() < 0.001);
        }
    }

    #[test]
    fn cancel_drag_and_reduced_motion_do_not_leave_a_pressed_button() {
        let mut f = Feedback::default();
        f.input.begin();
        f.advance(true, 0.018, false);
        f.input.cancel();
        assert!(!f.advance(true, 0.35, false));
        assert_eq!(f.press.value(), 0.);
        f.input.begin();
        f.input.release();
        assert!(!f.advance(false, 0.02, true));
        assert_eq!(f.press.value(), 0.);
        assert!(!f.advance(false, 0.016, false));
    }
}

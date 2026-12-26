//! Shared numeric policy for two-ended and incremental controls.
mod actions;
pub use actions::RangeActions;

use crate::{Button, slider_key_value, support::sub_id};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, Role,
    Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) struct Domain {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

impl Domain {
    pub fn new(min: f32, max: f32, step: f32) -> Self {
        let (min, max) = if max > min && (max - min).is_finite() {
            (min, max)
        } else {
            (0., 0.)
        };
        let step = if step.is_finite() && step > 0. {
            step
        } else {
            1.
        };
        Self { min, max, step }
    }

    pub fn limit(self, value: f32) -> f32 {
        if value.is_nan() {
            self.min
        } else {
            value.clamp(self.min, self.max)
        }
    }

    pub fn snap(self, value: f32) -> f32 {
        let v = self.limit(value);
        if v == self.min || v == self.max {
            return v;
        }
        let (a, b, s) = (self.min as f64, v as f64, self.step as f64);
        self.limit((a + ((b - a) / s).round() * s) as f32)
    }

    pub(super) fn next(self, value: f32, delta: f32) -> f32 {
        // At a non-integral end stop the previous detent can be closer
        // than one full step. Move to that detent without skipping it.
        let value = self.limit(value);
        let x = (value as f64 - self.min as f64) / self.step as f64;
        // A fine step may round to the same f32 after many detents.
        // Compare in the control's storage precision before taking ceil/floor.
        let nearest = (self.min as f64 + x.round() * self.step as f64) as f32;
        let base = if nearest == value || (x.round() - x).abs() < 1e-6 {
            x.round()
        } else if delta < 0. {
            x.ceil()
        } else {
            x.floor()
        };
        self.limit((self.min as f64 + (base + delta as f64) * self.step as f64) as f32)
    }

    pub fn key(self, key: &gpui::Keystroke, current: f32) -> Option<f32> {
        let command = slider_key_value(key, current, self.min, self.max, self.step)?;
        match key.key.as_str() {
            "home" | "end" => Some(command),
            _ => Some(self.next(
                current,
                (command - current).signum() * if key.modifiers.shift { 4. } else { 1. },
            )),
        }
        .map(|n| if command == current { current } else { n })
    }
}

/// Controlled spin button with a numeric keyboard target. Readout width
/// and both press surfaces stay fixed across signs and digit changes.
pub struct NumberStepper<V> {
    id: ElementId,
    value: f32,
    domain: Domain,
    focus: FocusHandle,
    label: String,
    unit: String,
    places: usize,
    readout: f32,
    disabled: bool,
    reduced: bool,
    change: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
}

impl<V: 'static> NumberStepper<V> {
    pub fn new(
        id: ElementId,
        value: f32,
        min: f32,
        max: f32,
        focus: &FocusHandle,
        on_change: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            value,
            domain: Domain::new(min, max, 1.),
            focus: focus.clone(),
            label: crate::control_text("数值", "Value").into(),
            unit: String::new(),
            places: 0,
            readout: 92.,
            disabled: false,
            reduced: false,
            change: Rc::new(on_change),
        }
    }

    pub fn step(mut self, step: f32) -> Self {
        self.domain = Domain::new(self.domain.min, self.domain.max, step);
        self.places = (0..=5)
            .find(|&places| {
                let s = self.domain.step * 10_f32.powi(places);
                (s - s.round()).abs() < 0.0001
            })
            .unwrap_or(6) as usize;
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    pub fn precision(mut self, places: usize) -> Self {
        self.places = places.min(6);
        self
    }
    pub fn readout_width(mut self, width: f32) -> Self {
        self.readout = width.clamp(48., 320.);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    pub fn into_element(
        self,
        p: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let domain = self.domain;
        let value = domain.limit(self.value);
        let disabled = self.disabled || domain.max <= domain.min;
        let places = self.places;
        let value_text = format!("{value:.places$} {}", self.unit).trim().to_owned();
        let make_key = |inc: bool| {
            let change = self.change.clone();
            let focus = self.focus.clone();
            let next = domain.next(value, if inc { 1. } else { -1. });
            let action = if inc {
                crate::control_text("增加", "Increase")
            } else {
                crate::control_text("减少", "Decrease")
            };
            Button::new(
                sub_id(&self.id, if inc { "more" } else { "less" }),
                if inc { "+" } else { "−" },
            )
            .ceramic_size(33., 33.)
            .disabled(disabled || next == value)
            .on_click(cx.listener(move |v, _, w, cx| {
                focus.focus(w, cx);
                change(v, next, w, cx);
            }))
            .into_animated_element(p, metrics, self.reduced)
            .aria_label(format!("{} {}", action, self.label))
        };
        let less = make_key(false);
        let more = make_key(true);
        let mut readout = div()
            .id(sub_id(&self.id, "value"))
            .h(px(32.))
            .w(px(self.readout))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(rgba(0))
            .role(Role::SpinButton)
            .aria_label(self.label)
            .aria_numeric_value(value as f64)
            .aria_numeric_value_step(domain.step as f64)
            .aria_min_numeric_value(domain.min as f64)
            .aria_max_numeric_value(domain.max as f64)
            .aria_value(value_text.clone())
            .text_color(rgb(p.text))
            .text_size(px(metrics.body_size))
            .child(div().min_w_0().truncate().child(value_text));
        if !disabled {
            let focus = self.focus;
            let change = self.change;
            let update = change.clone();
            readout = RangeActions::stepped(domain.min, domain.max, domain.step).bind(
                readout,
                value,
                cx.listener(move |view, &next, w, cx| update(view, next, w, cx)),
            );
            readout = readout
                .track_focus(&focus.clone().tab_stop(true))
                .tab_index(0)
                .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
                .on_key_down(cx.listener(move |view, event: &KeyDownEvent, w, cx| {
                    if let Some(next) = domain.key(&event.keystroke, value) {
                        cx.stop_propagation();
                        if next != value {
                            change(view, next, w, cx);
                        }
                    }
                }));
        } else {
            readout = readout.opacity(0.48);
        }
        div()
            .id(self.id)
            .flex()
            .items_center()
            .flex_none()
            .gap(px(3.))
            .child(less)
            .child(readout)
            .child(more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thousands_of_sub_unit_detents_still_advance_in_both_directions() {
        let d = Domain::new(0., 120., 0.01);
        let mut v = 0.;
        for _ in 0..12000 {
            let next = d.next(v, 1.);
            assert!(next > v, "up from {v}");
            v = next;
        }
        assert_eq!(v, 120.);
        for _ in 0..12000 {
            let next = d.next(v, -1.);
            assert!(next < v, "down from {v}");
            v = next;
        }
        assert_eq!(v, 0.);
    }

    #[test]
    fn steps_do_not_skip_the_last_detent_or_accumulate_rounding_error() {
        let d = Domain::new(-2., 2.1, 0.25);
        assert_eq!(d.next(2., 1.), 2.1);
        assert_eq!(d.next(2.1, -1.), 2.);
        assert_eq!(d.snap(f32::NAN), -2.);
        assert_eq!(d.next(-2., -1.), -2.);
        let d = Domain::new(-1., 1., 0.1);
        let mut x = -1.;
        for _ in 0..20 {
            x = d.next(x, 1.);
        }
        assert_eq!(x, 1.);
        for _ in 0..20 {
            x = d.next(x, -1.);
        }
        assert_eq!(x, -1.);
        assert_eq!(Domain::new(2., -2., 0.).limit(3.), 0.);
    }
}

#[cfg(test)]
#[path = "numeric/tests.rs"]
mod native;

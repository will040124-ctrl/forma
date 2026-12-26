//! An audio control with a fixed scale and a rotating, recessed index.
mod paint;
#[cfg(test)]
mod tests;

use std::{cell::Cell, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, Context, DispatchPhase, Div, ElementId, FocusHandle, HitboxBehavior,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Orientation, Role,
    ScrollDelta, ScrollEvent, Stateful, Window, canvas, div, prelude::*, px, rgb, rgba,
};

use crate::slider::{slider_key_value, slider_value_at};

#[derive(Clone, Copy)]
struct Scale {
    min: f32,
    max: f32,
    step: f32,
}

impl Scale {
    fn fraction(self, value: f32) -> f32 {
        if self.max > self.min {
            ((value - self.min) / (self.max - self.min)).clamp(0., 1.)
        } else {
            0.
        }
    }

    fn unit(self) -> f32 {
        if self.step > 0. {
            self.step
        } else {
            (self.max - self.min) / 100.
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    y: f32,
    fraction: f32,
    value: f32,
}

impl Drag {
    fn advance(&mut self, y: f32, fine: bool, scale: Scale) -> Option<f32> {
        let dy = self.y - y;
        if dy == 0. || !dy.is_finite() {
            return None;
        }
        self.y = y;
        // Keep sub-step travel. Shift changes the gain of the next segment
        // only, so entering fine mode never moves the pointer backwards.
        self.fraction = (self.fraction + dy / if fine { 1600. } else { 160. }).clamp(0., 1.);
        let next = if self.fraction >= 1. {
            scale.max
        } else {
            slider_value_at(self.fraction, 1., scale.min, scale.max, scale.step)
        };
        if next == self.value {
            return None;
        }
        self.value = next;
        Some(next)
    }
}

/// Drag upward to increase. Shift-drag is ten times finer. Double-click
/// or right-click to reset. The diameter includes the fixed tick marks.
pub struct RotaryKnob<V> {
    id: ElementId,
    value: f32,
    scale: Scale,
    diameter: f32,
    reset: f32,
    focus: FocusHandle,
    drag: Rc<Cell<bool>>,
    disabled: bool,
    reduced: bool,
    label: Option<String>,
    wheel_step: Option<f32>,
    on_change: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
}

impl<V: 'static> RotaryKnob<V> {
    pub fn new(
        id: ElementId,
        value: f32,
        min: f32,
        max: f32,
        focus: &FocusHandle,
        drag: Rc<Cell<bool>>,
        on_change: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let min = if min.is_finite() { min } else { 0. };
        let max = if (max - min).is_finite() {
            max.max(min)
        } else {
            min
        };
        Self {
            id,
            value: if value.is_finite() {
                value.clamp(min, max)
            } else {
                min
            },
            scale: Scale {
                min,
                max,
                step: (max - min) / 20.,
            },
            diameter: 88.,
            reset: 0f32.clamp(min, max),
            focus: focus.clone(),
            drag,
            disabled: false,
            reduced: false,
            label: None,
            wheel_step: None,
            on_change: Rc::new(on_change),
        }
    }

    pub fn diameter(mut self, diameter: f32) -> Self {
        if diameter.is_finite() {
            self.diameter = diameter.max(48.);
        }
        self
    }

    /// Zero selects continuous dragging, with a 1% keyboard increment.
    pub fn step(mut self, step: f32) -> Self {
        if step.is_finite() {
            self.scale.step = step.max(0.);
        }
        self
    }

    /// Defaults to zero, clamped to the control's range.
    pub fn reset_value(mut self, value: f32) -> Self {
        if value.is_finite() {
            self.reset = value.clamp(self.scale.min, self.scale.max);
        }
        self
    }

    /// Opt in to scroll adjustment. By default a wheel scrolls the parent.
    pub fn wheel_step(mut self, step: f32) -> Self {
        self.wheel_step = (step.is_finite() && step > 0.).then_some(step);
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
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
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let scale = self.scale;
        let Scale { min, max, step } = scale;
        let value = self.value;
        let disabled = self.disabled || max <= min;
        let description = if disabled {
            crate::control_text("已禁用", "Disabled")
        } else {
            crate::control_text(
                "上下拖动或使用方向键调节，按住 Shift 拖动微调，双击或右键复位。",
                "Drag vertically or use arrows. Shift-drag for fine control. Double-click or right-click to reset.",
            )
        };
        let mut root = div()
            .id(self.id)
            .relative()
            .flex_none()
            .size(px(self.diameter))
            .role(Role::Slider)
            .aria_label(
                self.label
                    .unwrap_or_else(|| crate::control_text("旋钮", "Rotary knob").into()),
            )
            .aria_description(description)
            .aria_orientation(Orientation::Vertical)
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(f64::from(min))
            .aria_max_numeric_value(f64::from(max))
            .aria_numeric_value_step(f64::from(scale.unit()))
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0));

        let change = self.on_change;
        let emit = Rc::new(cx.listener(move |v, &next: &f32, w, cx| {
            change(v, next, w, cx);
            cx.notify();
        }));
        let input = Input {
            value,
            scale,
            emit: emit.clone(),
            focus: self.focus.clone(),
            drag: self.drag,
            reset: self.reset,
        };
        let reduced = self.reduced;
        root = root.child(
            canvas(
                |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal).id,
                move |bounds, hit, w, cx| {
                    let hover = !disabled
                        && hit.is_hovered(w)
                        && !w.last_input_was_touch()
                        && !w.last_input_was_keyboard();
                    let position = scale.fraction(value);
                    let active = input.focus.is_focused(w) && w.is_window_active();
                    let gesture = w.with_global_id("knob".into(), |id, w| {
                        w.with_element_state(id, |prior: Option<paint::Dial>, w| {
                            let mut dial = prior.unwrap_or_else(|| paint::Dial::new(position));
                            if disabled || !active || !input.drag.get() {
                                dial.gesture.set(None);
                            }
                            let held = dial.gesture.get().is_some();
                            input.drag.set(held);
                            dial.update(
                                position,
                                hover,
                                held,
                                reduced || cx.reduce_motion() || disabled,
                                w,
                            );
                            dial.paint(bounds, palette, disabled, w);
                            (dial.gesture.clone(), dial)
                        })
                    });
                    if !disabled {
                        input.listen(gesture, hit, hover, w);
                    }
                },
            )
            .absolute()
            .inset_0(),
        );
        if disabled {
            return root;
        }
        let keys = emit.clone();
        root = root
            .cursor_ns_resize()
            .track_focus(&self.focus.tab_stop(true))
            .tab_index(0)
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .on_key_down(move |event: &KeyDownEvent, w, cx| {
                if let Some(next) = slider_key_value(&event.keystroke, value, min, max, step) {
                    cx.stop_propagation();
                    if next != value {
                        keys(&next, w, cx);
                    }
                }
            });
        let change = emit.clone();
        root = crate::RangeActions::stepped(min, max, scale.step)
            .bind(root, value, move |next, w, cx| change(next, w, cx));
        root.when_some(self.wheel_step, |el, unit| {
            el.on_scroll(move |event: &ScrollEvent, w, cx| {
                let m = event.modifiers;
                if m.control || m.platform || m.alt {
                    return;
                }
                let delta = match event.delta {
                    ScrollDelta::Lines(d) => d.y,
                    ScrollDelta::Pixels(d) => f32::from(d.y) / 36.,
                };
                if delta.is_finite() && delta.abs() >= 0.001 {
                    let next = (value + delta * unit).clamp(min, max);
                    cx.stop_propagation();
                    if next != value {
                        emit(&next, w, cx);
                    }
                }
            })
        })
    }
}

struct Input {
    value: f32,
    scale: Scale,
    reset: f32,
    focus: FocusHandle,
    drag: Rc<Cell<bool>>,
    emit: Rc<dyn Fn(&f32, &mut Window, &mut App)>,
}

impl Input {
    fn listen(
        self,
        gesture: Rc<Cell<Option<Drag>>>,
        hit: gpui::HitboxId,
        hover: bool,
        w: &mut Window,
    ) {
        let Self {
            value,
            scale,
            reset,
            focus,
            drag,
            emit,
            ..
        } = self;
        let down = gesture.clone();
        let start = drag.clone();
        let restore = emit.clone();
        w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
            if phase != DispatchPhase::Bubble
                || !hit.is_hovered(w)
                || !matches!(e.button, MouseButton::Left | MouseButton::Right)
            {
                return;
            }
            focus.focus(w, cx);
            cx.stop_propagation();
            if e.button == MouseButton::Right || e.click_count == 2 {
                start.set(false);
                down.set(None);
                if value != reset {
                    restore(&reset, w, cx);
                }
            } else {
                down.set(Some(Drag {
                    y: f32::from(e.position.y),
                    fraction: scale.fraction(value),
                    value,
                }));
                start.set(true);
            }
            w.refresh();
        });
        // Capture move and release even beyond the dial's compact bounds.
        let up = gesture.clone();
        let end = drag.clone();
        w.on_mouse_event(move |e: &MouseUpEvent, phase, w, _| {
            if phase == DispatchPhase::Capture
                && e.button == MouseButton::Left
                && up.take().is_some()
            {
                end.set(false);
                w.refresh();
            }
        });
        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            if let Some(mut g) = gesture.get() {
                if !drag.get()
                    || e.pressed_button != Some(MouseButton::Left)
                    || !w.is_window_active()
                {
                    gesture.set(None);
                    drag.set(false);
                    w.refresh();
                } else {
                    let next = g.advance(f32::from(e.position.y), e.modifiers.shift, scale);
                    gesture.set(Some(g));
                    if let Some(next) = next {
                        emit(&next, w, cx);
                    }
                    cx.stop_propagation();
                }
            } else if (hit.is_hovered(w)
                && !w.last_input_was_touch()
                && !w.last_input_was_keyboard())
                != hover
            {
                w.refresh();
            }
        });
    }
}

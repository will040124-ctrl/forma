//! A dual fader. Two independent focus targets, one continuous cut in the panel.
use crate::{
    numeric::Domain,
    slider::{SliderSpringState, paint_fader_cap},
    support::sub_id,
};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, Context, DispatchPhase, Div, ElementId, FocusHandle, HitboxBehavior,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role,
    Stateful, Window, canvas, div, fill, outline, point, prelude::*, px, rgb, size,
};
use std::{cell::Cell, rc::Rc};

const END: f32 = 12.;
const PITCH: f32 = 16.;

#[derive(Clone, Copy)]
struct Span {
    domain: Domain,
    values: [f32; 2],
    gap: f32,
}

impl Span {
    fn new(domain: Domain, values: [f32; 2], gap: f32) -> Self {
        let gap = if gap.is_finite() {
            gap.clamp(0., domain.max - domain.min)
        } else {
            0.
        };
        let lo = domain.limit(values[0]).min(domain.max - gap);
        let hi = domain.limit(values[1]).max(lo + gap).min(domain.max);
        Self {
            domain,
            values: [lo, hi],
            gap,
        }
    }
    fn bounds(self, end: usize) -> [f32; 2] {
        if end == 0 {
            [
                self.domain.min,
                (self.values[1] - self.gap).max(self.domain.min),
            ]
        } else {
            [
                (self.values[0] + self.gap).min(self.domain.max),
                self.domain.max,
            ]
        }
    }
    fn with(self, end: usize, value: f32) -> [f32; 2] {
        let [min, max] = self.bounds(end);
        let mut pair = self.values;
        pair[end] = self.domain.snap(value).clamp(min, max);
        pair
    }
    fn ratio(self, end: usize) -> f32 {
        let d = self.domain;
        if d.max <= d.min {
            0.
        } else {
            ((self.values[end] - d.min) / (d.max - d.min)).clamp(0., 1.)
        }
    }
    // Reserve a physical pitch at either end so touching values can
    // still have two independently reachable keys.
    fn x(self, end: usize, width: f32) -> f32 {
        END + PITCH * end as f32 + (width - 2. * END - PITCH).max(0.) * self.ratio(end)
    }
    fn resolve(self, end: usize, x: f32, width: f32) -> [f32; 2] {
        let run = width - 2. * END - PITCH;
        if run <= 0. {
            return self.values;
        }
        let t = ((x - END - PITCH * end as f32) / run).clamp(0., 1.);
        self.with(
            end,
            self.domain.min + t * (self.domain.max - self.domain.min),
        )
    }
    fn closest(self, x: f32, width: f32) -> usize {
        usize::from(x >= (self.x(0, width) + self.x(1, width)) * 0.5)
    }
}

struct Input {
    drag: Rc<Cell<Option<(usize, f32)>>>,
    springs: [SliderSpringState; 2],
}

impl Default for Input {
    fn default() -> Self {
        Self {
            drag: Rc::default(),
            springs: std::array::from_fn(|_| SliderSpringState::new()),
        }
    }
}

/// Keyboard-accessible start and end controls for cue ranges or bounded values.
/// Caller supplies the two values and two distinct focus handles on every render.
pub struct RangeSlider<V> {
    id: ElementId,
    values: [f32; 2],
    domain: Domain,
    gap: f32,
    labels: [String; 2],
    focus: [FocusHandle; 2],
    reduced: bool,
    disabled: bool,
    change: Rc<dyn Fn(&mut V, [f32; 2], &mut Window, &mut Context<V>)>,
}

impl<V: 'static> RangeSlider<V> {
    pub fn new(
        id: ElementId,
        values: [f32; 2],
        min: f32,
        max: f32,
        focus: [&FocusHandle; 2],
        change: impl Fn(&mut V, [f32; 2], &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            values,
            domain: Domain::new(min, max, 1.),
            gap: 0.,
            labels: [
                crate::control_text("起点", "Start").into(),
                crate::control_text("终点", "End").into(),
            ],
            focus: focus.map(Clone::clone),
            reduced: false,
            disabled: false,
            change: Rc::new(change),
        }
    }
    pub fn labels(mut self, start: impl Into<String>, end: impl Into<String>) -> Self {
        self.labels = [start.into(), end.into()];
        self
    }
    pub fn step(mut self, step: f32) -> Self {
        self.domain = Domain::new(self.domain.min, self.domain.max, step);
        self
    }
    pub fn minimum_gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn reduced_motion(mut self, d: bool) -> Self {
        self.reduced = d;
        self
    }

    pub fn into_element(
        self,
        p: ControlPalette,
        _: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let s = Span::new(self.domain, self.values, self.gap);
        let disabled = self.disabled || s.domain.max <= s.domain.min;
        let change = self.change.clone();
        let pointer =
            Rc::new(cx.listener(move |v, values: &[f32; 2], w, cx| change(v, *values, w, cx)));
        let focus = self.focus.clone();
        let reduced = self.reduced;
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .w_full()
            .min_w(px(58.))
            .h(px(36.))
            .flex_none()
            .when(!disabled, |d| d.cursor_pointer())
            .when(disabled, |d| d.opacity(0.46))
            .child(
                canvas(
                    move |b, w, _| {
                        (!disabled).then(|| w.insert_hitbox(b, HitboxBehavior::Normal).id)
                    },
                    move |b: Bounds<Pixels>, hit, w, cx| {
                        let width = f32::from(b.size.width);
                        if width <= 2. * END + PITCH {
                            return;
                        }
                        let local = move |x: Pixels| f32::from(x - b.left());
                        let over =
                            hit.is_some_and(|h| h.is_hovered(w)) && !w.last_input_was_touch();
                        let hover = over.then(|| s.closest(local(w.mouse_position().x), width));
                        let (drag, states) = w.with_global_id("range".into(), |id, w| {
                            w.with_element_state(id, |previous: Option<Input>, w| {
                                let mut input = previous.unwrap_or_default();
                                if disabled
                                    || !w.is_window_active()
                                    || input
                                        .drag
                                        .get()
                                        .is_some_and(|(end, _)| !focus[end].is_focused(w))
                                {
                                    input.drag.set(None);
                                }
                                let states: [(f32, f32); 2] = std::array::from_fn(|end| {
                                    let held = input.drag.get().is_some_and(|(i, _)| i == end);
                                    input.springs[end].step(
                                        held || hover == Some(end),
                                        held,
                                        reduced || cx.reduce_motion(),
                                        w,
                                    )
                                });
                                ((input.drag.clone(), states), input)
                            })
                        });
                        let l = b.left() + px(END);
                        let y = b.center().y;
                        let rail =
                            Bounds::new(point(l, y - px(2.)), size(px(width - 2. * END), px(4.)));
                        forma_gpui::paint_surface_inset(
                            w,
                            rail,
                            2.,
                            forma_material::SurfaceInset::selector_channel(!p.is_dark()),
                        );
                        let caps = [0, 1].map(|end| point(b.left() + px(s.x(end, width)), y));
                        let ink = Bounds::new(
                            point(caps[0].x, y - px(1.3)),
                            size(caps[1].x - caps[0].x, px(2.6)),
                        );
                        w.paint_quad(fill(ink, rgb(p.accent).opacity(0.88)).corner_radii(px(1.3)));
                        for i in 0..2 {
                            let (hover, press) = states[i];
                            w.with_unsnapped_paint(|w| {
                                paint_fader_cap(w, caps[i], p, hover, press)
                            });
                            if !disabled && w.last_input_was_keyboard() && focus[i].is_focused(w) {
                                w.paint_quad(
                                    outline(
                                        Bounds::centered_at(caps[i], size(px(20.), px(27.))),
                                        rgb(p.focus_ring),
                                        Default::default(),
                                    )
                                    .corner_radii(px(7.)),
                                );
                            }
                        }
                        let Some(hit) = hit else { return };
                        let down = drag.clone();
                        let click = pointer.clone();
                        w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                            if phase != DispatchPhase::Capture
                                || e.button != MouseButton::Left
                                || !hit.is_hovered(w)
                            {
                                return;
                            }
                            let x = local(e.position.x);
                            let end = s.closest(x, width);
                            let delta = x - s.x(end, width);
                            let offset = if delta.abs() <= 8. { delta } else { 0. };
                            focus[end].focus(w, cx);
                            down.set(Some((end, offset)));
                            if delta.abs() > 8. {
                                let next = s.resolve(end, x, width);
                                if next != s.values {
                                    click(&next, w, cx);
                                }
                            }
                            w.refresh();
                            cx.stop_propagation();
                        });
                        let moving = drag.clone();
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            if let Some((end, offset)) = moving.get() {
                                if w.is_window_active()
                                    && e.pressed_button == Some(MouseButton::Left)
                                {
                                    let next = s.resolve(end, local(e.position.x) - offset, width);
                                    if next != s.values {
                                        pointer(&next, w, cx);
                                    }
                                } else {
                                    moving.set(None);
                                }
                                w.refresh();
                                cx.stop_propagation();
                            } else if hover
                                != hit
                                    .is_hovered(w)
                                    .then(|| s.closest(local(e.position.x), width))
                            {
                                w.refresh();
                            }
                        });
                        w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                            if phase == DispatchPhase::Capture
                                && e.button == MouseButton::Left
                                && drag.take().is_some()
                            {
                                w.refresh();
                                cx.stop_propagation();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );

        for (i, label) in self.labels.into_iter().enumerate() {
            let [min, max] = s.bounds(i);
            let change = self.change.clone();
            let handle = div()
                .id(sub_id(&self.id, if i == 0 { "start" } else { "end" }))
                .absolute()
                .top_0()
                .bottom_0()
                .left(gpui::relative(s.ratio(i)))
                .ml(px(-8.))
                .w(px(16.))
                .role(Role::Slider)
                .aria_orientation(gpui::Orientation::Horizontal)
                .aria_label(label)
                .aria_numeric_value(s.values[i] as f64)
                .aria_min_numeric_value(min as f64)
                .aria_max_numeric_value(max as f64)
                .aria_numeric_value_step(s.domain.step as f64)
                .when(!disabled, |d| {
                    let update = change.clone();
                    let d = crate::RangeActions::stepped(
                        s.domain.min,
                        s.domain.max,
                        s.domain.step,
                    ).bind(
                        d,
                        s.values[i],
                        cx.listener(move |view, &value, w, cx| {
                            let next = s.with(i, value);
                            if next != s.values {
                                update(view, next, w, cx);
                            }
                        }),
                    );
                    d.track_focus(&self.focus[i].clone().tab_stop(true))
                        .tab_index(0)
                        .on_key_down(cx.listener(move |view, e: &KeyDownEvent, w, cx| {
                            if let Some(next) = s.domain.key(&e.keystroke, s.values[i]) {
                                cx.stop_propagation();
                                let values = s.with(i, next);
                                if values != s.values {
                                    change(view, values, w, cx);
                                }
                            }
                        }))
                });
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(END + PITCH * i as f32))
                    .right(px(END + PITCH * (1 - i) as f32))
                    .child(handle),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_endpoints_stay_reachable_and_never_cross() {
        for gap in [0., 1., 8., 100., f32::NAN] {
            let d = Domain::new(0., 30., 0.5);
            for lo in [-1., 0., 2., 11., 24., 30., f32::NAN] {
                for hi in [0., 2., 24., 30., 101.] {
                    let s = Span::new(d, [lo, hi], gap);
                    for width in [58., 160., 450.] {
                        assert!(s.x(1, width) - s.x(0, width) >= PITCH - 0.001);
                        for end in 0..2 {
                            assert_eq!(s.closest(s.x(end, width), width), end);
                            for x in [-1., 10., width * 0.5, width + 1.] {
                                let [a, b] = s.resolve(end, x, width);
                                assert!(a >= 0. && b <= 30. && b - a >= s.gap - 1e-5);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "range_slider/tests.rs"]
mod native;

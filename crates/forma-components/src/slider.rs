use std::{cell::Cell, marker::PhantomData, rc::Rc, time::Instant};

use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, Context, DefiniteLength, Div, ElementId, FocusHandle, KeyDownEvent,
    Length, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point,
    Role, ScrollDelta, ScrollEvent, Stateful, Window, canvas, div, point, prelude::*, px, rgb,
    rgba, size,
};

use crate::{
    Icon, IconSource,
    support::{cap_finish, sub_id, well_finish},
};

mod volume;
pub use volume::paint_ceramic_thumb;
pub(crate) use volume::{PLAYER_GRIP, paint_player_rail};

const THUMB: f32 = 18.0;
const THUMB_RADIUS: f32 = THUMB * 0.5;
const CHIP_W: f32 = 46.0;
const CHIP_H: f32 = 22.0;
/// Extra room above a vertical track so the value chip never covers the lane.
const CHIP_BAND: f32 = 26.0;
const CROSS: f32 = 34.0;

/// Maps a horizontal pointer position to a stepped slider value.
pub fn slider_value_at(x: f32, width: f32, min: f32, max: f32, step: f32) -> f32 {
    if !x.is_finite() || !width.is_finite() || width <= 0.0 || max <= min {
        return min;
    }
    let t = (x / width).clamp(0.0, 1.0);
    let value = min + (max - min) * t;
    if step > 0.0 {
        let steps = ((value - min) / step).round();
        (min + steps * step).clamp(min, max)
    } else {
        value.clamp(min, max)
    }
}

/// Vertical sliders grow upward, so the pointer offset is measured from the
/// bottom of the travel instead of the top.
pub fn slider_value_at_vertical(y: f32, travel: f32, min: f32, max: f32, step: f32) -> f32 {
    slider_value_at(travel - y, travel, min, max, step)
}

/// Shared by horizontal sliders and vertical audio faders. A modified
/// navigation shortcut must be left to the surrounding application.
pub fn slider_key_value(
    key: &gpui::Keystroke, value: f32, min: f32, max: f32, step: f32,
) -> Option<f32> {
    let modifiers = &key.modifiers;
    if modifiers.alt || modifiers.control || modifiers.platform || max <= min || !value.is_finite() {
        return None;
    }
    let unit = if step > 0.0 { step } else { (max - min) / 100.0 };
    let increment = if modifiers.shift { 4.0 * unit } else { unit };
    let next = match key.key.as_str() {
        "left" | "down" => value - increment,
        "right" | "up" => value + increment,
        "home" => min,
        "end" => max,
        _ => return None,
    };
    Some(next.clamp(min, max))
}

fn fraction(value: f32) -> Length {
    Length::Definite(DefiniteLength::Fraction(value.clamp(0.0, 1.0)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grip {
    Cut,
    Fader,
    Volume,
}

/// Slider with an inset lane, etched grip, optional value label and
/// caller-owned drag state. Horizontal by default; `fill` takes the parent's
/// width instead of a fixed one, and `vertical` flips the axis.
pub struct Slider<V> {
    id: ElementId,
    value: f32,
    thumb_value: Option<f32>,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
    length: f32,
    fill: bool,
    vertical: bool,
    focus: FocusHandle,
    drag: Rc<Cell<bool>>,
    disabled: bool,
    error: bool,
    show_value: bool,
    reduced_motion: bool,
    label: Option<String>,
    leading_icon: Option<IconSource>,
    trailing_value: Option<String>,
    wheel_step: Option<f32>,
    level_ticks: bool,
    grip: Grip,
    on_change: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Slider<V> {
    pub fn new(
        id: ElementId,
        value: f32,
        min: f32,
        max: f32,
        focus: &FocusHandle,
        drag: Rc<Cell<bool>>,
        on_change: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            value: value.clamp(min, max),
            thumb_value: None,
            min,
            max,
            step: (max - min) / 20.0,
            width: 320.0,
            length: 180.0,
            fill: false,
            vertical: false,
            focus: focus.clone(),
            drag,
            disabled: false,
            error: false,
            show_value: false,
            reduced_motion: false,
            label: None,
            leading_icon: None,
            trailing_value: None,
            wheel_step: None,
            level_ticks: false,
            grip: Grip::Fader,
            on_change: Rc::new(on_change),
            _view: PhantomData,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(80.0);
        self.fill = false;
        self
    }

    /// Takes the available width from the parent instead of a fixed pixel size.
    /// Pointer mapping reads the painted bounds, so it stays correct at any size.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    /// Flips the long axis to vertical; the value grows upward.
    pub fn vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }

    /// Long-axis length. Width when horizontal, height when vertical.
    pub fn length(mut self, length: f32) -> Self {
        self.length = length.max(THUMB + 24.0);
        self.fill = false;
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step.max(0.0);
        self
    }

    /// Paint an in-flight preset transition without making the interpolated
    /// position the starting point for keyboard input or screen readers.
    pub fn thumb_value(mut self, value: f32) -> Self {
        self.thumb_value = value.is_finite().then_some(value);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }

    /// Opt into the older hairline and diagonal index on a horizontal axis.
    pub fn minimal_line(mut self) -> Self {
        self.grip = Grip::Cut;
        self
    }

    /// Use the standard recessed slot and a rigid fader in settings.
    pub fn tactile(mut self) -> Self {
        self.grip = Grip::Fader;
        self
    }

    /// A compact ceramic grip for horizontal volume controls. Travel,
    /// pointer mapping and the full hit area are the same as a normal slider.
    pub fn volume_fader(mut self) -> Self {
        self.grip = Grip::Volume;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn leading_icon(mut self, icon: IconSource) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    pub fn trailing_value(mut self, text: impl Into<String>) -> Self {
        self.trailing_value = Some(text.into());
        self
    }

    pub fn trailing_text(self, text: impl Into<String>) -> Self {
        self.trailing_value(text)
    }

    /// Draw a graduated level meter on the same axis as the slider hit target.
    pub fn level_ticks(mut self) -> Self {
        self.level_ticks = true;
        self
    }

    /// Enables mouse-wheel adjustment over the slider (step per scroll notch).
    pub fn wheel_step(mut self, step: f32) -> Self {
        self.wheel_step = (step.is_finite() && step > 0.0).then_some(step);
        self
    }

    pub fn into_element(
        mut self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let leading = self.leading_icon.take();
        let trailing = self.trailing_value.take();
        if leading.is_none() && trailing.is_none() {
            return self.track(palette, metrics, cx);
        }
        let mut group = div()
            .id(sub_id(&self.id, "value-row"))
            .flex()
            .items_center()
            .gap(px(8.0));
        if self.fill && !self.vertical {
            group = group.w_full();
        }
        if let Some(icon) = leading {
            let mut legend = Icon::new(icon, 15.0, palette.text);
            if self.grip == Grip::Volume {
                legend = legend.relief(crate::ReliefMotion::default(), palette);
            }
            group = group.child(div().flex_none().child(legend.into_element()));
        }
        group = group.child(
            div()
                .min_w_0()
                .flex_1()
                .child(self.track(palette, metrics, cx)),
        );
        if let Some(text) = trailing {
            group = group.child(
                div()
                    .flex_none()
                    .min_w(px(34.0))
                    .text_right()
                    .font_family("Consolas")
                    .text_size(px(metrics.meta_size))
                    .text_color(rgb(palette.glass_text_muted()))
                    .child(text),
            );
        }
        group
    }

    fn track(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let id = self.id.clone();
        let visual_id = sub_id(&id, "tactile");
        let vertical = self.vertical;
        let ticks = self.level_ticks && !vertical;
        let grip = self.grip;
        let painted = self.thumb_value.unwrap_or(self.value);
        let norm = ((painted - self.min) / (self.max - self.min).max(1e-6)).clamp(0.0, 1.0);
        let min = self.min;
        let max = self.max;
        let step = self.step;
        let actions = crate::RangeActions::stepped(min, max, step);
        let disabled = self.disabled;
        let drag = self.drag.clone();
        let ring = palette.focus_ring;
        let value_text = if step >= 1.0 {
            format!("{:.0}", self.value)
        } else {
            format!("{:.2}", self.value)
        };

        // Painted geometry, not the declared size: `fill` sliders only know their
        // real extent after layout.
        let origin = Rc::new(Cell::new((0.0f32, 0.0f32)));
        let extent = Rc::new(Cell::new(0.0f32));
        let paint_origin = origin.clone();
        let paint_extent = extent.clone();

        let band = if vertical && self.show_value {
            CHIP_BAND
        } else {
            0.0
        };
        let cross = if vertical && self.show_value {
            48.0
        } else {
            CROSS
        };

        let (root_w, root_h) = if vertical {
            (cross, self.length + band)
        } else if self.fill {
            (0.0, if self.show_value { 48.0 } else { CROSS })
        } else {
            (self.width, if self.show_value { 48.0 } else { CROSS })
        };

        let mut root = div()
            .id(id)
            .relative()
            .h(px(root_h))
            .rounded(px(metrics.control_radius))
            .role(Role::Slider)
            .aria_orientation(if vertical {
                gpui::Orientation::Vertical
            } else {
                gpui::Orientation::Horizontal
            })
            .aria_label(self.label.unwrap_or_else(|| {
                if vertical {
                    crate::control_text("竖向滑块", "Vertical slider").into()
                } else {
                    crate::control_text("滑块", "Slider").into()
                }
            }))
            .aria_numeric_value(f64::from(self.value))
            .aria_min_numeric_value(f64::from(self.min))
            .aria_max_numeric_value(f64::from(self.max))
            .aria_numeric_value_step(f64::from(actions.increment()))
            .aria_description(if self.error { crate::control_text("数值有误", "Invalid value") } else { "" })
            .border_2()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0x00000000)
            })
            .focus_visible(move |style| style.border_color(rgb(ring)))
            .cursor_pointer();

        root = if vertical || !self.fill {
            root.w(px(root_w))
        } else {
            root.w_full()
        };

        let resolve = move |position: Point<Pixels>, origin: (f32, f32), extent: f32| -> f32 {
            let travel = (extent - THUMB - band).max(1.0);
            if vertical {
                let local = f32::from(position.y) - origin.1 - THUMB - band;
                slider_value_at_vertical(local, travel, min, max, step)
            } else {
                let local = f32::from(position.x) - origin.0 - THUMB_RADIUS;
                slider_value_at(local, travel, min, max, step)
            }
        };

        // A compact volume rail is narrower than the finger or pointer path.
        // Keep its owner even if the pointer drifts over a neighbouring control.
        let capture_moves = grip == Grip::Volume && !vertical && !disabled;
        let move_change = self.on_change.clone();
        let move_view = cx.entity().downgrade();
        let binding = Rc::new(std::cell::OnceCell::new());
        let paint_binding = binding.clone();
        let paint_drag = drag.clone();
        let reduced = self.reduced_motion;
        let hovered = Rc::new(Cell::new(false));
        let paint_hovered = hovered.clone();
        let center = if vertical {
            cross * 0.5
        } else if self.show_value {
            34.0
        } else {
            CROSS * 0.5
        };
        root = root.child(
            canvas(
                move |_, window, cx| {
                    let visual =
                        window.use_keyed_state(visual_id.clone(), cx, |_, _| SliderState {
                            spring: SliderSpringState::new(),
                            drag: None,
                        });
                    let _ = paint_binding.set(visual.clone());
                    visual
                },
                move |bounds, visual, window, cx| {
                    paint_origin.set((f32::from(bounds.origin.x), f32::from(bounds.origin.y)));
                    paint_extent.set(if vertical {
                        f32::from(bounds.size.height)
                    } else {
                        f32::from(bounds.size.width)
                    });
                    let reduced = reduced || cx.reduce_motion();
                    let (engage, press) = visual.update(cx, |state, _| {
                        if disabled || !state.dragging(&paint_drag, window) {
                            state.drag = None;
                        }
                        let pressing = state.drag.is_some();
                        let engaged = !disabled
                            && (pressing
                                || paint_hovered.get()
                                || bounds.contains(&window.mouse_position()));
                        state.spring.step(engaged, pressing, reduced, window)
                    });
                    if capture_moves {
                        let owner = visual.clone();
                        let flag = paint_drag.clone();
                        let origin = paint_origin.get();
                        let extent = paint_extent.get();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase == gpui::DispatchPhase::Capture
                                && e.pressed_button == Some(MouseButton::Left)
                                && flag.get()
                                && owner.read(cx).dragging(&flag, w)
                            {
                                let value = resolve(e.position, origin, extent);
                                let _ = move_view.update(cx, |s, cx| move_change(s, value, w, cx));
                                cx.stop_propagation();
                            }
                        });
                    }
                    if !disabled {
                        SliderState::watch_release(visual, paint_drag, window);
                    }
                    if ticks {
                        let travel = (f32::from(bounds.size.width) - THUMB).max(1.);
                        let count = (travel / 4.4).round().clamp(7., 48.) as usize;
                        for i in 0..count {
                            let t = i as f32 / (count - 1) as f32;
                            let bump = if reduced { 0. } else {
                                (engage * 2.5 + press * 1.5) * (-110. * (t - norm).powi(2)).exp()
                            };
                            let h = 2.3 + 5.7 * t.powf(1.2) + bump;
                            let origin = bounds.origin + point(px(THUMB_RADIUS + t * travel - 0.85), bounds.size.height / 2. - px(h));
                            let color = rgb(palette.text).opacity(if t < norm || norm >= 1. { 1. } else { 0.25 });
                            window.paint_quad(gpui::fill(Bounds { origin, size: size(px(1.7), px(2. * h)) }, color).corner_radii(px(0.85)));
                        }
                        return;
                    }
                    if !vertical {
                        let width = (f32::from(bounds.size.width) - THUMB).max(0.);
                        let start = bounds.origin + point(px(THUMB_RADIUS), px(center));
                        match grip {
                            Grip::Volume => {
                                volume::paint(window, start, width, norm, palette, engage, press)
                            }
                            Grip::Fader => {
                                paint_fader(window, start, width, norm, palette, engage, press)
                            }
                            Grip::Cut => paint_axis(
                                window,
                                start,
                                width,
                                Some(norm),
                                palette,
                                1.,
                                engage.max(press),
                            ),
                        }
                        return;
                    }
                    paint_vertical_track(
                        window, bounds, palette, center, band, norm, engage,
                        press,
                    );
                },
            )
            .absolute()
            .size_full(),
        );

        if self.show_value {
            let chip = div()
                .absolute()
                .w(px(CHIP_W))
                .h(px(CHIP_H))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(metrics.meta_size))
                .text_color(rgb(palette.text))
                .child(value_text);

            if vertical {
                root = root.child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .w(px(cross))
                        .flex()
                        .justify_center()
                        .child(chip),
                );
            } else {
                // Inset by half a chip so the readout never leaves the control.
                root = root.child(
                    div()
                        .absolute()
                        .left(px(CHIP_W * 0.5))
                        .right(px(CHIP_W * 0.5))
                        .top(px(0.0))
                        .h(px(CHIP_H))
                        .child(chip.left(fraction(norm)).ml(px(-CHIP_W * 0.5))),
                );
            }
        }

        if disabled {
            return root.opacity(0.45).cursor_default();
        }

        let focus = self.focus.clone();
        let change = self.on_change.clone();
        let origin_down = origin.clone();
        let origin_move = origin.clone();
        let extent_down = extent.clone();
        let extent_move = extent.clone();
        let down_binding = binding.clone();
        let drag_down = drag.clone();

        let wheel_step = self.wheel_step;
        let wheel_change = self.on_change.clone();
        let current_value = self.value;
        let direct = self.on_change;
        let direct_drag = drag.clone();
        root = actions.bind(
            root,
            current_value,
            cx.listener(move |view, &next, window, cx| {
                direct_drag.set(false);
                direct(view, next, window, cx);
                cx.notify();
            }),
        );
        root = root
            .track_focus(&self.focus.clone().tab_stop(!disabled))
            .tab_index(0)
            .on_hover(cx.listener(move |_, &is_hovered: &bool, _, cx| {
                hovered.set(is_hovered);
                cx.notify();
            }))
            .when_some(wheel_step, |el, wstep| {
                el.on_scroll(cx.listener(
                    move |view: &mut V,
                          event: &ScrollEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        let notches = match event.delta {
                            ScrollDelta::Lines(delta) => delta.y,
                            ScrollDelta::Pixels(delta) => f32::from(delta.y) / 36.0,
                        };
                        if notches.abs() < 0.001 {
                            return;
                        }
                        let next = (current_value + notches * wstep).clamp(min, max);
                        cx.stop_propagation();
                        wheel_change(view, next, window, cx);
                    },
                ))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let resolve = resolve.clone();
                    let change = change.clone();
                    move |view: &mut V,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        let Some(visual) = down_binding.get() else {
                            return;
                        };
                        focus.focus(window, cx);
                        cx.stop_propagation();
                        visual.update(cx, |state, cx| {
                            state.start(&drag_down, &focus, window, cx);
                        });
                        let value = resolve(event.position, origin_down.get(), extent_down.get());
                        change(view, value, window, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener({
                let resolve = resolve.clone();
                let change = change.clone();
                move |view: &mut V,
                      event: &MouseMoveEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    if capture_moves || !drag.get()
                        || !binding
                            .get()
                            .is_some_and(|visual| visual.read(cx).dragging(&drag, window))
                    {
                        return;
                    }
                    let value = resolve(event.position, origin_move.get(), extent_move.get());
                    change(view, value, window, cx);
                }
            }))
            .on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    if let Some(next) = slider_key_value(&event.keystroke, current_value, min, max, step) {
                        cx.stop_propagation();
                        change(view, next, window, cx);
                    }
                },
            ));

        root
    }
}

struct SliderState {
    spring: SliderSpringState,
    drag: Option<SliderDrag>,
}

// Two views of the same value can share the caller's flag. Only the slider
// that received the press should move the thumb or clear that flag.
struct SliderDrag {
    flag: Rc<Cell<bool>>,
    focus: Option<FocusHandle>,
    _activation: gpui::Subscription,
}

impl Drop for SliderDrag {
    fn drop(&mut self) {
        self.flag.set(false);
    }
}

impl SliderState {
    fn start(
        &mut self,
        flag: &Rc<Cell<bool>>,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Observe a loss of activation, not the initial state. A hidden
        // window can receive pointer input without ever becoming active.
        let mut active = window.is_window_active();
        self.drag = Some(SliderDrag {
            flag: flag.clone(),
            focus: focus.is_focused(window).then(|| focus.clone()),
            _activation: cx.observe_window_activation(window, move |state, window, cx| {
                let next = window.is_window_active();
                if active && !next && state.drag.take().is_some() {
                    cx.notify();
                }
                active = next;
            }),
        });
        flag.set(true);
        cx.notify();
    }

    fn dragging(&self, flag: &Rc<Cell<bool>>, window: &Window) -> bool {
        self.drag.as_ref().is_some_and(|drag| {
            flag.get()
                && Rc::ptr_eq(flag, &drag.flag)
                && drag.focus.as_ref().is_none_or(|f| f.is_focused(window))
        })
    }

    fn watch_release(visual: gpui::Entity<Self>, flag: Rc<Cell<bool>>, window: &mut Window) {
        // Release can occur outside the track or be swallowed by another view.
        let release = move |cx: &mut gpui::App| {
            if flag.get() && visual.read(cx).drag.is_some() {
                visual.update(cx, |state, cx| {
                    state.drag = None;
                    cx.notify();
                });
            }
        };
        // A new left press supersedes a missed release before its target
        // takes ownership of a potentially shared flag in the bubble phase.
        let restart = release.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            if phase == gpui::DispatchPhase::Capture && event.button == MouseButton::Left {
                restart(cx);
            }
        });
        let lost = release.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == gpui::DispatchPhase::Capture
                && event.pressed_button != Some(MouseButton::Left)
            {
                lost(cx);
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == gpui::DispatchPhase::Capture && event.button == MouseButton::Left {
                release(cx);
            }
        });
    }
}

pub(crate) struct SliderSpringState {
    engage: MotionValue,
    press: MotionValue,
    last: Option<Instant>,
}

impl SliderSpringState {
    pub(crate) fn new() -> Self {
        Self {
            engage: MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
            press: MotionValue::new(0.0, MotionPreset::Snappy).with_bounded_spring(),
            last: None,
        }
    }

    pub(crate) fn step(&mut self, engaged: bool, pressing: bool, reduced: bool, window: &mut Window) -> (f32, f32) {
        let now = Instant::now();
        self.engage.set_reduced(reduced);
        self.press.set_reduced(reduced);
        self.engage.retarget(if engaged { 1.0 } else { 0.0 });
        self.press.retarget(if pressing { 1.0 } else { 0.0 });
        let dt = match self.last {
            Some(prev) => {
                let raw = now.duration_since(prev).as_secs_f32();
                if raw > 0.032 {
                    1.0 / 120.0
                } else {
                    raw.clamp(1.0 / 240.0, 1.0 / 45.0)
                }
            }
            None => 1.0 / 120.0,
        };
        let moving = self.engage.step(dt) | self.press.step(dt);
        if moving {
            self.last = Some(now);
            window.request_animation_frame();
        } else {
            self.last = None;
        }
        (
            self.engage.value().clamp(0.0, 1.0),
            self.press.value().clamp(0.0, 1.0),
        )
    }
}

pub(crate) fn paint_fader(
    window: &mut Window, start: Point<Pixels>, width: f32, norm: f32,
    palette: ControlPalette, hover: f32, press: f32,
) {
    if width <= 0. { return; }
    let track = Bounds::new(start - point(px(0.), px(2.)), size(px(width), px(4.)));
    crate::relief::paint_control_well(track, 2., palette, window);
    let span = px(width * norm.clamp(0., 1.));
    let center = start + point(span, px(0.));
    let ink = rgb(palette.accent);
    window.with_unsnapped_paint(|w| {
        if span > px(0.) {
            let filled = Bounds::new(start - point(px(0.), px(1.2)), size(span, px(2.4)));
            w.paint_quad(gpui::fill(filled, ink.opacity(0.83)).corner_radii(px(1.2)));
        }
        paint_fader_cap(w,center,palette,hover,press);
    });
}

pub(crate) fn paint_fader_cap(
    w: &mut Window, center: Point<Pixels>, palette: ControlPalette, hover: f32, press: f32,
) {
    paint_grip(w, center, palette, hover, press, false);
}

// A fader stays perpendicular to its travel. The cut rides its rigid top
// face, keeping the mark exactly over the selected value in either axis.
fn paint_grip(w: &mut Window, center: Point<Pixels>, palette: ControlPalette,
              hover: f32, press: f32, vertical: bool) {
    let axes = |along, across| {
        if vertical { point(px(across), px(along)) } else { point(px(along), px(across)) }
    };
    let rect = |mid: Point<Pixels>, along: f32, across: f32| {
        let half = axes(along * 0.5, across * 0.5);
        Bounds::new(mid - half, size(half.x * 2., half.y * 2.))
    };
    crate::relief::Cap {
        pressure: press,
        hover,
        ..crate::relief::Cap::neutral(palette)
    }.paint(rect(center, 15., 20.), 5.6, w);
    let mark = center + point(px(0.), px(0.65 * press));
    let notch = rect(mark, 1.6, 8.);
    w.paint_quad(gpui::fill(notch, rgb(palette.accent)).corner_radii(px(0.8)));
}

/// A diagonal gap and the moving cut share the exact pointer coordinate.
/// At either end, clip the slant to the remaining span so it never folds over.
pub(crate) fn paint_axis(
    window: &mut Window,
    left: Point<Pixels>,
    width: f32,
    value: Option<f32>,
    palette: ControlPalette,
    cut: f32,
    emphasis: f32,
) {
    let ink = rgb(palette.accent);
    let rest = rgb(palette.text).opacity(0.28);
    let half = 1. + 0.16 * cut + 0.12 * emphasis;
    let Some(value) = value else {
        window.paint_quad(gpui::fill(Bounds {
            origin: left - point(px(0.), px(half)),
            size: size(px(width), px(2. * half)),
        }, well_finish(rest, false)));
        return;
    };
    let pos = width * value.clamp(0., 1.);
    let gap = 2.35 + 3. * cut;
    let at = |x: f32, y: f32| left + point(px(x), px(y));
    for (start, end, color, played) in [(0., pos - gap, ink, true), (pos + gap, width, rest, false)] {
        if end <= start { continue; }
        let tilt = (end - start).min(0.72);
        let (a, b) = if played { (0., tilt) } else { (tilt, 0.) };
        let mut rail = PathBuilder::default();
        rail.move_to(at(start + a, -half));
        rail.line_to(at(end + b, -half));
        rail.line_to(at(end - b, half));
        rail.line_to(at(start - a, half));
        rail.close();
        if let Ok(path) = rail.build() {
            // A fine cut in the same base plate as the faders. Preserve the
            // two-line player's slim silhouette and its open diagonal gap.
            window.paint_path(path, well_finish(color, false));
        }
    }
    if cut > 0.01 {
        let h = (5.6 + 3.5 * emphasis) * cut;
        paint_cut(window, at(pos, 0.), h, (2.25 + 0.5 * emphasis) * (2. * cut).min(1.), ink);
    }
}

pub(crate) fn paint_cut(window: &mut Window, center: Point<Pixels>, h: f32, weight: f32, ink: gpui::Rgba) {
    let mut mark = PathBuilder::default().with_style(gpui::PathStyle::Stroke(gpui::StrokeOptions {
        line_cap: gpui::LineCap::Round,
        line_width: weight,
        ..Default::default()
    }));
    let end = point(px(0.31 * h), px(-h));
    let bend = point(px(0.05 * h), px(0.44 * h));
    mark.move_to(center - end);
    mark.cubic_bezier_to(center + end, center + bend, center - bend);
    if let Ok(path) = mark.build() { window.paint_path(path, cap_finish(ink, 0.)); }
}

fn paint_vertical_track(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    palette: ControlPalette,
    center: f32,
    band: f32,
    value: f32,
    engage: f32,
    press: f32,
) {
    let travel = (f32::from(bounds.size.height) - band - THUMB).max(0.);
    if travel <= 0. { return; }
    let start = bounds.origin + point(px(center), px(THUMB_RADIUS + band));
    let lane = Bounds::new(start - point(px(2.), px(0.)), size(px(4.), px(travel)));
    crate::relief::paint_control_well(lane, 2., palette, window);
    let length = travel * value.clamp(0., 1.);
    let pos = start + point(px(0.), px(travel - length));
    window.with_unsnapped_paint(|w| {
        if length > 0. {
            let filled = Bounds::new(pos - point(px(1.2), px(0.)), size(px(2.4), px(length)));
            w.paint_quad(gpui::fill(filled, rgb(palette.accent).opacity(0.83)).corner_radii(px(1.2)));
        }
        paint_grip(w, pos, palette, engage, press, true);
    });
}

pub type TactileSlider<V> = Slider<V>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_step_uses_the_committed_value_and_leaves_app_shortcuts_alone() {
        let key = |key: &'static str, value: f32| {
            slider_key_value(&gpui::Keystroke::parse(key).unwrap(), value, -12., 6., 0.5)
        };
        assert_eq!(key("up", -3.5), Some(-3.));
        assert_eq!(key("shift-right", -3.5), Some(-1.5));
        assert_eq!(key("shift-down", -11.), Some(-12.));
        assert_eq!(key("left", 6.), Some(5.5));
        assert_eq!(key("home", 1.), Some(-12.));
        assert_eq!(key("end", 1.), Some(6.));
        assert_eq!(key("ctrl-left", 1.), None);
        assert_eq!(key("alt-right", 1.), None);
        assert_eq!(key("space", 1.), None);
    }

    #[test]
    fn value_maps_and_clamps() {
        assert_eq!(slider_value_at(0.0, 100.0, 0.0, 10.0, 1.0), 0.0);
        assert_eq!(slider_value_at(50.0, 100.0, 0.0, 10.0, 1.0), 5.0);
        assert_eq!(slider_value_at(-20.0, 100.0, 0.0, 10.0, 1.0), 0.0);
        assert_eq!(slider_value_at(300.0, 100.0, 0.0, 10.0, 1.0), 10.0);
    }

    #[test]
    fn step_quantizes_values() {
        assert_eq!(slider_value_at(13.0, 100.0, 0.0, 10.0, 0.5), 1.5);
        assert_eq!(slider_value_at(13.0, 100.0, 0.0, 10.0, 0.0), 1.3);
    }

    #[test]
    fn invalid_ranges_fall_back_to_min() {
        assert_eq!(slider_value_at(50.0, 100.0, 5.0, 5.0, 1.0), 5.0);
        assert_eq!(slider_value_at(f32::NAN, 100.0, 0.0, 1.0, 0.1), 0.0);
    }

    #[test]
    fn vertical_grows_upward() {
        assert_eq!(slider_value_at_vertical(100.0, 100.0, 0.0, 10.0, 1.0), 0.0);
        assert_eq!(slider_value_at_vertical(0.0, 100.0, 0.0, 10.0, 1.0), 10.0);
        assert_eq!(slider_value_at_vertical(50.0, 100.0, 0.0, 10.0, 1.0), 5.0);
    }

    #[test]
    fn vertical_clamps_like_horizontal() {
        assert_eq!(slider_value_at_vertical(-30.0, 100.0, 0.0, 10.0, 1.0), 10.0);
        assert_eq!(slider_value_at_vertical(400.0, 100.0, 0.0, 10.0, 1.0), 0.0);
    }

    #[test]
    fn fraction_stays_normalized() {
        assert!(matches!(
            fraction(1.4),
            Length::Definite(DefiniteLength::Fraction(v)) if (v - 1.0).abs() < 1e-6
        ));
        assert!(matches!(
            fraction(-0.2),
            Length::Definite(DefiniteLength::Fraction(v)) if v.abs() < 1e-6
        ));
    }
}

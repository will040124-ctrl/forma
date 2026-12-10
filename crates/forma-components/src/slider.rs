use std::{cell::Cell, marker::PhantomData, rc::Rc, time::Instant};

use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, BoxShadow, Context, Corners, DefiniteLength, Div, ElementId, FocusHandle, KeyDownEvent,
    Length, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point,
    Role, ScrollDelta, ScrollEvent, Stateful, Window, canvas, div, point, prelude::*, px, rgb,
    rgba, size,
};

use crate::{
    Icon, IconSource,
    support::{cap_finish, cap_shadow, sub_id, well_finish},
};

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

fn fraction(value: f32) -> Length {
    Length::Definite(DefiniteLength::Fraction(value.clamp(0.0, 1.0)))
}

/// Slider with an inset lane, circular thumb, optional value chip and
/// caller-owned drag state. Horizontal by default; `fill` takes the parent's
/// width instead of a fixed one, and `vertical` flips the axis.
pub struct Slider<V> {
    id: ElementId,
    value: f32,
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

    pub fn tactile(self) -> Self {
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
            group = group.child(
                div()
                    .flex_none()
                    .child(Icon::new(icon, 15.0, palette.text).into_element()),
            );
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
        let norm = ((self.value - self.min) / (self.max - self.min).max(1e-6)).clamp(0.0, 1.0);
        let min = self.min;
        let max = self.max;
        let step = self.step;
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
            .aria_label(self.label.unwrap_or_else(|| {
                if vertical {
                    "竖向滑块".into()
                } else {
                    "滑块".into()
                }
            }))
            .aria_numeric_value(f64::from(self.value))
            .aria_min_numeric_value(f64::from(self.min))
            .aria_max_numeric_value(f64::from(self.max))
            .aria_numeric_value_step(f64::from(step))
            .aria_description(if self.error { "数值有误" } else { "" })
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
        let shadow = cap_shadow(palette);
        root = root.child(
            canvas(
                move |_, window, cx| {
                    window.use_keyed_state(visual_id.clone(), cx, |_, _| {
                        SliderSpringState::new()
                    })
                },
                move |bounds, visual, window, cx| {
                    paint_origin.set((f32::from(bounds.origin.x), f32::from(bounds.origin.y)));
                    paint_extent.set(if vertical {
                        f32::from(bounds.size.height)
                    } else {
                        f32::from(bounds.size.width)
                    });
                    let pressing = !disabled && paint_drag.get();
                    let engaged = !disabled
                        && (pressing
                            || paint_hovered.get()
                            || bounds.contains(&window.mouse_position()));
                    let (engage, press) = visual.update(cx, |state, _| {
                        state.step(engaged, pressing, reduced, window)
                    });
                    paint_track(
                        window, bounds, palette, &shadow, vertical, center, band, norm, engage,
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
                .rounded(px(metrics.control_radius))
                .bg(rgb(palette.card))
                .border_1()
                .border_color(rgb(palette.border))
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
        let drag_down = drag.clone();
        let drag_move = drag.clone();
        let drag_up = drag.clone();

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

        let wheel_step = self.wheel_step;
        let wheel_change = self.on_change.clone();
        let current_value = self.value;
        root = root
            .track_focus(&self.focus)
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
                        focus.focus(window, cx);
                        cx.stop_propagation();
                        drag_down.set(true);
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
                    if !drag_move.get() {
                        return;
                    }
                    let value = resolve(event.position, origin_move.get(), extent_move.get());
                    change(view, value, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener({
                    let drag_up = drag_up.clone();
                    move |_: &mut V, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<V>| {
                        drag_up.set(false);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener({
                    let drag_up = drag_up.clone();
                    move |_: &mut V, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<V>| {
                        drag_up.set(false);
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    let increment = if step > 0.0 {
                        step
                    } else {
                        (max - min) / 100.0
                    };
                    let next = match event.keystroke.key.as_str() {
                        "left" | "down" => self.value - increment,
                        "right" | "up" => self.value + increment,
                        "home" => min,
                        "end" => max,
                        _ => return,
                    };
                    cx.stop_propagation();
                    change(view, next.clamp(min, max), window, cx);
                },
            ));

        root
    }
}

struct SliderSpringState {
    engage: MotionValue,
    press: MotionValue,
    last: Option<Instant>,
}

impl SliderSpringState {
    fn new() -> Self {
        Self {
            engage: MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
            press: MotionValue::new(0.0, MotionPreset::Snappy).with_bounded_spring(),
            last: None,
        }
    }

    fn step(&mut self, engaged: bool, pressing: bool, reduced: bool, window: &mut Window) -> (f32, f32) {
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

/// Builds a subpixel-antialiased capsule (or exact circle when `w == h`) using
/// cubic Bézier quarter-arcs so thin animated rails swell smoothly without
/// integer-pixel stair-stepping.
pub(crate) fn smooth_capsule_path(bounds: Bounds<Pixels>) -> Option<gpui::Path> {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 0.05 || h <= 0.05 {
        return None;
    }
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let x1 = x0 + w;
    let y1 = y0 + h;
    let r = (w.min(h) * 0.5).max(0.0);
    let k = r * 0.552_284_75;
    let mut b = PathBuilder::fill();
    b.move_to(point(px(x0 + r), px(y0)));
    b.line_to(point(px(x1 - r), px(y0)));
    b.cubic_bezier_to(
        point(px(x1), px(y0 + r)),
        point(px(x1 - r + k), px(y0)),
        point(px(x1), px(y0 + r - k)),
    );
    b.line_to(point(px(x1), px(y1 - r)));
    b.cubic_bezier_to(
        point(px(x1 - r), px(y1)),
        point(px(x1), px(y1 - r + k)),
        point(px(x1 - r + k), px(y1)),
    );
    b.line_to(point(px(x0 + r), px(y1)));
    b.cubic_bezier_to(
        point(px(x0), px(y1 - r)),
        point(px(x0 + r - k), px(y1)),
        point(px(x0), px(y1 - r + k)),
    );
    b.line_to(point(px(x0), px(y0 + r)));
    b.cubic_bezier_to(
        point(px(x0 + r), px(y0)),
        point(px(x0), px(y0 + r - k)),
        point(px(x0 + r - k), px(y0)),
    );
    b.close();
    b.build().ok()
}

pub(crate) fn smooth_circle_ring_path(
    center: Point<Pixels>,
    radius: f32,
    stroke: f32,
) -> Option<gpui::Path> {
    if radius <= 0.25 || stroke <= 0.05 {
        return None;
    }
    let cx = f32::from(center.x);
    let cy = f32::from(center.y);
    let k = radius * 0.552_284_75;
    let mut b = PathBuilder::stroke(px(stroke));
    b.move_to(point(px(cx), px(cy - radius)));
    b.cubic_bezier_to(
        point(px(cx + radius), px(cy)),
        point(px(cx + k), px(cy - radius)),
        point(px(cx + radius), px(cy - k)),
    );
    b.cubic_bezier_to(
        point(px(cx), px(cy + radius)),
        point(px(cx + radius), px(cy + k)),
        point(px(cx + k), px(cy + radius)),
    );
    b.cubic_bezier_to(
        point(px(cx - radius), px(cy)),
        point(px(cx - k), px(cy + radius)),
        point(px(cx - radius), px(cy + k)),
    );
    b.cubic_bezier_to(
        point(px(cx), px(cy - radius)),
        point(px(cx - radius), px(cy - k)),
        point(px(cx - k), px(cy - radius)),
    );
    b.close();
    b.build().ok()
}

fn paint_track(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    palette: ControlPalette,
    shadow: &[BoxShadow],
    vertical: bool,
    center: f32,
    band: f32,
    value: f32,
    engage: f32,
    press: f32,
) {
    let thickness = 4.0 + 3.4 * engage;
    let travel = if vertical {
        f32::from(bounds.size.height) - band
    } else {
        f32::from(bounds.size.width)
    };
    let travel = (travel - THUMB).max(0.0);
    let start = THUMB_RADIUS + if vertical { band } else { 0.0 };
    let lane = |offset: f32, length: f32| {
        let cross = center - thickness * 0.5;
        let (origin, size) = if vertical {
            (
                point(px(cross), px(start + offset)),
                size(px(thickness), px(length)),
            )
        } else {
            (
                point(px(start + offset), px(cross)),
                size(px(length), px(thickness)),
            )
        };
        Bounds {
            origin: bounds.origin + origin,
            size,
        }
    };
    let well = rgba(palette.elevation().well_bg);
    let well_hover = rgba(palette.elevation().well_hover);
    let rail_color = gpui::Rgba {
        r: well.r + (well_hover.r - well.r) * engage,
        g: well.g + (well_hover.g - well.g) * engage,
        b: well.b + (well_hover.b - well.b) * engage,
        a: well.a + (well_hover.a - well.a) * engage,
    };
    if let Some(rail) = smooth_capsule_path(lane(0.0, travel)) {
        window.paint_path(rail, well_finish(rail_color, vertical));
    }
    if value > 0.0 {
        let offset = if vertical {
            travel * (1.0 - value)
        } else {
            0.0
        };
        let fill_len = (travel * value).max(thickness);
        if let Some(active_fill) = smooth_capsule_path(lane(offset, fill_len.min(travel))) {
            window.paint_path(active_fill, cap_finish(rgb(palette.accent), 0.0));
        }
    }
    let diameter = (14.5 + 3.5 * engage + 1.4 * press).clamp(14.0, 20.0);
    let r = diameter * 0.5;
    let pos = if vertical {
        bounds.origin + point(px(center), px(start + travel * (1.0 - value)))
    } else {
        bounds.origin + point(px(start + travel * value), px(center))
    };
    if engage > 0.01 || press > 0.01 {
        let halo_r = r + 3.2 * engage + 1.8 * press;
        let halo_bounds = Bounds {
            origin: pos - point(px(halo_r), px(halo_r)),
            size: size(px(halo_r * 2.0), px(halo_r * 2.0)),
        };
        let halo_alpha = (0.075 * engage + 0.045 * press).clamp(0.0, 0.12);
        if let Some(halo) = smooth_capsule_path(halo_bounds) {
            window.paint_path(halo, rgb(palette.accent).opacity(halo_alpha));
        }
    }
    let thumb = Bounds {
        origin: pos - point(px(r), px(r)),
        size: size(px(diameter), px(diameter)),
    };
    window.paint_drop_shadows(thumb, Corners::all(px(r)), shadow);
    if let Some(knob) = smooth_capsule_path(thumb) {
        window.paint_path(knob, cap_finish(rgb(0xf2f4f7), press));
    }
    if let Some(rim) = smooth_circle_ring_path(pos, (r - 0.5).max(0.5), 1.0) {
        window.paint_path(rim, rgba(palette.elevation().cap_border));
    }
}

pub type TactileSlider<V> = Slider<V>;

#[cfg(test)]
mod tests {
    use super::*;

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

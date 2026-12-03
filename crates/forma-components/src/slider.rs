use std::{
    cell::Cell,
    marker::PhantomData,
    rc::Rc,
};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, DefiniteLength, Div, ElementId, FocusHandle, KeyDownEvent, Length, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, Stateful, Window, canvas,
    div, prelude::*, px, rgb, rgba,
};

const THUMB: f32 = 18.0;
const THUMB_RADIUS: f32 = THUMB * 0.5;
const LANE: f32 = 6.0;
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

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let id = self.id;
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

        let band = if vertical && self.show_value { CHIP_BAND } else { 0.0 };
        let cross = if vertical && self.show_value { 48.0 } else { CROSS };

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
            .aria_label(if vertical { "竖向滑块" } else { "滑块" })
            .aria_numeric_value(f64::from(self.value))
            .aria_min_numeric_value(f64::from(self.min))
            .aria_max_numeric_value(f64::from(self.max))
            .aria_description(if self.error { "数值有误" } else { "" })
            .border_2()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0x00000000)
            })
            .focus_visible(move |style| style.border_color(rgb(ring)))
            .track_focus(&self.focus)
            .cursor_pointer();

        root = if vertical || !self.fill {
            root.w(px(root_w))
        } else {
            root.w_full()
        };

        root = root.child(
            canvas(
                move |bounds, _, _| bounds,
                move |_outer, bounds, _window, _| {
                    paint_origin.set((
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                    ));
                    paint_extent.set(if vertical {
                        f32::from(bounds.size.height)
                    } else {
                        f32::from(bounds.size.width)
                    });
                },
            )
            .absolute()
            .size_full(),
        );

        // Lane box: inset by the thumb radius on both ends, so its extent is
        // exactly the thumb travel. `.absolute()` alone is the containing block
        // for the children; adding `.relative()` would put this box back in flow.
        let mut lane_box = div().absolute();
        lane_box = if vertical {
            lane_box
                .top(px(THUMB_RADIUS + band))
                .bottom(px(THUMB_RADIUS))
                .left(px(0.0))
                .w(px(cross))
        } else {
            lane_box
                .left(px(THUMB_RADIUS))
                .right(px(THUMB_RADIUS))
                .top(px(0.0))
                .h(px(root_h))
        };

        let lane_offset = if vertical {
            (cross - LANE) * 0.5
        } else if self.show_value {
            34.0 - LANE * 0.5
        } else {
            (CROSS - LANE) * 0.5
        };

        let mut lane = div()
            .absolute()
            .rounded_full()
            .bg(rgb(palette.surface_pressed));
        let mut fill = div().absolute().rounded_full().bg(rgb(palette.text));
        lane = if vertical {
            lane.top(px(0.0))
                .bottom(px(0.0))
                .left(px(lane_offset))
                .w(px(LANE))
        } else {
            lane.left(px(0.0))
                .right(px(0.0))
                .top(px(lane_offset))
                .h(px(LANE))
        };
        fill = if vertical {
            fill.bottom(px(0.0))
                .left(px(lane_offset))
                .w(px(LANE))
                .h(fraction(norm))
        } else {
            fill.left(px(0.0))
                .top(px(lane_offset))
                .h(px(LANE))
                .w(fraction(norm))
        };
        lane_box = lane_box.child(lane).child(fill);
        root = root.child(lane_box);

        // Thumb rail: inset by a full thumb on the far end only, so a fraction
        // of it lands the thumb's leading edge exactly on the lane position.
        let mut rail = div().absolute();
        rail = if vertical {
            rail.top(px(THUMB + band))
                .bottom(px(0.0))
                .left(px(0.0))
                .w(px(cross))
        } else {
            rail.left(px(0.0))
                .right(px(THUMB))
                .top(px(0.0))
                .h(px(root_h))
        };

        let thumb_center = if vertical {
            (cross - THUMB) * 0.5
        } else if self.show_value {
            34.0 - THUMB_RADIUS
        } else {
            (CROSS - THUMB) * 0.5
        };

        let mut thumb = div()
            .absolute()
            .w(px(THUMB))
            .h(px(THUMB))
            .rounded_full()
            .bg(rgb(palette.text))
            .border_2()
            .border_color(rgb(palette.card))
            .child(
                div()
                    .absolute()
                    .left(px(6.0))
                    .top(px(6.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(rgb(palette.on_accent)),
            );
        thumb = if vertical {
            thumb.bottom(fraction(norm)).left(px(thumb_center))
        } else {
            thumb.left(fraction(norm)).top(px(thumb_center))
        };
        rail = rail.child(thumb);
        root = root.child(rail);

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

        root = root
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
                        drag_down.set(true);
                        let value = resolve(
                            event.position,
                            origin_down.get(),
                            extent_down.get(),
                        );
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
                    move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                        drag_up.set(false);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener({
                    let drag_up = drag_up.clone();
                    move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                        drag_up.set(false);
                    }
                }),
            )
            .on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    let next = match event.keystroke.key.as_str() {
                        "left" | "down" => self.value - step,
                        "right" | "up" => self.value + step,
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
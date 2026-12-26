use std::{cell::Cell, marker::PhantomData, rc::Rc, time::Instant};

use forma_layout::MorphRect;
use forma_spatial::{SemanticLevel, SpatialCanvas};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Role, ScrollDelta, ScrollEvent, Stateful, Window, canvas, div,
    prelude::*, px, rgb, rgba,
};

use crate::{ControlFeedback, ReliefKind, ReliefMotion};
use crate::dialog::selected_material;
use crate::material_state::MaterialState;
use crate::motion_clock::morph_face;
use crate::primitives::{Shape, ShapeOutline};

#[derive(Clone)]
pub struct SpatialItem {
    pub id: u64,
    pub rect: MorphRect,
    pub label: String,
    pub exponent: f32,
    pub material: Option<MaterialState>,
}

impl SpatialItem {
    pub fn new(id: u64, rect: MorphRect) -> Self {
        Self {
            id,
            rect,
            label: String::new(),
            exponent: 4.0,
            material: None,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn exponent(mut self, exponent: f32) -> Self {
        self.exponent = exponent.clamp(1.0, 8.0);
        self
    }

    pub fn material(mut self, material: MaterialState) -> Self {
        self.material = Some(material);
        self
    }

    fn displayed_rect(&self, selection: Option<u64>, scale: f32) -> MorphRect {
        if selection != Some(self.id) || scale == 1. {
            return self.rect;
        }
        let [x, y] = self.rect.center();
        let (w, h) = (self.rect.w * scale, self.rect.h * scale);
        MorphRect::new(x - w * 0.5, y - h * 0.5, w, h)
    }
}

#[derive(Default, Clone, Copy)]
struct Pan {
    last: Option<(f32, f32)>,
    distance: f32,
}

/// Transformed screen rect for a world-space item.
pub fn item_screen_rect(canvas: &SpatialCanvas, rect: MorphRect) -> (f32, f32, f32, f32) {
    let camera = canvas.camera();
    let p = camera.world_to_screen([rect.x, rect.y]);
    let zoom = camera.zoom.max(1e-4);
    (p[0], p[1], rect.w * zoom, rect.h * zoom)
}

/// Topmost item under a viewport-local point, using the transformed shape test.
pub fn spatial_hit(canvas: &SpatialCanvas, items: &[SpatialItem], screen: [f32; 2]) -> Option<u64> {
    items
        .iter()
        .rev()
        .find_map(|item| canvas.hit_superellipse(screen, item.rect, item.exponent).then_some(item.id))
}

/// Advances a [`SpatialCanvas`] once per frame and keeps animation frames
/// coming while its springs are unsettled. Stateless canvases cannot tick
/// themselves, so every host must call this from `render`.
pub struct SpatialTicker {
    last: Instant,
}

impl Default for SpatialTicker {
    fn default() -> Self {
        Self::new()
    }
}

impl SpatialTicker {
    pub fn new() -> Self {
        Self {
            last: Instant::now(),
        }
    }

    /// Advances the springs without touching the window. Useful in tests and
    /// when the host drives animation frames itself.
    pub fn advance(&mut self, canvas: &mut SpatialCanvas, dt: f32) -> bool {
        canvas.step(dt.max(1.0 / 240.0))
    }

    /// Returns `true` while the canvas is still moving.
    pub fn tick(&mut self, canvas: &mut SpatialCanvas, window: &mut Window) -> bool {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last = now;
        let active = self.advance(canvas, dt);
        if active {
            window.request_animation_frame();
        }
        active
    }
}

/// Camera-driven spatial viewport. The caller owns the canvas springs and
/// receives every proposed camera through `on_canvas`; this component never
/// hides motion state in an internal copy.
pub struct SpatialViewport<V> {
    id: ElementId,
    canvas: SpatialCanvas,
    items: Vec<SpatialItem>,
    selected: Option<u64>,
    level: SemanticLevel,
    background: Option<Rc<dyn Fn() -> AnyElement>>,
    follow_zoom: Option<f32>,
    selection_scale: f32,
    reduced: bool,
    transparent_bg: bool,
    focus: FocusHandle,
    width: f32,
    height: f32,
    on_canvas: Rc<dyn Fn(&mut V, SpatialCanvas, &mut Window, &mut Context<V>)>,
    on_select: Option<Rc<dyn Fn(&mut V, u64, &mut Window, &mut Context<V>)>>,
    on_activate: Option<Rc<dyn Fn(&mut V, u64, &mut Window, &mut Context<V>)>>,
    detail: Option<Rc<dyn Fn(u64, SemanticLevel) -> AnyElement>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> SpatialViewport<V> {
    pub fn new(
        id: ElementId,
        canvas: SpatialCanvas,
        items: Vec<SpatialItem>,
        focus: &FocusHandle,
        on_canvas: impl Fn(&mut V, SpatialCanvas, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            canvas,
            items,
            selected: None,
            level: SemanticLevel::Object,
            background: None,
            follow_zoom: None,
            selection_scale: 1.0,
            reduced: false,
            transparent_bg: false,
            focus: focus.clone(),
            width: 640.0,
            height: 420.0,
            on_canvas: Rc::new(on_canvas),
            on_select: None,
            on_activate: None,
            detail: None,
            _view: PhantomData,
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(100.0);
        self.height = height.max(100.0);
        self
    }

    pub fn selected(mut self, selected: Option<u64>) -> Self {
        self.selected = selected;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    pub fn level(mut self, level: SemanticLevel) -> Self {
        self.level = level;
        self
    }

    pub fn background(mut self, background: impl Fn() -> AnyElement + 'static) -> Self {
        self.background = Some(Rc::new(background));
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut V, u64, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Clicking an item centers it and zooms to `zoom`. The caller still owns
    /// the canvas and must tick it; this only proposes the new camera.
    pub fn follow_selection(mut self, zoom: f32) -> Self {
        self.follow_zoom = Some(zoom.max(0.01));
        self
    }

    /// Leaves the canvas background to the host (for gradient backdrops).
    pub fn transparent_background(mut self, transparent: bool) -> Self {
        self.transparent_bg = transparent;
        self
    }

    /// Scales the selected card itself around its center, independent of the
    /// camera. `1.0` disables it.
    pub fn selection_scale(mut self, scale: f32) -> Self {
        self.selection_scale = scale.clamp(1.0, 1.5);
        self
    }

    /// Per-item content chosen by the current semantic level. Use this for
    /// collection summaries, object labels and detail previews instead of
    /// shrinking one fixed label until the canvas looks empty.
    /// Called on a second click (or Enter) on the already selected item.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&mut V, u64, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    pub fn detail(
        mut self,
        detail: impl Fn(u64, SemanticLevel) -> AnyElement + 'static,
    ) -> Self {
        self.detail = Some(Rc::new(detail));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let viewport_id = self.id.clone();
        let width = self.width;
        let height = self.height;
        let reduced = self.reduced || cx.reduce_motion();
        let mut canvas_state = self.canvas;
        if reduced {
            canvas_state.settle_to_target();
        }
        let camera = canvas_state.camera();
        let items = Rc::new(self.items);
        let origin = Rc::new(Cell::new((0.0f32, 0.0f32)));
        let paint_origin = origin.clone();
        let pan = Rc::new(Cell::new(Pan::default()));
        let retain_pan = pan.clone();
        let selected_id = self.selected;
        let scale = self.selection_scale;
        let pointer_hit = {
            let origin = origin.clone();
            let items = items.clone();
            Rc::new(move |p: gpui::Point<gpui::Pixels>| {
                let (ox, oy) = origin.get();
                let screen = [f32::from(p.x) - ox, f32::from(p.y) - oy];
                items.iter().rev().find_map(|item| {
                    canvas_state.hit_superellipse(
                        screen, item.displayed_rect(selected_id, scale), item.exponent,
                    ).then_some(item.id)
                })
            })
        };
        let pending = Rc::new(Cell::new(canvas_state));
        let on_canvas = {
            let pending = pending.clone();
            let report = self.on_canvas;
            Rc::new(move |view: &mut V, mut next: SpatialCanvas, w: &mut Window, cx: &mut Context<V>| {
                if reduced || cx.reduce_motion() {
                    next.settle_to_target();
                }
                pending.set(next);
                report(view, next, w, cx);
            })
        };
        let can_select = self.on_select.is_some() || self.follow_zoom.is_some();
        let can_activate = self.on_activate.is_some();
        let choose = {
            let items = items.clone();
            let pending = pending.clone();
            let on_canvas = on_canvas.clone();
            let on_select = self.on_select;
            let on_activate = self.on_activate;
            let zoom = self.follow_zoom;
            Rc::new(move |view: &mut V, index: usize, w: &mut Window, cx: &mut Context<V>| {
                let item = &items[index];
                if selected_id == Some(item.id) && let Some(activate) = &on_activate {
                    activate(view, item.id, w, cx);
                    return;
                }
                if let Some(select) = &on_select {
                    select(view, item.id, w, cx);
                }
                if let Some(zoom) = zoom {
                    let mut next = pending.get();
                    next.focus(item.rect.center(), zoom);
                    on_canvas(view, next, w, cx);
                }
            })
        };

        let mut root = div()
            .id(viewport_id.clone())
            .role(Role::Canvas)
            .aria_label("空间视口")
            .relative()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(metrics.card_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus.clone().tab_stop(true))
            .tab_index(0);
        if !self.transparent_bg {
            root = root.bg(rgb(palette.canvas));
        }
        root = root
            .child(
                canvas(
                    move |bounds, _, _| bounds,
                    move |_outer, bounds, window, _| {
                        // Pan callbacks can repaint the entire stage between
                        // moves. Retain distance until the eventual click.
                        window.with_global_id("pan".into(), |id, w| {
                            w.with_element_state(id, |old: Option<Rc<Cell<Pan>>>, _| {
                                if let Some(old) = old {
                                    retain_pan.set(old.get());
                                }
                                ((), retain_pan)
                            })
                        });
                        paint_origin.set((
                            f32::from(bounds.origin.x),
                            f32::from(bounds.origin.y),
                        ));
                    },
                )
                .absolute()
                .size_full(),
            );

        if let Some(background) = &self.background {
            root = root.child(background());
        }

        for (index, item) in items.iter().enumerate() {
            let rect = item.displayed_rect(selected_id, scale);
            if !canvas_state.is_visible(&rect) {
                continue;
            }
            let (x, y, w, h) = item_screen_rect(&canvas_state, rect);
            if w < 1. || h < 1. {
                continue;
            }
            let selected = selected_id == Some(item.id);
            let enabled = can_select || (selected && can_activate);
            let dimmed = self.level == SemanticLevel::Focus && !selected;
            let exponent = item.exponent.clamp(1., 16.);
            let fill = if selected { palette.surface_hover } else { palette.card };
            let motion = ReliefMotion::default();
            let mut card = div()
                .id(ElementId::Name(format!("{:?}:item:{}", viewport_id, item.id).into()))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .role(if enabled { Role::Button } else { Role::Group })
                .aria_label(item.label.clone())
                .aria_selected(selected)
                .flex()
                .flex_col()
                .items_center()
                .justify_center();
            if enabled {
                let id = item.id;
                let choose = choose.clone();
                let pan = pan.clone();
                let hit = pointer_hit.clone();
                let focus = self.focus.clone();
                card = card
                    .cursor_pointer()
                    .relief_feedback(
                        palette, selected, reduced, ReliefKind::Inscription, motion.clone(),
                    )
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        match event {
                            ClickEvent::Keyboard(_) => (),
                            ClickEvent::Mouse(mouse)
                                if pan.get().distance > 6. || hit(mouse.down.position) != Some(id) =>
                            {
                                return;
                            }
                            _ if hit(event.position()) != Some(id) => return,
                            _ => (),
                        }
                        focus.focus(window, cx);
                        choose(view, index, window, cx);
                        cx.stop_propagation();
                    }));
            }
            if let Some(material) = &item.material {
                debug_assert!(
                    (material.exponent(cx) - exponent).abs() < 0.01,
                    "SpatialItem material exponent must match the item exponent"
                );
                card = card.child(Shape::new(w, h, exponent, fill).into_element().absolute().inset_0());
                card = if enabled {
                    selected_material(card, material.clone(), metrics.card_radius, None, selected, reduced)
                } else {
                    card.child(material.layer(metrics.card_radius))
                };
            } else {
                let light = motion.clone();
                card = card.child(canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let pose = light.pose();
                        morph_face(
                            ControlPalette { card: fill, ..palette },
                            exponent, pose.press, pose.hover, bounds, window,
                        );
                    },
                ).absolute().inset_0());
            }
            if selected {
                card = card.child(
                    ShapeOutline::new(w, h, exponent, palette.focus_ring, 1.)
                        .into_element().absolute().inset_0(),
                );
            }
            if dimmed {
                card = card.opacity(0.35);
            }
            if let Some(detail) = &self.detail {
                card = card.child(motion.wrap(detail(item.id, self.level)));
            } else if !item.label.is_empty() && w > 48.
                && (self.level != SemanticLevel::Collection || selected)
            {
                let ink = if selected { palette.text } else { palette.text_muted };
                let zoom = camera.zoom * if selected { scale } else { 1. };
                card = card.child(motion.wrap(
                    div()
                        .relative()
                        .text_size(px((11. * zoom).clamp(8., 18.)))
                        .text_color(rgb(ink))
                        .max_w(px((w - 12.).max(10.)))
                        .truncate()
                        .child(motion.lettering(item.label.clone(), ink, palette)),
                ));
            }
            root = root.child(card);
        }

        let scroll_canvas = on_canvas.clone();
        let scroll_pending = pending.clone();
        let origin_wheel = origin.clone();
        root = root
            .on_scroll(cx.listener(move |view, event: &ScrollEvent, window, cx| {
                let lines = match event.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y) / 36.,
                };
                if lines.abs() < 1e-3 {
                    return;
                }
                let (ox, oy) = origin_wheel.get();
                let mut next = scroll_pending.get();
                let z0 = next.zoom.target;
                let z1 = (z0 * (lines * 0.08).exp()).clamp(next.min_zoom, next.max_zoom);
                if (z1 - z0).abs() < 1e-4 {
                    return;
                }
                next.zoom_at(z1, [f32::from(event.position.x) - ox, f32::from(event.position.y) - oy]);
                scroll_canvas(view, next, window, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener({
                let focus = self.focus;
                let pan = pan.clone();
                let pending = pending.clone();
                let report = on_canvas.clone();
                move |view, event: &MouseDownEvent, window, cx| {
                    focus.focus(window, cx);
                    pan.set(Pan {
                        last: Some((f32::from(event.position.x), f32::from(event.position.y))),
                        distance: 0.,
                    });
                    let mut next = pending.get();
                    if next.inertia != [0., 0.] {
                        next.stop_inertia();
                        report(view, next, window, cx);
                    }
                }
            }))
            .on_mouse_move(cx.listener({
                let report = on_canvas.clone();
                let pending = pending.clone();
                let pan = pan.clone();
                move |view, event: &MouseMoveEvent, window, cx| {
                    let mut drag = pan.get();
                    let Some((lx, ly)) = drag.last else { return };
                    if event.pressed_button != Some(MouseButton::Left) {
                        pan.set(Pan::default());
                        return;
                    }
                    let x = f32::from(event.position.x);
                    let y = f32::from(event.position.y);
                    let (dx, dy) = (x - lx, y - ly);
                    if dx.abs() + dy.abs() < 0.01 {
                        return;
                    }
                    drag.distance += dx.hypot(dy);
                    drag.last = Some((x, y));
                    pan.set(drag);
                    let mut next = pending.get();
                    next.pan_by([dx, dy]);
                    report(view, next, window, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, {
                let pan = pan.clone();
                move |_: &MouseUpEvent, _, _| pan.set(Pan { last: None, ..pan.get() })
            })
            .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, _, _| {
                pan.set(Pan { last: None, ..pan.get() });
            })
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                let index = selected_id.and_then(|id| items.iter().position(|item| item.id == id));
                if matches!(key, "enter" | "space") {
                    let target = match index {
                        Some(i) if can_activate => i,
                        None if can_select && !items.is_empty() => 0,
                        _ => return,
                    };
                    cx.stop_propagation();
                    if !event.is_held {
                        choose(view, target, window, cx);
                    }
                    return;
                }
                if can_select && !items.is_empty() {
                    let target = match key {
                        "left" | "up" => index.map(|i| i.saturating_sub(1)),
                        "right" | "down" => index.map(|i| (i + 1).min(items.len() - 1)),
                        "home" => Some(0),
                        "end" => Some(items.len() - 1),
                        _ => None,
                    };
                    if let Some(target) = target {
                        cx.stop_propagation();
                        if index != Some(target) {
                            choose(view, target, window, cx);
                        }
                        return;
                    }
                }
                let mut next = pending.get();
                match key {
                    "left" => next.pan_by([40., 0.]),
                    "right" => next.pan_by([-40., 0.]),
                    "up" => next.pan_by([0., 40.]),
                    "down" => next.pan_by([0., -40.]),
                    "plus" | "=" => next.zoom_to(next.zoom.target * 1.1),
                    "minus" => next.zoom_to(next.zoom.target / 1.1),
                    _ => return,
                }
                cx.stop_propagation();
                on_canvas(view, next, window, cx);
            }));

        root.child(
            div()
                .absolute()
                .right(px(8.0))
                .top(px(8.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .bg(rgba(palette.canvas << 8 | 0xaa))
                .text_size(px(metrics.meta_size))
                .text_color(rgb(palette.text_muted))
                .child(format!("z {:.2}", camera.zoom)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_rect_uses_camera_zoom_and_center() {
        let canvas = SpatialCanvas::new([640.0, 420.0], 2.0, [100.0, 50.0], 0.2, 4.0);
        let rect = item_screen_rect(&canvas, MorphRect::new(90.0, 40.0, 20.0, 10.0));
        assert!((rect.0 - 300.0).abs() < 0.01);
        assert!((rect.1 - 190.0).abs() < 0.01);
        assert!((rect.2 - 40.0).abs() < 0.01);
        assert!((rect.3 - 20.0).abs() < 0.01);
    }

    #[test]
    fn ticker_advances_retargeted_zoom() {
        let mut canvas = SpatialCanvas::new([640.0, 420.0], 1.0, [0.0, 0.0], 0.2, 4.0);
        let mut ticker = SpatialTicker::new();
        canvas.zoom_to(2.0);
        let before = canvas.camera().zoom;
        assert!(ticker.advance(&mut canvas, 1.0 / 60.0));
        assert!(canvas.camera().zoom > before);
    }

    #[test]
    fn hit_test_respects_superellipse() {
        let canvas = SpatialCanvas::new([640.0, 420.0], 1.0, [0.0, 0.0], 0.2, 4.0);
        let items = vec![SpatialItem::new(7, MorphRect::new(-20.0, -20.0, 40.0, 40.0))];
        assert_eq!(spatial_hit(&canvas, &items, [320.0, 210.0]), Some(7));
        assert_eq!(spatial_hit(&canvas, &items, [10.0, 10.0]), None);
    }
}

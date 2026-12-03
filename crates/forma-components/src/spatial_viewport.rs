use std::{cell::Cell, marker::PhantomData, rc::Rc, time::Instant};

use forma_layout::MorphRect;
use forma_spatial::{SemanticLevel, SpatialCanvas};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Role, ScrollDelta, ScrollEvent, Stateful, Window, canvas, div,
    prelude::*, px, rgb, rgba,
};

use crate::material_state::{MaterialState, MaterialSurfaceState};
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
        let canvas_state = self.canvas;
        let camera = canvas_state.camera();
        let items = Rc::new(self.items);
        let origin = Rc::new(Cell::new((0.0f32, 0.0f32)));
        let paint_origin = origin.clone();
        let drag = Rc::new(Cell::new(None::<(f32, f32)>));
        let moved = Rc::new(Cell::new(0.0f32));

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
            .focus(move |style| style.border_color(rgb(palette.focus_ring)))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus);
        if !self.transparent_bg {
            root = root.bg(rgb(palette.canvas));
        }
        root = root
            .child(
                canvas(
                    move |bounds, _, _| bounds,
                    move |_outer, bounds, _window, _| {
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

        for item in items.iter() {
            if !canvas_state.is_visible(&item.rect) {
                continue;
            }
            let (mut x, mut y, mut w, mut h) = item_screen_rect(&canvas_state, item.rect);
            if w < 1.0 || h < 1.0 {
                continue;
            }
            let selected = self.selected == Some(item.id);
            if selected && self.selection_scale > 1.0 {
                let nw = w * self.selection_scale;
                let nh = h * self.selection_scale;
                x -= (nw - w) * 0.5;
                y -= (nh - h) * 0.5;
                w = nw;
                h = nh;
            }
            let dimmed = self.level == SemanticLevel::Focus && !selected;
            let exponent = item.exponent.clamp(1.0, 16.0);
            let fill = if selected {
                palette.surface_hover
            } else {
                palette.card
            };
            let mut card = div()
                .id(ElementId::Name(format!("{:?}:item:{}", viewport_id, item.id).into()))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .role(Role::Button)
                .aria_label(item.label.clone())
                .aria_selected(selected)
                .on_click(|_, _, _| {})
                .flex()
                .flex_col()
                .items_center()
                .justify_center();
            card = card.child(
                Shape::new(w, h, exponent, fill)
                    .into_element()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0)),
            );
            if selected {
                card = card.child(
                    ShapeOutline::new(w, h, exponent, palette.focus_ring, 1.5)
                        .into_element()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0)),
                );
            }
            if dimmed {
                card = card.opacity(0.35);
            }
            if let Some(material) = &item.material {
                debug_assert!(
                    (material.exponent(cx) - exponent).abs() < 0.01,
                    "SpatialItem material exponent must match the item exponent"
                );
                let hover = material.clone();
                let press = material.clone();
                let release = material.clone();
                let out = material.clone();
                card = card
                    .on_hover(cx.listener(move |_: &mut V, hovered: &bool, _, cx| {
                        hover.animate(
                            if *hovered {
                                MaterialSurfaceState::Hover
                            } else {
                                MaterialSurfaceState::Idle
                            },
                            cx,
                        );
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_: &mut V, _: &MouseDownEvent, _, cx| {
                            press.animate(MaterialSurfaceState::Press, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |_: &mut V, _: &MouseUpEvent, _, cx| {
                            release.animate(MaterialSurfaceState::Hover, cx);
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |_: &mut V, _: &MouseUpEvent, _, cx| {
                            out.animate(MaterialSurfaceState::Idle, cx);
                        }),
                    )
                    .child(material.layer(metrics.card_radius));
            }

            if let Some(detail) = &self.detail {
                card = card.child(detail(item.id, self.level));
            } else {
                let show_label = !item.label.is_empty()
                    && w > 48.0
                    && (self.level != SemanticLevel::Collection || selected);
                if show_label {
                    card = card.child(
                        div()
                            .relative()
                            .text_size(px((11.0_f32 * camera.zoom * if selected { self.selection_scale } else { 1.0 }).clamp(8.0_f32, 18.0_f32)))
                            .text_color(rgb(if selected {
                                palette.text
                            } else {
                                palette.text_muted
                            }))
                            .max_w(px((w - 12.0).max(10.0)))
                            .truncate()
                            .child(item.label.clone()),
                    );
                }
            }
            root = root.child(card);
        }

        let on_canvas = self.on_canvas.clone();
        let scroll_canvas = on_canvas.clone();
        let follow_canvas = on_canvas.clone();
        let key_canvas = on_canvas.clone();
        let key_follow = on_canvas.clone();
        let on_select = self.on_select.clone();
        let key_select = on_select.clone();
        let on_activate = self.on_activate.clone();
        let click_activate = on_activate.clone();
        let key_activate = on_activate.clone();
        let selected_click = self.selected;
        let follow_zoom = self.follow_zoom;
        let selected_key = self.selected;
        let handle = self.canvas;
        let items_click = items.clone();
        let items_keys = items_click.clone();
        let origin_wheel = origin.clone();
        let origin_click = origin.clone();

        root = root
            .on_scroll(cx.listener(
                move |view: &mut V,
                      event: &ScrollEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    let lines = match event.delta {
                        ScrollDelta::Lines(p) => p.y,
                        ScrollDelta::Pixels(p) => f32::from(p.y) / 36.0,
                    };
                    if lines.abs() < 1e-3 {
                        return;
                    }
                    let (ox, oy) = origin_wheel.get();
                    let z0 = handle.zoom.target;
                    let z1 = (z0 * (lines * 0.08).exp()).clamp(handle.min_zoom, handle.max_zoom);
                    if (z1 - z0).abs() < 1e-4 {
                        return;
                    }
                    let mut next = handle;
                    next.zoom_at(
                        z1,
                        [f32::from(event.position.x) - ox, f32::from(event.position.y) - oy],
                    );
                    scroll_canvas(view, next, window, cx);
                    cx.stop_propagation();
                },
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener({
                    let on_canvas = on_canvas.clone();
                    let focus = self.focus.clone();
                    let drag = drag.clone();
                    let moved = moved.clone();
                    move |view: &mut V,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                        drag.set(Some((
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                        )));
                        moved.set(0.0);
                        let mut next = handle;
                        next.stop_inertia();
                        on_canvas(view, next, window, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener({
                let on_canvas = on_canvas.clone();
                let drag = drag.clone();
                let moved = moved.clone();
                move |view: &mut V,
                      event: &MouseMoveEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    let Some((lx, ly)) = drag.get() else {
                        return;
                    };
                    let x = f32::from(event.position.x);
                    let y = f32::from(event.position.y);
                    let dx = x - lx;
                    let dy = y - ly;
                    if dx.abs() + dy.abs() < 0.01 {
                        return;
                    }
                    moved.set(moved.get() + (dx * dx + dy * dy).sqrt());
                    drag.set(Some((x, y)));
                    let mut next = handle;
                    next.pan_by([dx, dy]);
                    on_canvas(view, next, window, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, {
                let drag = drag.clone();
                cx.listener(move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                    drag.set(None);
                })
            })
            .on_mouse_up_out(MouseButton::Left, {
                let drag = drag.clone();
                cx.listener(move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                    drag.set(None);
                })
            })
            .on_click(cx.listener(move |view: &mut V, event: &ClickEvent, window: &mut Window, cx: &mut Context<V>| {
                if moved.get() > 6.0 || on_select.is_none() {
                    return;
                }
                let (ox, oy) = origin_click.get();
                let position = event.position();
                let local = (
                    f32::from(position.x) - ox,
                    f32::from(position.y) - oy,
                );
                if let Some(id) = spatial_hit(&handle, &items_click, [local.0, local.1]) {
                    if selected_click == Some(id) {
                        if let Some(activate) = click_activate.as_ref() {
                            activate(view, id, window, cx);
                            return;
                        }
                    }
                    if let Some(select) = on_select.as_ref() {
                        select(view, id, window, cx);
                    }
                    for item in items_click.iter() {
                        if let Some(material) = &item.material {
                            material.animate(
                                if item.id == id {
                                    MaterialSurfaceState::Focus
                                } else {
                                    MaterialSurfaceState::Idle
                                },
                                cx,
                            );
                        }
                    }
                    if let Some(zoom) = follow_zoom {
                        if let Some(item) = items_click.iter().find(|item| item.id == id) {
                            let mut next = handle;
                            next.focus(item.rect.center(), zoom);
                            follow_canvas(view, next, window, cx);
                        }
                    }
                }
            }))
            .on_key_down(cx.listener({
                let items = items_keys.clone();
                let on_select = key_select.clone();
                let follow = key_follow.clone();
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    let key = event.keystroke.key.as_str();
                    if let Some(current) = selected_key
                        && let Some(index) = items.iter().position(|item| item.id == current)
                    {
                        if matches!(key, "enter" | "space") {
                            cx.stop_propagation();
                            if let Some(activate) = key_activate.as_ref() {
                                activate(view, current, window, cx);
                            }
                            return;
                        }
                        let target = match key {
                            "left" | "up" => Some(index.saturating_sub(1)),
                            "right" | "down" => Some((index + 1).min(items.len() - 1)),
                            "home" => Some(0),
                            "end" => Some(items.len().saturating_sub(1)),
                            _ => None,
                        };
                        if let Some(target) = target {
                            cx.stop_propagation();
                            if target != index {
                                let id = items[target].id;
                                if let Some(select) = on_select.as_ref() {
                                    select(view, id, window, cx);
                                }
                                for item in items.iter() {
                                    if let Some(material) = &item.material {
                                        material.animate(
                                            if item.id == id {
                                                MaterialSurfaceState::Focus
                                            } else {
                                                MaterialSurfaceState::Idle
                                            },
                                            cx,
                                        );
                                    }
                                }
                                if let Some(zoom) = follow_zoom {
                                    let mut next = handle;
                                    next.focus(items[target].rect.center(), zoom);
                                    follow(view, next, window, cx);
                                }
                            }
                            return;
                        }
                    }
                    let mut next = handle;
                    match key {
                        "left" => next.pan_by([40.0, 0.0]),
                        "right" => next.pan_by([-40.0, 0.0]),
                        "up" => next.pan_by([0.0, 40.0]),
                        "down" => next.pan_by([0.0, -40.0]),
                        "plus" | "=" => next.zoom_to(handle.zoom.target * 1.1),
                        "minus" => next.zoom_to(handle.zoom.target / 1.1),
                        _ => return,
                    }
                    cx.stop_propagation();
                    key_canvas(view, next, window, cx);
                }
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
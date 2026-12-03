use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::material_state::{MaterialState, MaterialSurfaceState};

/// Stable child id derived from a component id, so each instance keeps its own
/// hover state.
fn sub_id(id: &ElementId, suffix: &str) -> ElementId {
    ElementId::Name(format!("{id:?}:{suffix}").into())
}

/// Floating panel with a draggable titlebar. Position, size and drag state are
/// owned by the caller: the cell holds the window-space point of the last
/// mouse-down or mouse-move so `on_move` reports incremental deltas while the
/// titlebar is held.
pub struct FloatingWindow<V> {
    id: ElementId,
    title: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    focus: FocusHandle,
    drag: Rc<Cell<Option<(f32, f32)>>>,
    padding: f32,
    material: Option<AnyElement>,
    material_state: Option<MaterialState>,
    material_opacity: f32,
    children: Vec<AnyElement>,
    on_close: Option<Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>)>>,
    on_move: Option<Rc<dyn Fn(&mut V, f32, f32, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> FloatingWindow<V> {
    pub fn new(
        id: ElementId,
        title: impl Into<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        focus: &FocusHandle,
        drag: Rc<Cell<Option<(f32, f32)>>>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            x,
            y,
            width,
            height,
            focus: focus.clone(),
            drag,
            padding: 14.0,
            material: None,
            material_state: None,
            material_opacity: 0.55,
            children: Vec::new(),
            on_close: None,
            on_move: None,
            _view: PhantomData,
        }
    }

    pub fn on_close(
        mut self,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    pub fn on_move(
        mut self,
        handler: impl Fn(&mut V, f32, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_move = Some(Rc::new(handler));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    pub fn material(mut self, material: impl IntoElement) -> Self {
        self.material = Some(material.into_any_element());
        self
    }

    pub fn material_opacity(mut self, opacity: f32) -> Self {
        self.material_opacity = opacity.clamp(0.0, 1.0);
        self
    }

    pub fn material_state(mut self, state: MaterialState) -> Self {
        self.material_state = Some(state);
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let Self {
            id,
            title,
            x,
            y,
            width,
            height,
            focus,
            drag,
            padding,
            material,
            material_state,
            material_opacity,
            children,
            on_close,
            on_move,
            _view,
        } = self;

        let close = on_close.clone();
        let window_label = title.clone();
        let has_material = material.is_some() || material_state.is_some();
        let titlebar_bg = if has_material {
            rgba(0x00000000)
        } else {
            rgb(palette.surface)
        };
        let titlebar = div()
            .id(sub_id(&id, "titlebar"))
            .h(px(36.0))
            .flex_shrink_0()
            .px(px(padding))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .bg(titlebar_bg)
            .border_b_1()
            .border_color(if has_material {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            })
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                let drag = drag.clone();
                cx.listener(
                    move |_view: &mut V,
                          event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                        drag.set(Some((
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                        )));
                    },
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(palette.text))
                    .child(title),
            )
            .child(
                div()
                    .id(sub_id(&id, "close"))
                    .w(px(24.0))
                    .h(px(24.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(metrics.control_radius))
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(palette.text_muted))
                    .hover(move |style| style.bg(rgb(palette.surface_hover)))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(
                            move |view: &mut V,
                                  _event: &MouseDownEvent,
                                  window: &mut Window,
                                  cx: &mut Context<V>| {
                                cx.stop_propagation();
                                if let Some(close) = close.as_ref() {
                                    close(view, window, cx);
                                }
                            },
                        ),
                    )
                    .child("×".to_string()),
            );

        let mut content = div()
            .flex_1()
            .flex()
            .flex_col()
            .p(px(padding))
            .overflow_hidden();
        for child in children {
            content = content.child(child);
        }

        let mut root = div()
            .id(id)
            .role(Role::Window)
            .aria_label(window_label)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .border_1()
            .border_color(if has_material {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            })
            .rounded(px(metrics.card_radius))
            .tab_index(0)
            .track_focus(&focus)
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .on_mouse_up(MouseButton::Left, {
                let drag = drag.clone();
                cx.listener(
                    move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                        drag.set(None);
                    },
                )
            })
            .on_mouse_up_out(MouseButton::Left, {
                let drag = drag.clone();
                cx.listener(
                    move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                        drag.set(None);
                    },
                )
            })
            .on_mouse_move({
                let drag = drag.clone();
                let movement = on_move.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &MouseMoveEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        let Some((start_x, start_y)) = drag.get() else {
                            return;
                        };
                        let next_x = f32::from(event.position.x);
                        let next_y = f32::from(event.position.y);
                        if let Some(movement) = movement.as_ref() {
                            movement(view, next_x - start_x, next_y - start_y, window, cx);
                        }
                        drag.set(Some((next_x, next_y)));
                    },
                )
            });

        root = if has_material {
            root.bg(rgba(0x00000000))
        } else {
            root.bg(rgb(palette.card))
        };

        if let Some(state) = material_state {
            let hovered = Rc::new(Cell::new(false));
            let state_hover = state.clone();
            let state_down = state.clone();
            let state_up = state.clone();
            let state_out = state.clone();
            let hovered_hover = hovered.clone();
            let hovered_up = hovered.clone();
            let focus_hover = focus.clone();
            let focus_up = focus.clone();
            let focus_out = focus.clone();
            root = root
                .on_hover(cx.listener(move |_: &mut V, hovered_now, window, cx| {
                    hovered_hover.set(*hovered_now);
                    let next = if *hovered_now {
                        MaterialSurfaceState::Hover
                    } else if focus_hover.is_focused(window) {
                        MaterialSurfaceState::Focus
                    } else {
                        MaterialSurfaceState::Idle
                    };
                    state_hover.animate(next, cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_: &mut V, _: &MouseDownEvent, _window, cx| {
                        state_down.animate(MaterialSurfaceState::Press, cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |_: &mut V, _: &MouseUpEvent, window, cx| {
                        let next = if focus_up.is_focused(window) {
                            MaterialSurfaceState::Focus
                        } else if hovered_up.get() {
                            MaterialSurfaceState::Hover
                        } else {
                            MaterialSurfaceState::Idle
                        };
                        state_up.animate(next, cx);
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |_: &mut V, _: &MouseUpEvent, window, cx| {
                        let next = if focus_out.is_focused(window) {
                            MaterialSurfaceState::Focus
                        } else {
                            MaterialSurfaceState::Idle
                        };
                        state_out.animate(next, cx);
                    }),
                )
                .child(state.layer(metrics.card_radius));
        } else if let Some(material) = material {
            root = root.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .rounded(px(metrics.card_radius))
                    .overflow_hidden()
                    .opacity(material_opacity)
                    .child(material),
            );
        }

        root.child(titlebar).child(content)
    }
}

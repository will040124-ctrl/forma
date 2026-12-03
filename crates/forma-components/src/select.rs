use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::material_state::{MaterialState, MaterialSurfaceState};

/// Stable child id derived from a component id, so each instance keeps its own
/// hover state.
fn sub_id(id: &ElementId, suffix: &str) -> ElementId {
    ElementId::Name(format!("{id:?}:{suffix}").into())
}

/// Dropdown select. Open state, options and the current selection are owned by
/// the caller, which is expected to close the popup from `on_select`. Intended
/// for up to seven options; the popup caps at 240 px and does not scroll.
pub struct Select<V> {
    id: ElementId,
    options: Vec<String>,
    selected: Option<usize>,
    open: bool,
    focus: FocusHandle,
    width: f32,
    placeholder: String,
    error: bool,
    material_state: Option<MaterialState>,
    on_toggle: Option<Rc<dyn Fn(&mut V, &mut Window, &mut Context<V>)>>,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Select<V> {
    pub fn new(
        id: ElementId,
        options: Vec<String>,
        selected: Option<usize>,
        open: bool,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            options,
            selected,
            open,
            focus: focus.clone(),
            width: 200.0,
            placeholder: "请选择".to_string(),
            error: false,
            material_state: None,
            on_toggle: None,
            on_select: None,
            _view: PhantomData,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(80.0);
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn material_state(mut self, state: MaterialState) -> Self {
        self.material_state = Some(state);
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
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
            options,
            selected,
            open,
            focus,
            width,
            placeholder,
            error,
            material_state,
            on_toggle,
            on_select,
            _view,
        } = self;

        let count = options.len();
        let selected_index = selected.filter(|index| *index < count);
        let label = match selected_index {
            Some(index) => options[index].clone(),
            None => placeholder,
        };
        let label_color = if selected_index.is_some() {
            palette.text
        } else {
            palette.text_muted
        };

        let trigger_id = sub_id(&id, "trigger");
        let popup_id = sub_id(&trigger_id, "popup");

        let trigger = div()
            .id(trigger_id.clone())
            .role(Role::ComboBox)
            .aria_label(label.clone())
            .aria_description(if error { "输入有误" } else { "" })
            .aria_expanded(open)
            .h(px(34.0))
            .border_1()
            .border_color(if error {
                rgb(palette.error)
            } else {
                rgb(palette.border)
            })
            .px(px(10.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgb(palette.border))
            .bg(rgb(palette.card))
            .hover(move |style| style.bg(rgb(palette.card_hover)))
            .text_size(px(metrics.body_size))
            .text_color(rgb(label_color))
            .cursor_pointer()
            .tab_index(0)
            .track_focus(&focus)
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                let toggle = on_toggle.clone();
                cx.listener(
                    move |view: &mut V,
                          _event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                        if let Some(toggle) = toggle.as_ref() {
                            toggle(view, window, cx);
                        }
                    },
                )
            })
            .on_key_down({
                let toggle = on_toggle.clone();
                let select = on_select.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &KeyDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        match event.keystroke.key.as_str() {
                            "space" | "enter" => {
                                if let Some(toggle) = toggle.as_ref() {
                                    toggle(view, window, cx);
                                }
                            }
                            "escape" => {
                                if open {
                                    if let Some(toggle) = toggle.as_ref() {
                                        toggle(view, window, cx);
                                    }
                                }
                            }
                            "up" | "down" | "home" | "end" => {
                                if !open || count == 0 {
                                    return;
                                }
                                let next = match event.keystroke.key.as_str() {
                                    "up" => selected_index
                                        .map(|index| index.saturating_sub(1))
                                        .unwrap_or(0),
                                    "down" => selected_index
                                        .map(|index| (index + 1).min(count - 1))
                                        .unwrap_or(0),
                                    "home" => 0,
                                    _ => count - 1,
                                };
                                if Some(next) != selected_index {
                                    if let Some(select) = select.as_ref() {
                                        select(view, next, window, cx);
                                    }
                                }
                                cx.stop_propagation();
                            }
                            _ => {}
                        }
                    },
                )
            })
            .child(div().flex_1().min_w(px(0.0)).truncate().child(label))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(rgb(palette.text_muted))
                    .child("▾".to_string()),
            );

        let mut popup = None;
        if open {
            let mut body = div()
                .id(popup_id)
                .absolute()
                .top(px(38.0))
                .left(px(0.0))
                .w_full()
                .max_h(px(240.0))
                .p(px(4.0))
                .flex()
                .flex_col()
                .rounded(px(metrics.control_radius))
                .border_1()
                .border_color(if material_state.is_some() {
                    rgba(0x00000000)
                } else {
                    rgb(palette.border)
                })
                .bg(if material_state.is_some() {
                    rgba(0x00000000)
                } else {
                    rgb(palette.card)
                });

            if let Some(state) = material_state.clone() {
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
                body = body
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
                    .child(state.layer(metrics.control_radius));
            }

            for (index, option) in options.iter().enumerate() {
                let is_selected = selected_index == Some(index);
                let pick = on_select.clone();
                let mut row = div()
                    .id(sub_id(&trigger_id, &format!("option:{index}")))
                    .h(px(32.0))
                    .role(Role::ListBoxOption)
                    .aria_label(option.clone())
                    .aria_selected(is_selected)
                    .flex_shrink_0()
                    .px(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .rounded(px(metrics.control_radius))
                    .text_size(px(metrics.body_size))
                    .text_color(rgb(if is_selected {
                        palette.text
                    } else {
                        palette.text_muted
                    }))
                    .hover(move |style| style.bg(rgb(palette.surface_hover)))
                    .cursor_pointer()
                    .child(option.clone());
                if is_selected {
                    row = row.bg(rgb(palette.surface_hover));
                }
                row = row.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(
                        move |view: &mut V,
                              _event: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            if let Some(pick) = pick.as_ref() {
                                pick(view, index, window, cx);
                            }
                        },
                    ),
                );
                body = body.child(row);
            }
            popup = Some(body);
        }

        let mut container = div()
            .id(id)
            .relative()
            .w(px(width))
            .flex()
            .flex_col()
            .child(trigger);
        if let Some(popup) = popup {
            container = container.child(popup);
        }
        container
    }
}

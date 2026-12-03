use std::{marker::PhantomData, rc::Rc};

use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Role,
    Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use forma_theme::{ControlMetrics, ControlPalette};

use crate::support::sub_id;

/// Single-choice radio group. The group owns focus and arrow-key navigation;
/// the selected index stays with the caller.
pub struct RadioGroup<V> {
    id: ElementId,
    labels: Vec<String>,
    selected: usize,
    horizontal: bool,
    enabled: bool,
    error: bool,
    focus: FocusHandle,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> RadioGroup<V> {
    pub fn new(id: ElementId, labels: Vec<String>, selected: usize, focus: &FocusHandle) -> Self {
        Self {
            id,
            labels,
            selected,
            horizontal: true,
            enabled: true,
            error: false,
            focus: focus.clone(),
            on_select: None,
            _view: PhantomData,
        }
    }

    pub fn horizontal(mut self, horizontal: bool) -> Self {
        self.horizontal = horizontal;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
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
        let id = self.id;
        let count = self.labels.len();
        let selected = self.selected.min(count.saturating_sub(1));
        let enabled = self.enabled;
        let select = self.on_select.clone();
        let focus = self.focus.clone();

        let mut container = div()
            .id(id.clone())
            .flex()
            .gap(px(12.0))
            .px(px(2.0))
            .py(px(2.0))
            .rounded(px(metrics.control_radius))
            .role(Role::RadioGroup)
            .aria_label("单选组")
            .aria_description(if self.error { "选择有误" } else { "" })
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0x00000000)
            });
        container = if self.horizontal {
            container.flex_row().items_center()
        } else {
            container.flex_col()
        };

        if enabled {
            let keys = select.clone();
            container = container
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .track_focus(&focus)
                .tab_index(0)
                .on_key_down(cx.listener(
                    move |view: &mut V,
                          event: &KeyDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        if count == 0 {
                            return;
                        }
                        let last = count - 1;
                        let next = match event.keystroke.key.as_str() {
                            "left" | "up" => selected.saturating_sub(1),
                            "right" | "down" => (selected + 1).min(last),
                            "home" => 0,
                            "end" => last,
                            _ => return,
                        };
                        cx.stop_propagation();
                        if let Some(handler) = keys.as_ref() {
                            handler(view, next, window, cx);
                        }
                    },
                ));
        }

        for (index, label) in self.labels.iter().enumerate() {
            let is_selected = index == selected;
            let circle_bg = if is_selected {
                palette.accent
            } else {
                palette.surface_pressed
            };
            let mut circle = div()
                .w(px(16.0))
                .h(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(rgb(circle_bg));
            if is_selected {
                circle = circle.child(
                    div()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded_full()
                        .bg(rgb(palette.on_accent)),
                );
            }

            let mut option = div()
                .id(sub_id(&id, &format!("option:{index}")))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(4.0))
                .py(px(3.0))
                .rounded(px(metrics.control_radius))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_selected(is_selected)
                .text_size(px(metrics.body_size))
                .text_color(rgb(if is_selected || !enabled {
                    palette.text
                } else {
                    palette.text_muted
                }));

            if enabled {
                let focus = focus.clone();
                let handler = select.clone();
                option = option
                    .hover(move |style| style.bg(rgb(palette.surface_hover)))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(
                            move |view: &mut V,
                                  _: &MouseDownEvent,
                                  window: &mut Window,
                                  cx: &mut Context<V>| {
                                focus.focus(window, cx);
                                if let Some(handler) = handler.as_ref() {
                                    handler(view, index, window, cx);
                                }
                            },
                        ),
                    );
            }

            container = container.child(option.child(circle).child(label.clone()));
        }

        if enabled { container } else { container.opacity(0.45) }
    }
}
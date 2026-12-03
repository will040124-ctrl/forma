use std::{marker::PhantomData, rc::Rc};

use gpui::{Role, Toggled, 
    ClickEvent, Context, Div, ElementId, FocusHandle, Stateful, Window, div, prelude::*,
    px, rgb,
    rgba,
};
use forma_theme::{ControlMetrics, ControlPalette};

/// Checkbox row: a square mark plus a label. The caller owns the checked state
/// and replaces it from the callback.
pub struct Checkbox<V> {
    id: ElementId,
    label: String,
    checked: bool,
    enabled: bool,
    error: bool,
    focus: FocusHandle,
    on_toggle: Option<Rc<dyn Fn(&mut V, bool, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Checkbox<V> {
    pub fn new(
        id: ElementId,
        label: impl Into<String>,
        checked: bool,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            label: label.into(),
            checked,
            enabled: true,
            error: false,
            focus: focus.clone(),
            on_toggle: None,
            _view: PhantomData,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let id = self.id;
        let checked = self.checked;
        let label_text = self.label.clone();
        let enabled = self.enabled;
        let on_toggle = self.on_toggle.clone();
        // Group names are resolved innermost-first, so each instance needs its
        // own name or hovering one row would light up every checkbox.
        let group = format!("checkbox:{id:?}");

        let box_bg = if checked {
            palette.accent
        } else {
            palette.surface_pressed
        };
        let box_hover = if checked {
            palette.accent_hover
        } else {
            palette.surface_hover
        };

        let mut mark = div()
            .w(px(20.0))
            .h(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.0))
            .bg(rgb(box_bg));
        if checked {
            mark = mark.child(
                div()
                    .w(px(10.0))
                    .h(px(10.0))
                    .rounded(px(2.0))
                    .bg(rgb(palette.on_accent)),
            );
        }
        if enabled {
            mark = mark.group_hover(group.clone(), move |style| style.bg(rgb(box_hover)));
        }

        let label = div()
            .text_size(px(metrics.body_size))
            .text_color(rgb(if checked {
                palette.text
            } else {
                palette.text_muted
            }))
            .child(self.label);

        let mut row = div()
            .id(id)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(4.0))
            .py(px(3.0))
            .rounded(px(metrics.control_radius))
            .role(Role::CheckBox)
            .aria_label(label_text)
            .aria_description(if self.error { "输入有误" } else { "" })
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0x00000000)
            });

        if enabled {
            let focus = self.focus.clone();
            row = row
                .group(group)
                .hover(move |style| {
                    style
                        .bg(rgb(palette.surface_hover))
                        .text_color(rgb(palette.text))
                })
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .track_focus(&focus)
                .on_click(cx.listener(
                    move |view: &mut V,
                          _: &ClickEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        if let Some(handler) = on_toggle.as_ref() {
                            handler(view, !checked, window, cx);
                        }
                    },
                ))

        }

        row = row.child(mark).child(label);
        if enabled { row } else { row.opacity(0.45) }
    }
}
//! Token-driven tree list: indented rows with an expand/collapse chevron.
//! The caller flattens the visible rows, owns the selection and rebuilds the
//! rows after a toggle; the component only renders and reports intent.
//!
//! No scrolling is built in: size and clip the tree from the outside.

use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Role, SpringAnimation, SpringConfig, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

/// Indentation added per nesting level.
const INDENT: f32 = 16.0;
/// Width of the chevron column.
const CHEVRON_WIDTH: f32 = 16.0;
/// Left padding before the indentation is applied.
const ROW_PADDING: f32 = 6.0;
/// Default row height.
const DEFAULT_ROW_HEIGHT: f32 = 30.0;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeRow {
    pub label: String,
    pub depth: usize,
    pub expanded: bool,
    pub leaf: bool,
}

impl TreeRow {
    pub fn new(label: impl Into<String>, depth: usize) -> Self {
        Self {
            label: label.into(),
            depth,
            expanded: false,
            leaf: false,
        }
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }

    pub fn leaf(mut self, leaf: bool) -> Self {
        self.leaf = leaf;
        self
    }
}

pub struct Tree<V> {
    id: ElementId,
    rows: Vec<TreeRow>,
    selected: Option<usize>,
    focus: FocusHandle,
    row_height: f32,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    on_toggle: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Tree<V> {
    pub fn new(
        id: ElementId,
        rows: Vec<TreeRow>,
        selected: Option<usize>,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            rows,
            selected,
            focus: focus.clone(),
            row_height: DEFAULT_ROW_HEIGHT,
            on_select: None,
            on_toggle: None,
            _view: PhantomData,
        }
    }

    pub fn row_height(mut self, row_height: f32) -> Self {
        self.row_height = row_height.max(16.0);
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn on_toggle(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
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
        let container_id = self.id.clone();
        let focus = self.focus.clone();
        let selected = self.selected;
        let select = self.on_select.clone();
        let toggle = self.on_toggle.clone();
        let row_height = self.row_height;
        let row_count = self.rows.len();
        // `(leaf, expanded)` per row, so the keyboard can decide on toggling
        // without borrowing the row list inside the listener.
        let shapes: Rc<Vec<(bool, bool)>> = Rc::new(
            self.rows
                .iter()
                .map(|row| (row.leaf, row.expanded))
                .collect(),
        );

        let mut container = div()
            .id(container_id.clone())
            .role(Role::Tree)
            .aria_label("树")
            .flex()
            .flex_col()
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&focus)
            .tab_index(0)
            .on_key_down({
                let shapes = shapes.clone();
                let select = select.clone();
                let toggle = toggle.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &KeyDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        if row_count == 0 {
                            return;
                        }
                        match event.keystroke.key.as_str() {
                            "right" | "left" => {
                                let index = match selected {
                                    Some(index) => index,
                                    None => return,
                                };
                                let shape = match shapes.get(index) {
                                    Some(shape) => *shape,
                                    None => return,
                                };
                                let (leaf, expanded) = shape;
                                let want_expanded = event.keystroke.key.as_str() == "right";
                                if leaf || expanded == want_expanded {
                                    return;
                                }
                                if let Some(toggle) = toggle.as_ref() {
                                    toggle(view, index, window, cx);
                                }
                            }
                            key => {
                                let target = match key {
                                    "up" => Some(
                                        selected.map(|index| index.saturating_sub(1)).unwrap_or(0),
                                    ),
                                    "down" => Some(
                                        selected
                                            .map(|index| (index + 1).min(row_count - 1))
                                            .unwrap_or(0),
                                    ),
                                    "home" => Some(0),
                                    "end" => Some(row_count - 1),
                                    _ => None,
                                };
                                let target = match target {
                                    Some(target) => target,
                                    None => return,
                                };
                                if Some(target) == selected {
                                    return;
                                }
                                if let Some(select) = select.as_ref() {
                                    select(view, target, window, cx);
                                }
                            }
                        }
                    },
                )
            });

        for (index, row) in self.rows.iter().enumerate() {
            let is_selected = selected == Some(index);
            let indent = row.depth as f32 * INDENT;
            let glyph = if row.leaf {
                ""
            } else if row.expanded {
                "▾"
            } else {
                "▸"
            };

            let mut chevron = div()
                .id(ElementId::Name(
                    format!("{container_id:?}:chevron:{index}").into(),
                ))
                .relative()
                .w(px(CHEVRON_WIDTH))
                .h(px(row_height))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(metrics.meta_size))
                .text_color(rgb(palette.text_muted))
                .child(glyph.to_string());
            if !row.leaf {
                chevron = chevron.cursor_pointer().on_mouse_down(MouseButton::Left, {
                    let toggle = toggle.clone();
                    cx.listener(
                        move |view: &mut V,
                              _event: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            if let Some(toggle) = toggle.as_ref() {
                                toggle(view, index, window, cx);
                            }
                            // The chevron toggles; it must not select the row.
                            cx.stop_propagation();
                        },
                    )
                });
            }

            let mut row_element = div()
                .id(ElementId::Name(
                    format!("{container_id:?}:row:{index}").into(),
                ))
                .relative()
                .role(Role::TreeItem)
                .aria_label(row.label.clone())
                .aria_selected(is_selected)
                .aria_expanded(row.expanded)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .h(px(row_height))
                .pl(px(ROW_PADDING + indent))
                .pr(px(8.0))
                .rounded(px(metrics.control_radius))
                .text_size(px(metrics.body_size))
                .text_color(rgb(palette.text))
                .hover(move |style| style.bg(rgb(palette.surface_hover)))
                .cursor_pointer()
                .child(
                    div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .bg(rgb(palette.surface_hover))
                        .with_spring(
                            ElementId::Name(
                                format!("{container_id:?}:row:{index}:sel").into(),
                            ),
                            SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                                .to(if is_selected { 1.0 } else { 0.0 })
                                .with_epsilon(0.02),
                            |overlay, opacity| overlay.opacity(opacity),
                        ),
                );
            row_element = row_element.on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                let select = select.clone();
                cx.listener(
                    move |view: &mut V,
                          _event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                        if let Some(select) = select.as_ref() {
                            select(view, index, window, cx);
                        }
                    },
                )
            });

            container = container.child(
                row_element
                    .child(chevron)
                    .child(div().relative().flex_1().truncate().child(row.label.clone())),
            );
        }

        container
    }
}

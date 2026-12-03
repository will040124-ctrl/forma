//! Token-driven table: a fixed-column header over zebra-striped rows. The
//! caller owns the data, the selection and the scroll/size policy; the
//! component only renders and reports selection.

use std::{marker::PhantomData, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Role, SpringAnimation, SpringConfig, Stateful, Window, div, prelude::*, px, rgb,
};

/// Header row height.
const HEADER_HEIGHT: f32 = 30.0;
/// Default body row height.
const DEFAULT_ROW_HEIGHT: f32 = 34.0;
/// Horizontal padding inside a cell.
const CELL_PADDING: f32 = 12.0;

#[derive(Clone, Debug, PartialEq)]
pub struct TableColumn {
    pub title: String,
    pub width: f32,
}

impl TableColumn {
    pub fn new(title: impl Into<String>, width: f32) -> Self {
        Self {
            title: title.into(),
            width: width.max(16.0),
        }
    }
}

pub struct Table<V> {
    id: ElementId,
    columns: Vec<TableColumn>,
    rows: Vec<Vec<String>>,
    selected: Option<usize>,
    focus: FocusHandle,
    row_height: f32,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Table<V> {
    pub fn new(
        id: ElementId,
        columns: Vec<TableColumn>,
        rows: Vec<Vec<String>>,
        selected: Option<usize>,
        focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            columns,
            rows,
            selected,
            focus: focus.clone(),
            row_height: DEFAULT_ROW_HEIGHT,
            on_select: None,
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

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let focus = self.focus.clone();
        let table_key = format!("{:?}", self.id);
        let selected = self.selected;
        let select = self.on_select.clone();
        let columns = self.columns;
        let rows = self.rows;
        let row_height = self.row_height;
        let row_count = rows.len();

        let mut container = div()
            .id(self.id)
            .role(Role::Table)
            .aria_label("表格")
            .flex()
            .flex_col()
            .rounded(px(metrics.card_radius))
            .bg(rgb(palette.card))
            .border_1()
            .border_color(rgb(palette.border))
            .overflow_hidden()
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&focus)
            .tab_index(0)
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                cx.listener(
                    move |_view: &mut V,
                          _event: &MouseDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        focus.focus(window, cx);
                    },
                )
            })
            .on_key_down({
                let select = select.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &KeyDownEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        if row_count == 0 {
                            return;
                        }
                        // `selected` doubles as the keyboard cursor.
                        let target = match event.keystroke.key.as_str() {
                            "up" => {
                                Some(selected.map(|index| index.saturating_sub(1)).unwrap_or(0))
                            }
                            "down" => Some(
                                selected
                                    .map(|index| (index + 1).min(row_count - 1))
                                    .unwrap_or(0),
                            ),
                            "home" => Some(0),
                            "end" => Some(row_count - 1),
                            "enter" | "space" => selected,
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
                    },
                )
            });

        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(HEADER_HEIGHT))
            .bg(rgb(palette.surface))
            .border_b_1()
            .border_color(rgb(palette.border))
            .text_size(px(metrics.meta_size))
            .text_color(rgb(palette.text_muted));
        for column in &columns {
            header = header.child(
                div()
                    .w(px(column.width))
                    .flex_shrink_0()
                    .px(px(CELL_PADDING))
                    .truncate()
                    .child(column.title.clone()),
            );
        }
        container = container.child(header);

        for (index, row) in rows.iter().enumerate() {
            let is_selected = selected == Some(index);
            let background = if index % 2 == 1 {
                palette.surface
            } else {
                palette.card
            };
            let row_label = row.first().cloned().unwrap_or_default();
            let mut row_element = div()
                .id(ElementId::Name(format!("{table_key}:row:{index}").into()))
                .relative()
                .role(Role::Row)
                .aria_label(row_label)
                .aria_selected(is_selected)
                .flex()
                .flex_row()
                .items_center()
                .h(px(row_height))
                .bg(rgb(background))
                .text_size(px(metrics.body_size))
                .text_color(rgb(if is_selected {
                    palette.text
                } else {
                    palette.text_muted
                }))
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
                            ElementId::Name(format!("{table_key}:row:{index}:sel").into()),
                            SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                                .to(if is_selected { 1.0 } else { 0.0 })
                                .with_epsilon(0.02),
                            |overlay, opacity| overlay.opacity(opacity),
                        ),
                );
            if index + 1 < row_count {
                row_element = row_element.border_b_1().border_color(rgb(palette.border));
            }
            for (column, cell) in columns.iter().zip(row.iter()) {
                row_element = row_element.child(
                    div()
                        .relative()
                        .w(px(column.width))
                        .flex_shrink_0()
                        .px(px(CELL_PADDING))
                        .truncate()
                        .child(cell.clone()),
                );
            }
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
            container = container.child(row_element);
        }

        container
    }
}

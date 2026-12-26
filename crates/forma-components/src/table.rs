//! Token-driven table: a fixed-column header over zebra-striped rows. The
//! caller owns the data, the selection and the scroll/size policy; the
//! component only renders and reports selection.

use std::{marker::PhantomData, rc::Rc};

use crate::{feedback::Travel, list::{data_well, row_feedback}};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Role,
    Stateful, Window, div, prelude::*, px, rgb, rgba,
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
    reduced: bool,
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
            reduced: false,
            on_select: None,
            _view: PhantomData,
        }
    }

    pub fn row_height(mut self, row_height: f32) -> Self {
        self.row_height = row_height.max(16.0);
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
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
        let selected = self.selected.filter(|&i| i < self.rows.len());
        let reduced = self.reduced || cx.reduce_motion();
        let select = self.on_select.clone();
        let columns = self.columns;
        let rows = self.rows;
        let row_height = self.row_height;
        let row_count = rows.len();

        let mut container = div()
            .id(self.id)
            .role(Role::Table)
            .aria_label("表格")
            .relative()
            .flex()
            .flex_col()
            .rounded(px(metrics.card_radius))
            .border_1()
            .border_color(rgba(0))
            .overflow_hidden()
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&focus.clone().tab_stop(true))
            .tab_index(0)
            .child(data_well(palette, metrics.card_radius, &focus))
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
            .border_b_1()
            .border_color(rgb(palette.text).opacity(0.09))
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
            let row_label = row.first().cloned().unwrap_or_default();
            let mut row_element = div()
                .id(ElementId::Name(format!("{table_key}:row:{index}:{row_label}").into()))
                .relative()
                .role(Role::Row)
                .aria_label(row_label)
                .aria_selected(is_selected)
                .when(is_selected, |row| row.aria_active_descendant())
                .flex()
                .flex_row()
                .items_center()
                .h(px(row_height))
                .when(index % 2 == 1, |row| {
                    row.bg(rgb(palette.text).opacity(if palette.is_dark() { 0.032 } else { 0.022 }))
                })
                .when(index + 1 == row_count, |row| row.rounded(px(metrics.control_radius)))
                .text_size(px(metrics.body_size))
                .text_color(rgb(if is_selected {
                    palette.text
                } else {
                    palette.text_muted
                }));
            let ink = Travel::default();
            row_element = row_feedback(
                row_element, palette, metrics.control_radius, is_selected, select.is_some(), reduced, &ink,
            );
            for (column, cell) in columns.iter().zip(row.iter()) {
                row_element = row_element.child(ink.wrap(
                    div()
                        .relative()
                        .w(px(column.width))
                        .flex_shrink_0()
                        .px(px(CELL_PADDING))
                        .truncate()
                        .child(cell.clone()),
                ));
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

//! Token-driven tree list: indented rows with an expand/collapse chevron.
//! The caller flattens the visible rows, owns the selection and rebuilds the
//! rows after a toggle; the component only renders and reports intent.
//!
//! No scrolling is built in: size and clip the tree from the outside.

use std::{marker::PhantomData, rc::Rc};

use crate::{ControlFeedback, ReliefKind, ReliefMotion, feedback::Travel, list::row_feedback};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, PathBuilder,
    Role, Stateful, Window, canvas, div, point, prelude::*, px, rgb, rgba,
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
    reduced: bool,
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
            reduced: false,
            on_select: None,
            on_toggle: None,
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
        let selected = self.selected.filter(|&i| i < self.rows.len());
        let reduced = self.reduced || cx.reduce_motion();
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
            .track_focus(&focus.clone().tab_stop(true))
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
            let identity = format!("{container_id:?}:{index}:{}:{}", row.depth, row.label);
            let mut chevron = div()
                .id(ElementId::Name(format!("{identity}:chevron").into()))
                .relative()
                .flex_none()
                .w(px(CHEVRON_WIDTH))
                .h(px(row_height))
                .flex()
                .items_center()
                .justify_center();
            if !row.leaf {
                let expanded = row.expanded;
                let motion = ReliefMotion::default();
                let interactive = toggle.is_some();
                if let Some(toggle) = toggle.clone() {
                    let focus = focus.clone();
                    chevron = chevron
                        .cursor_pointer()
                        .block_mouse_except_scroll()
                        .relief_feedback(
                            palette, expanded, reduced, ReliefKind::Inscription, motion.clone(),
                        )
                        .on_mouse_down(MouseButton::Left, cx.listener(
                            move |view, _: &MouseDownEvent, window, cx| {
                                focus.focus(window, cx);
                                toggle(view, index, window, cx);
                                cx.stop_propagation();
                            },
                        ));
                }
                // The hinge and the row have separate hit areas. Rotate one
                // fixed stroke around its centre as the branch opens.
                chevron = chevron.child(canvas(
                    |_, _, _| (),
                    move |b, _, w, _| {
                        let pose = motion.pose();
                        let turn = if interactive { pose.selection } else { f32::from(expanded) };
                        let (sin, cos) = (turn * std::f32::consts::FRAC_PI_2).sin_cos();
                        let down = if pose.reduced { 0. } else { 1.1 * pose.press };
                        let vertex = |x: f32, y: f32| {
                            b.center() + point(px(x * cos - y * sin), px(x * sin + y * cos + down))
                        };
                        let mut path = PathBuilder::default().with_style(gpui::PathStyle::Stroke(
                            gpui::StrokeOptions {
                                line_width: 1.45,
                                line_cap: gpui::LineCap::Round,
                                line_join: gpui::LineJoin::Round,
                                miter_limit: 4.,
                            },
                        ));
                        path.move_to(vertex(-1.7, -3.4));
                        path.line_to(vertex(1.7, 0.));
                        path.line_to(vertex(-1.7, 3.4));
                        motion.paint_paths(w, &[path.build().ok()], palette.text_muted, 1., palette);
                    },
                ).size(px(14.)));
            }
            let mut row_element = div()
                .id(ElementId::Name(format!("{identity}:row").into()))
                .relative()
                .role(Role::TreeItem)
                .aria_label(row.label.clone())
                .aria_selected(is_selected)
                .when(is_selected, |row| row.aria_active_descendant())
                .when(!row.leaf, |item| item.aria_expanded(row.expanded))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .h(px(row_height))
                .pl(px(ROW_PADDING + indent))
                .pr(px(8.0))
                .rounded(px(metrics.control_radius))
                .text_size(px(metrics.body_size))
                .text_color(rgb(palette.text));
            let ink = Travel::default();
            row_element = row_feedback(
                row_element, palette, metrics.control_radius, is_selected, select.is_some(), reduced, &ink,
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
                    .child(ink.wrap(div().relative().flex_1().truncate().child(row.label.clone()))),
            );
        }

        container
    }
}

#[cfg(test)]
#[gpui::test]
fn disclosure_is_independent_of_row_selection_and_keeps_keyboard_focus(cx: &mut gpui::TestAppContext) {
    use std::cell::Cell;
    struct View(FocusHandle, Rc<Cell<(usize, bool)>>);
    impl Render for View {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (selected, open) = self.1.get();
            Tree::<Self>::new(
                "tree".into(),
                vec![TreeRow::new("A", 0).expanded(open), TreeRow::new("B", 0).leaf(true)],
                Some(selected),
                &self.0,
            )
            .reduced_motion(true)
            .on_toggle(|s, index, _, cx| {
                assert_eq!(index, 0);
                let (selected, open) = s.1.get();
                s.1.set((selected, !open));
                cx.notify();
            })
            .on_select(|s, i, _, cx| {
                s.1.set((i, s.1.get().1));
                cx.notify();
            })
            .into_element(ControlPalette::LIGHT, ControlMetrics::DEFAULT, cx)
            .w(px(200.))
        }
    }
    let state = Rc::new(Cell::new((0, false)));
    let (_, window) = cx.add_window_view(|_, cx| View(cx.focus_handle(), state.clone()));
    window.simulate_click(point(px(66.), px(46.)), Default::default());
    assert_eq!(state.get(), (1, false));
    window.simulate_click(point(px(14.), px(16.)), Default::default());
    assert_eq!(state.get(), (1, true));
    window.simulate_keystrokes("home left");
    assert_eq!(state.get(), (0, false));
    window.simulate_keystrokes("right end");
    assert_eq!(state.get(), (1, true));
}

use std::{marker::PhantomData, rc::Rc};

use gpui::{
    Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Role,
    ScrollDelta, ScrollEvent, Stateful, Window, canvas, div, prelude::*, px, rgb, rgba,
};
use forma_interaction::{ScrollModel, VirtualList};
use forma_material::{SurfaceInset, SurfaceMaterial};
use forma_theme::{ControlMetrics, ControlPalette};
use crate::dialog::selected_material;
use crate::feedback::{Travel, interaction};
use crate::material_state::MaterialState;
use crate::scroll_area::scrollbar;
use crate::text_input::field_well;

/// The entire data viewport sits in one shallow cut. The floor transmits
/// the surrounding shell, and only individual rows respond to the pointer.
pub(crate) fn data_well(
    palette: ControlPalette,
    radius: f32,
    focus: &FocusHandle,
) -> impl IntoElement + use<> {
    let focus = focus.clone();
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let well = field_well(
                !palette.is_dark(), SurfaceMaterial::CeramicMatte,
                0., f32::from(focus.is_focused(w)),
            );
            forma_gpui::paint_surface_inset(w, b, radius, well);
        },
    ).absolute().inset_0()
}

/// Rows keep their measured outline and column positions. Only the ink
/// travels under the finger. Selection stays visible after release.
pub(crate) fn row_feedback(
    row: Stateful<Div>,
    palette: ControlPalette,
    radius: f32,
    selected: bool,
    enabled: bool,
    reduced: bool,
    travel: &Travel,
) -> Stateful<Div> {
    if !enabled {
        return row.when(selected, |row| {
            row.child(canvas(
                |_, _, _| (),
                move |b, (), w, _| {
                    let seat = SurfaceInset::row(palette.accent, 1., 0.);
                    forma_gpui::paint_surface_inset(w, b, radius, seat);
                },
            ).absolute().inset_0())
        });
    }
    let ink = travel.clone();
    row.cursor_pointer().child(interaction(selected, reduced, move |b, state, w| {
        ink.set(if state.reduced { 0. } else { 1.25 * state.press });
        let seat = SurfaceInset::row(palette.accent, state.choice_depth, state.hover);
        forma_gpui::paint_surface_inset(w, b, radius, seat);
    }))
}

#[derive(Clone, Default)]
pub struct ListItem {
    pub primary: String,
    pub secondary: String,
    pub trailing: String,
    pub material: Option<MaterialState>,
}

impl ListItem {
    pub fn new(primary: impl Into<String>) -> Self {
        Self {
            primary: primary.into(),
            secondary: String::new(),
            trailing: String::new(),
            material: None,
        }
    }

    pub fn secondary(mut self, secondary: impl Into<String>) -> Self {
        self.secondary = secondary.into();
        self
    }

    pub fn trailing(mut self, trailing: impl Into<String>) -> Self {
        self.trailing = trailing.into();
        self
    }

    pub fn material(mut self, material: MaterialState) -> Self {
        self.material = Some(material);
        self
    }
}

/// Stateless virtualized list. The caller owns scroll and selection state and
/// updates them from the callbacks; the component renders only visible rows.
pub struct ListControl<V> {
    id: ElementId,
    items: Vec<ListItem>,
    scroll: ScrollModel,
    selected: Option<usize>,
    focus: FocusHandle,
    width: f32,
    height: f32,
    row_height: f32,
    gap: f32,
    reduced: bool,
    selectable: bool,
    seekable: bool,
    on_scroll: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    on_select: Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>,
    on_key: Rc<dyn Fn(&mut V, &KeyDownEvent, &mut Window, &mut Context<V>)>,
    on_seek: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> ListControl<V> {
    pub fn new(
        id: ElementId,
        items: Vec<ListItem>,
        scroll: ScrollModel,
        focus: &FocusHandle,
        on_scroll: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
        on_select: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
        on_key: impl Fn(&mut V, &KeyDownEvent, &mut Window, &mut Context<V>) + 'static,
        on_seek: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        Self {
            id,
            items,
            scroll,
            selected: None,
            focus: focus.clone(),
            width: 320.0,
            height: 320.0,
            row_height: 44.0,
            gap: 4.0,
            reduced: false,
            selectable: true,
            seekable: true,
            on_scroll: Rc::new(on_scroll),
            on_select: Rc::new(on_select),
            on_key: Rc::new(on_key),
            on_seek: Rc::new(on_seek),
            _view: PhantomData,
        }
    }

    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    pub(crate) fn actions(mut self, selectable: bool, seekable: bool) -> Self {
        self.selectable = selectable;
        self.seekable = seekable;
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(120.0);
        self.height = height.max(80.0);
        self
    }

    pub fn row_height(mut self, height: f32, gap: f32) -> Self {
        self.row_height = height.max(20.0);
        self.gap = gap.max(0.0);
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let list_id = self.id.clone();
        let list = VirtualList::new(self.items.len(), self.row_height, self.gap);
        let visible = list.visible(&self.scroll);
        let selected = self.selected;
        let reduced = self.reduced || cx.reduce_motion();
        let focus = self.focus.clone();
        let select = self.on_select.clone();
        let scroll = self.on_scroll.clone();
        let key = self.on_key.clone();
        let seek = self.on_seek.clone();
        let width = self.width;
        let height = self.height;
        let row_stride = self.row_height + self.gap;
        let offset = self.scroll.offset;
        let scrollable = self.scroll.max_offset() > 0.;

        let mut container = div()
            .id(list_id.clone())
            .relative()
            .role(Role::ListBox)
            .aria_label(crate::control_text("列表", "List"))
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(metrics.card_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus.clone().tab_stop(!self.items.is_empty()))
            .when(!self.items.is_empty(), |list| list.tab_index(0))
            .child(data_well(palette, metrics.card_radius, &focus))
            .on_scroll({
                let scroll = scroll.clone();
                cx.listener(
                    move |view: &mut V,
                          event: &ScrollEvent,
                          window: &mut Window,
                          cx: &mut Context<V>| {
                        let lines = match event.delta {
                            ScrollDelta::Lines(p) => p.y,
                            ScrollDelta::Pixels(p) => f32::from(p.y) / 36.0,
                        };
                        if !scrollable || lines == 0. {
                            return;
                        }
                        scroll(view, -lines * row_stride, window, cx);
                        cx.stop_propagation();
                    },
                )
            })
            .on_key_down(cx.listener(
                move |view: &mut V,
                      event: &KeyDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    key(view, event, window, cx);
                },
            ));

        for index in visible {
            let top = list.offset_for(index) - offset;
            let item = &self.items[index];
            let is_selected = selected == Some(index);
            let material = item.material.clone();
            let select = select.clone();
            let focus = focus.clone();
            let mut row = div()
                .id(ElementId::Name(
                    format!("row:{index}:{}:{}", item.primary, item.secondary).into(),
                ))
                .role(Role::ListBoxOption)
                .aria_label(item.primary.clone())
                .aria_description(item.secondary.clone())
                .aria_selected(is_selected)
                .when(is_selected, |row| row.aria_active_descendant())
                .absolute()
                .left(px(8.0))
                .top(px(top))
                .w(px(width - 26.0))
                .h(px(self.row_height))
                .px(px(10.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .rounded(px(metrics.control_radius))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    focus.focus(window, cx);
                });
            if let Some(material) = material {
                // A material-backed item has always selected on mouse-down.
                if self.selectable {
                    row = selected_material(
                        row, material, metrics.control_radius, None, is_selected, reduced,
                    );
                    row = row.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                            select(view, index, window, cx);
                        }),
                    );
                } else {
                    row = row.child(material.layer(metrics.control_radius));
                }
            } else if self.selectable {
                row = row.on_click(cx.listener(move |view, _, window, cx| {
                    cx.stop_propagation();
                    select(view, index, window, cx);
                }));
            }
            let ink = Travel::default();
            row = row_feedback(
                row, palette, metrics.control_radius, is_selected, self.selectable, reduced, &ink,
            );
            let caption = div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(metrics.body_size))
                        .text_color(rgb(if is_selected { palette.text } else { palette.text_muted }))
                        .child(item.primary.clone()),
                )
                .when(!item.secondary.is_empty(), |col| col.child(
                    div()
                        .truncate()
                        .text_size(px(metrics.meta_size))
                        .text_color(rgb(palette.text_muted))
                        .child(item.secondary.clone()),
                ));
            row = row.child(ink.wrap(caption));
            if !item.trailing.is_empty() {
                row = row.child(ink.wrap(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(metrics.meta_size))
                        .text_color(rgb(palette.text_muted))
                        .child(item.trailing.clone()),
                ));
            }
            container = container.child(row);
        }

        if self.seekable && self.scroll.max_offset() > 0. {
            container = container.child(scrollbar(
                &list_id,
                self.scroll,
                height,
                palette,
                reduced,
                &focus,
                cx.listener(move |view, ratio: &Option<f32>, window, cx| {
                    if let Some(ratio) = *ratio {
                        seek(view, ratio, window, cx);
                    }
                }),
            ));
        }
        container
    }
}

#[cfg(test)]
#[gpui::test]
fn list_seek_reports_a_fraction_and_reaches_the_last_row_with_gaps(cx: &mut gpui::TestAppContext) {
    use gpui::point;
    use std::cell::Cell;

    struct View {
        focus: FocusHandle,
        ratio: Rc<Cell<f32>>,
        selected: Rc<Cell<Option<usize>>>,
    }
    impl Render for View {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let rows = VirtualList::new(101, 40., 2.);
            let mut model = ScrollModel::new(126., rows.total_extent());
            model.scroll_to(self.ratio.get() * model.max_offset());
            let items = (0..rows.count).map(|i| ListItem::new(i.to_string())).collect();
            div().size_full().child(
                ListControl::<Self>::new(
                    "list".into(), items, model, &self.focus,
                    |_, _, _, _| {},
                    |s, index, _, cx| {
                        s.selected.set(Some(index));
                        cx.notify();
                    },
                    |_, _, _, _| {},
                    |s, ratio, _, cx| {
                        assert!((0.0..=1.0).contains(&ratio));
                        s.ratio.set(ratio);
                        cx.notify();
                    },
                )
                .reduced_motion(true)
                .selected(self.selected.get())
                .row_height(rows.item_extent, rows.gap)
                .size(240., model.viewport)
                .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx),
            )
        }
    }
    let ratio = Rc::new(Cell::new(0.));
    let selected = Rc::new(Cell::new(None));
    let (_, window) = cx.add_window_view(|_, cx| View {
        focus: cx.focus_handle(), ratio: ratio.clone(), selected: selected.clone(),
    });
    let left = MouseButton::Left;
    window.simulate_mouse_down(point(px(232.), px(64.)), left, Default::default());
    assert!((ratio.get() - 0.5).abs() < 0.02);
    window.simulate_mouse_move(point(px(220.), px(156.)), left, Default::default());
    window.simulate_mouse_up(point(px(220.), px(156.)), left, Default::default());
    assert_eq!(ratio.get(), 1.);
    assert_eq!(selected.get(), None);
    let last = point(px(60.), px(106.));
    window.simulate_mouse_down(last, left, Default::default());
    assert_eq!(selected.get(), None);
    window.simulate_mouse_up(last, left, Default::default());
    assert_eq!(selected.get(), Some(100));
}

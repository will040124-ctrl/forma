use std::{
    cell::Cell,
    marker::PhantomData,
    rc::Rc,
};

use gpui::{
    AnimationExt, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Role, ScrollDelta, ScrollEvent, SpringAnimation, SpringConfig, Stateful, Window, canvas, div,
    prelude::*, px, rgb, rgba,
};
use forma_interaction::{ScrollModel, VirtualList};
use forma_theme::{ControlMetrics, ControlPalette};
use crate::material_state::{MaterialState, MaterialSurfaceState};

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
        let focus = self.focus.clone();
        let select = self.on_select.clone();
        let scroll = self.on_scroll.clone();
        let key = self.on_key.clone();
        let seek = self.on_seek.clone();
        let thumb = self.scroll.thumb(self.height, 28.0);
        let width = self.width;
        let height = self.height;
        let row_height = self.row_height;
        let origin = Rc::new(Cell::new(0.0));
        let offset = self.scroll.offset;

        let mut container = div()
            .id(list_id.clone())
            .relative()
            .role(Role::List)
            .aria_label("列表")
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded(px(metrics.card_radius))
            .bg(rgb(palette.card))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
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
                        scroll(view, -lines * row_height, window, cx);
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
                .id(ElementId::Name(format!("row:{index}").into()))
                .role(Role::ListItem)
                .aria_label(item.primary.clone())
                .aria_selected(is_selected)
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
                .bg(rgb(palette.card))
                .hover(move |style| style.bg(rgb(palette.surface_hover)))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(
                        move |view: &mut V,
                              _event: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            focus.focus(window, cx);
                            select(view, index, window, cx);
                        },
                    ),
                );
            if let Some(material) = material {
                let hover = material.clone();
                let press = material.clone();
                let release = material.clone();
                let out = material.clone();
                row = row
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
                        cx.listener(move |_: &mut V, _: &gpui::MouseUpEvent, _, cx| {
                            release.animate(MaterialSurfaceState::Hover, cx);
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |_: &mut V, _: &gpui::MouseUpEvent, _, cx| {
                            out.animate(MaterialSurfaceState::Idle, cx);
                        }),
                    )
                    .child(material.layer(metrics.control_radius));
            }
            row = row.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .bottom(px(0.0))
                    .rounded(px(metrics.control_radius))
                    .bg(rgb(palette.card_hover))
                    .with_spring(
                        ElementId::Name(format!("{list_id:?}:row:{index}:selected").into()),
                        SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                            .to(if is_selected { 1.0 } else { 0.0 })
                            .with_epsilon(0.02),
                        |overlay, opacity| overlay.opacity(opacity),
                    ),
            );
            row = row
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_size(px(metrics.body_size))
                                .text_color(rgb(if is_selected {
                                    palette.text
                                } else {
                                    palette.text_muted
                                }))
                                .child(item.primary.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(metrics.meta_size))
                                .text_color(rgb(palette.text_muted))
                                .child(item.secondary.clone()),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .text_size(px(metrics.meta_size))
                        .text_color(rgb(palette.text_muted))
                        .child(item.trailing.clone()),
                );
            container = container.child(row);
        }

        // Background canvas records the window-space origin for track seeking.
        let origin_paint = origin.clone();
        container = container.child(
            canvas(
                move |bounds, _, _| bounds,
                move |_outer, bounds, _window, _| {
                    origin_paint.set(f32::from(bounds.origin.y));
                },
            )
            .absolute()
            .size_full(),
        );

        // Floating scrollbar: 10 px hit area, 4 px thumb.
        let thumb_start = thumb.0;
        let thumb_len = thumb.1;
        container = container.child(
            div()
                .id(ElementId::Name("list:track".into()))
                .absolute()
                .right(px(2.0))
                .top(px(0.0))
                .w(px(10.0))
                .h(px(height))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, {
                    let seek = seek.clone();
                    let origin = origin.clone();
                    cx.listener(
                        move |view: &mut V,
                              event: &MouseDownEvent,
                              window: &mut Window,
                              cx: &mut Context<V>| {
                            let local = f32::from(event.position.y) - origin.get();
                            let ratio = (local / height.max(1.0)).clamp(0.0, 1.0);
                            seek(view, ratio, window, cx);
                        },
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(px(3.0))
                        .top(px(thumb_start))
                        .w(px(4.0))
                        .h(px(thumb_len))
                        .rounded_full()
                        .bg(rgba(palette.focus_ring << 8 | 0x59)),
                ),
        );

        container
    }
}
use std::{cell::Cell, marker::PhantomData, rc::Rc};

use forma_interaction::ScrollModel;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Div, ElementId, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::material_state::{MaterialState, MaterialSurfaceState};

use crate::list::{ListControl, ListItem};
use crate::search_input::SearchInput;

/// Command palette composition: a search field above a keyboard-driven list.
/// Query state lives in the supplied `SearchInput`; selection/scroll stay with
/// the caller so the palette can be opened and closed without losing state.
pub struct CommandPalette<V> {
    id: ElementId,
    title: Option<String>,
    search: Entity<SearchInput>,
    items: Vec<ListItem>,
    scroll: ScrollModel,
    selected: Option<usize>,
    list_focus: FocusHandle,
    width: f32,
    height: f32,
    material_state: Option<MaterialState>,
    on_scroll: Option<Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>>,
    on_seek: Option<Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>>,
    on_select: Option<Rc<dyn Fn(&mut V, usize, &mut Window, &mut Context<V>)>>,
    on_key: Option<Rc<dyn Fn(&mut V, &KeyDownEvent, &mut Window, &mut Context<V>)>>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> CommandPalette<V> {
    pub fn new(
        id: ElementId,
        search: Entity<SearchInput>,
        items: Vec<ListItem>,
        scroll: ScrollModel,
        selected: Option<usize>,
        list_focus: &FocusHandle,
    ) -> Self {
        Self {
            id,
            title: None,
            search,
            items,
            scroll,
            selected,
            list_focus: list_focus.clone(),
            width: 520.0,
            height: 420.0,
            material_state: None,
            on_scroll: None,
            on_seek: None,
            on_select: None,
            on_key: None,
            _view: PhantomData,
        }
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(240.0);
        self.height = height.max(160.0);
        self
    }

    pub fn material_state(mut self, state: MaterialState) -> Self {
        self.material_state = Some(state);
        self
    }

    pub fn on_scroll(
        mut self,
        handler: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_scroll = Some(Rc::new(handler));
        self
    }

    pub fn on_seek(
        mut self,
        handler: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_seek = Some(Rc::new(handler));
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn on_key(
        mut self,
        handler: impl Fn(&mut V, &KeyDownEvent, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_key = Some(Rc::new(handler));
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let width = self.width;
        let list_height = (self.height - 74.0).max(80.0);
        let material_state = self.material_state.clone();
        let focus_for_state = self.list_focus.clone();
        let scroll_ok = self.on_scroll.clone();
        let seek_ok = self.on_seek.clone();
        let select_ok = self.on_select.clone();
        let key_ok = self.on_key.clone();

        let list = ListControl::<V>::new(
            ElementId::Name(format!("{:?}:list", self.id).into()),
            self.items,
            self.scroll,
            &self.list_focus,
            move |view, delta, window, cx| {
                if let Some(handler) = scroll_ok.as_ref() {
                    handler(view, delta, window, cx);
                }
            },
            move |view, index, window, cx| {
                if let Some(handler) = select_ok.as_ref() {
                    handler(view, index, window, cx);
                }
            },
            move |view, event, window, cx| {
                if let Some(handler) = key_ok.as_ref() {
                    handler(view, event, window, cx);
                }
            },
            move |view, ratio, window, cx| {
                if let Some(handler) = seek_ok.as_ref() {
                    handler(view, ratio, window, cx);
                }
            },
        )
        .selected(self.selected)
        .size((width - 24.0).max(100.0), list_height)
        .row_height(38.0, 2.0)
        .into_element(palette, metrics, cx);

        let mut card = div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label("命令面板")
            .flex()
            .flex_col()
            .gap(px(10.0))
            .w(px(width))
            .p(px(12.0))
            .rounded(px(metrics.card_radius))
            .bg(if self.material_state.is_some() {
                rgba(0x00000000)
            } else {
                rgb(palette.card)
            })
            .border_1()
            .border_color(if self.material_state.is_some() {
                rgba(0x00000000)
            } else {
                rgb(palette.border)
            });

        if let Some(state) = material_state {
            let hovered = Rc::new(Cell::new(false));
            let state_hover = state.clone();
            let state_down = state.clone();
            let state_up = state.clone();
            let hovered_hover = hovered.clone();
            let hovered_up = hovered.clone();
            let focus_hover = focus_for_state.clone();
            let focus_up = focus_for_state.clone();
            card = card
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
                .child(state.layer(metrics.card_radius));
        }

        if let Some(title) = self.title {
            card = card.child(
                div()
                    .text_size(px(metrics.meta_size))
                    .text_color(rgb(palette.text_muted))
                    .child(title),
            );
        }

        card.child(self.search).child(list)
    }
}
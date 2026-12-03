use std::rc::Rc;

use forma_layout::{MorphLayout, MorphRect, ObjectId};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, Context, ElementId, FocusHandle, KeyDownEvent, Render, Role, Window, div,
    prelude::*, px, rgb, rgba,
};

use crate::button::{Button, ButtonVariant};
use crate::motion_clock::MotionClock;
use crate::primitives::{Shape, ShapeOutline};
use crate::support::sub_id;

#[derive(Clone, Debug)]
pub struct DetailItem {
    pub id: ObjectId,
    pub label: String,
    pub rect: MorphRect,
}

impl DetailItem {
    pub fn new(id: ObjectId, label: impl Into<String>, rect: MorphRect) -> Self {
        Self {
            id,
            label: label.into(),
            rect,
        }
    }
}

/// Shared-element deck: one card expands continuously into a detail surface,
/// siblings fade out, and Escape returns to the collection.
pub struct DetailDeck {
    id: ElementId,
    items: Vec<DetailItem>,
    morph: MorphLayout,
    opened: Option<ObjectId>,
    clock: MotionClock,
    focus: FocusHandle,
    palette: ControlPalette,
    width: f32,
    height: f32,
    detail: Rc<dyn Fn(ObjectId) -> AnyElement>,
}

impl DetailDeck {
    pub fn new(
        cx: &mut Context<Self>,
        id: ElementId,
        items: Vec<DetailItem>,
        palette: ControlPalette,
        detail: impl Fn(ObjectId) -> AnyElement + 'static,
    ) -> Self {
        let mut morph = MorphLayout::new();
        for item in &items {
            morph.add(item.id, item.rect, 6.0);
            morph.retarget(item.id, item.rect, 6.0, 1.0);
        }
        Self {
            id,
            items,
            morph,
            opened: None,
            clock: MotionClock::new(),
            focus: cx.focus_handle(),
            palette,
            width: 760.0,
            height: 360.0,
            detail: Rc::new(detail),
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(160.0);
        self.height = height.max(120.0);
        self
    }

    pub fn opened(&self) -> Option<ObjectId> {
        self.opened
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    fn detail_rect(&self) -> MorphRect {
        MorphRect::new(12.0, 12.0, (self.width - 24.0).max(80.0), (self.height - 24.0).max(60.0))
    }

    pub fn open(&mut self, id: ObjectId, cx: &mut Context<Self>) {
        if !self.items.iter().any(|item| item.id == id) {
            return;
        }
        self.opened = Some(id);
        let detail = self.detail_rect();
        for item in &self.items {
            if item.id == id {
                self.morph.retarget(id, detail, 9.0, 1.0);
            } else {
                self.morph.retarget(item.id, item.rect, 6.0, 0.0);
            }
        }
        cx.notify();
    }

    pub fn collapse(&mut self, cx: &mut Context<Self>) {
        self.opened = None;
        for item in &self.items {
            self.morph.retarget(item.id, item.rect, 6.0, 1.0);
        }
        cx.notify();
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.morph.step(dt.max(1.0 / 240.0))
    }

    pub fn element_rect(&self, id: ObjectId) -> Option<MorphRect> {
        self.morph.element(id).map(|element| element.rect())
    }

    pub fn element_material(&self, id: ObjectId) -> Option<f32> {
        self.morph.element(id).map(|element| element.material())
    }

    fn card(&self, item: &DetailItem, cx: &mut Context<Self>) -> AnyElement {
        let element = match self.morph.element(item.id) {
            Some(element) => element,
            None => return div().into_any_element(),
        };
        let rect = element.rect();
        if rect.w < 1.0 || rect.h < 1.0 {
            return div().into_any_element();
        }
        let exponent = element.exponent().clamp(1.0, 16.0);
        let material = element.material().clamp(0.0, 1.0);
        let opened = self.opened == Some(item.id);
        let detail = self.detail.clone();
        let id = item.id;
        let focus = self.focus.clone();
        let palette = self.palette;

        let mut card = div()
            .id(sub_id(&self.id, &format!("card:{id}")))
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.w))
            .h(px(rect.h))
            .opacity(material)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .role(Role::Button)
            .aria_label(item.label.clone())
            .aria_selected(opened)
            .cursor_pointer()
            .on_click(cx.listener(
                move |this: &mut Self, _, window: &mut Window, cx: &mut Context<Self>| {
                    focus.focus(window, cx);
                    this.open(id, cx);
                },
            ))
            .child(
                Shape::new(rect.w, rect.h, exponent, palette.card)
                    .into_element()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0)),
            );
        if opened {
            card = card.child(
                ShapeOutline::new(rect.w, rect.h, exponent, palette.focus_ring, 1.5)
                    .into_element()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0)),
            );
            card = card.child(
                div()
                    .relative()
                    .size_full()
                    .p(px(18.0))
                    .child(detail(item.id)),
            );
            card = card.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .right(px(12.0))
                    .child(
                        Button::new(sub_id(&self.id, &format!("close:{id}")), "返回")
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(|this: &mut Self, _, _, cx| this.collapse(cx)))
                            .into_element(palette, ControlMetrics::DEFAULT),
                    ),
            );
        } else {
            card = card.child(
                div()
                    .relative()
                    .text_size(px(13.0))
                    .text_color(rgb(palette.text_muted))
                    .child(item.label.clone()),
            );
        }
        card.into_any_element()
    }
}

impl Render for DetailDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.clock
            .tick(&mut self.morph, window, |morph, dt| morph.step(dt));

        let palette = self.palette;
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .overflow_hidden()
            .rounded(px(ControlMetrics::DEFAULT.card_radius))
            .bg(rgb(palette.canvas))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus(move |style| style.border_color(rgb(palette.focus_ring)))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(
                |this: &mut Self, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key.as_str() == "escape" && this.opened.is_some() {
                        this.collapse(cx);
                        cx.stop_propagation();
                    }
                },
            ));

        let mut cards: Vec<&DetailItem> = self
            .items
            .iter()
            .filter(|item| Some(item.id) != self.opened)
            .collect();
        if let Some(open) = self.opened {
            if let Some(item) = self.items.iter().find(|item| item.id == open) {
                cards.push(item);
            }
        }
        for item in cards {
            root = root.child(self.card(item, cx));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn opens_into_detail_and_restores(cx: &mut TestAppContext) {
        let deck = cx.new(|cx| {
            DetailDeck::new(
                cx,
                ElementId::Name("test:detail".into()),
                vec![
                    DetailItem::new(1, "一", MorphRect::new(40.0, 40.0, 180.0, 120.0)),
                    DetailItem::new(2, "二", MorphRect::new(280.0, 40.0, 180.0, 120.0)),
                ],
                ControlPalette::DARK,
                |id| div().child(format!("详情 {id}")).into_any_element(),
            )
            .size(640.0, 300.0)
        });
        let tile = deck.update(cx, |deck, _| deck.element_rect(2).unwrap());
        deck.update(cx, |deck, cx| deck.open(2, cx));
        for _ in 0..36 {
            deck.update(cx, |deck, _| {
                deck.advance(1.0 / 60.0);
            });
        }
        let detail = deck.update(cx, |deck, _| deck.element_rect(2).unwrap());
        let sibling = deck.update(cx, |deck, _| deck.element_material(1).unwrap());
        assert!(detail.w > tile.w + 100.0);
        assert!(sibling < 0.05);
        assert_eq!(deck.update(cx, |deck, _| deck.opened()), Some(2));

        deck.update(cx, |deck, cx| deck.collapse(cx));
        for _ in 0..36 {
            deck.update(cx, |deck, _| {
                deck.advance(1.0 / 60.0);
            });
        }
        let restored = deck.update(cx, |deck, _| deck.element_rect(2).unwrap());
        assert!((restored.w - tile.w).abs() < 2.0);
        assert_eq!(deck.update(cx, |deck, _| deck.opened()), None);
    }
}
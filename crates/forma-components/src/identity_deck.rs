use std::rc::Rc;

use forma_layout::{MorphLayout, MorphRect, ObjectId};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, ElementId, FocusHandle, Render, Window, div, prelude::*};

use crate::morph_stage::MorphStage;
use crate::motion_clock::MotionClock;

#[derive(Clone, Debug)]
pub struct IdentityItem {
    pub id: ObjectId,
    pub label: String,
}

impl IdentityItem {
    pub fn new(id: ObjectId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
        }
    }
}

/// Stateful identity deck: selection expands one object, siblings yield, and
/// the geometry is advanced by its own [`MotionClock`]. Callers mount the
/// entity; they do not need to retarget or tick anything.
pub struct IdentityDeck {
    id: ElementId,
    items: Vec<IdentityItem>,
    morph: MorphLayout,
    selected: Option<ObjectId>,
    clock: MotionClock,
    reduced: bool,
    focus: FocusHandle,
    palette: ControlPalette,
    width: f32,
    height: f32,
    on_select: Option<Rc<dyn Fn(&mut Context<Self>, ObjectId)>>,
}

impl IdentityDeck {
    pub fn new(
        cx: &mut Context<Self>,
        id: ElementId,
        items: Vec<IdentityItem>,
        selected: Option<ObjectId>,
        palette: ControlPalette,
    ) -> Self {
        let selected = selected.or_else(|| items.first().map(|item| item.id));
        let mut deck = Self {
            id,
            items,
            morph: MorphLayout::new(),
            selected,
            clock: MotionClock::new(),
            reduced: false,
            focus: cx.focus_handle(),
            palette,
            width: 760.0,
            height: 300.0,
            on_select: None,
        };
        for (id, rect, exponent) in deck.targets(deck.selected) {
            deck.morph.add(id, rect, exponent);
        }
        deck
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(160.0);
        self.height = height.max(120.0);
        let targets = self.targets(self.selected);
        self.morph = MorphLayout::new();
        for (id, rect, exponent) in targets {
            self.morph.add(id, rect, exponent);
        }
        self
    }

    /// Fit the existing selection into a new host width without rebuilding its focus.
    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if !width.is_finite() || self.width == width.max(160.) { return; }
        self.width = width.max(160.);
        for (id, rect, exponent) in self.targets(self.selected) {
            self.morph.retarget(id, rect, exponent, 1.);
        }
        self.morph.finish();
        cx.notify();
    }

    pub fn selected(&self) -> Option<ObjectId> {
        self.selected
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        if reduced {
            self.morph.finish();
        }
        self
    }

    pub fn set_reduced_motion(&mut self, reduced: bool, cx: &mut Context<Self>) {
        if self.reduced != reduced {
            self.reduced = reduced;
            self.clock.retargeted(&mut self.morph, reduced || cx.reduce_motion());
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut Context<Self>, ObjectId) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Selected object is wider/taller; siblings keep one row and re-center.
    fn targets(&self, selected: Option<ObjectId>) -> Vec<(ObjectId, MorphRect, f32)> {
        let n = self.items.len();
        if n == 0 {
            return Vec::new();
        }
        let selected_width = 280.0;
        let side_width = 120.0;
        let selected_height = (self.height * 0.62).max(120.0);
        let side_height = (self.height * 0.44).max(90.0);
        let gap = 16.0;
        let selected_index = selected.and_then(|id| self.items.iter().position(|item| item.id == id));

        let mut order: Vec<usize> = (0..n).collect();
        if let Some(index) = selected_index {
            order.retain(|candidate| *candidate != index);
            order.insert(n / 2, index);
        }

        let total: f32 = order
            .iter()
            .map(|index| {
                if Some(*index) == selected_index {
                    selected_width
                } else {
                    side_width
                }
            })
            .sum::<f32>()
            + gap * (n.saturating_sub(1)) as f32;
        let scale = (self.width / total.max(1.)).min(1.);
        let gap = gap * scale;
        let mut x = ((self.width - total * scale) * 0.5).max(0.0);
        let mut targets = Vec::with_capacity(n);
        for index in order {
            let is_selected = Some(index) == selected_index;
            let width = (if is_selected { selected_width } else { side_width }) * scale;
            let height = if is_selected { selected_height } else { side_height };
            let y = (self.height - height) * 0.5;
            targets.push((
                self.items[index].id,
                MorphRect::new(x, y, width, height),
                7.0,
            ));
            x += width + gap;
        }
        targets
    }

    pub fn select(&mut self, id: ObjectId, cx: &mut Context<Self>) {
        if !self.items.iter().any(|item| item.id == id) {
            return;
        }
        self.selected = Some(id);
        for (id, rect, exponent) in self.targets(self.selected) {
            self.morph.retarget(id, rect, exponent, 1.0);
        }
        self.clock.retargeted(&mut self.morph, self.reduced || cx.reduce_motion());
        if let Some(handler) = self.on_select.as_ref() {
            handler(cx, id);
        }
        cx.notify();
    }

    /// Advances the morph springs. Exposed for tests and for hosts that drive
    /// their own frame loop.
    pub fn advance(&mut self, dt: f32) -> bool {
        self.morph.step(dt.max(1.0 / 240.0))
    }

    pub fn element_rect(&self, id: ObjectId) -> Option<MorphRect> {
        self.morph.element(id).map(|element| element.rect())
    }
}

impl Render for IdentityDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        self.clock.tick_morph(&mut self.morph, window, reduced);

        let mut stage = MorphStage::<Self>::new(
            self.id.clone(),
            self.morph.clone(),
            self.selected,
            &self.focus,
        )
        .size(self.width, self.height)
        .reduced_motion(reduced)
        .on_select(|this, id, _, cx| this.select(id, cx));
        for item in &self.items {
            stage = stage.label(item.id, item.label.clone());
        }

        div()
            .flex()
            .flex_col()
            .child(stage.into_element(self.palette, ControlMetrics::DEFAULT, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn selection_retargets_geometry(cx: &mut TestAppContext) {
        let deck = cx.new(|cx| {
            IdentityDeck::new(
                cx,
                ElementId::Name("test:identity".into()),
                vec![
                    IdentityItem::new(1, "一"),
                    IdentityItem::new(2, "二"),
                    IdentityItem::new(3, "三"),
                ],
                Some(1),
                ControlPalette::DARK,
            )
        });
        deck.update(cx, |deck, cx| deck.select(3, cx));
        for _ in 0..24 {
            deck.update(cx, |deck, _| {
                deck.advance(1.0 / 60.0);
            });
        }
        let first = deck.update(cx, |deck, _| deck.element_rect(1).unwrap().w);
        let third = deck.update(cx, |deck, _| deck.element_rect(3).unwrap().w);
        assert!(third > 200.0, "selected item should expand, got {third}");
        assert!(first < 200.0, "sibling should yield, got {first}");
        assert_eq!(deck.update(cx, |deck, _| deck.selected()), Some(3));
        deck.update(cx, |deck, cx| {
            cx.set_reduce_motion(true);
            deck.select(1, cx);
            assert_eq!(deck.element_rect(1).unwrap().w, 280.);
            assert!(!deck.advance(1. / 60.));
            cx.set_reduce_motion(false);
            deck.select(3, cx);
            assert!(deck.advance(1. / 60.));
            deck.set_reduced_motion(true, cx);
            assert_eq!(deck.element_rect(3).unwrap().w, 280.);
            assert!(!deck.advance(1. / 60.));
        });
    }
}

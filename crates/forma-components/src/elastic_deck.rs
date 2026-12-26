use std::rc::Rc;

use forma_layout::{ElasticItem, ElasticLayout, MorphLayout, MorphRect};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, ElementId, FocusHandle, Render, Window, div, prelude::*};

use crate::elastic_bar::{ElasticBar, ElasticBarItem, elastic_positions};
use crate::motion_clock::MotionClock;

/// Stateful elastic bar: focus retargets widths and the deck advances them
/// itself, so callers no longer own a MorphLayout or frame clock.
pub struct ElasticDeck {
    id: ElementId,
    items: Vec<ElasticBarItem>,
    focus: Option<usize>,
    focus_handle: FocusHandle,
    morph: MorphLayout,
    clock: MotionClock,
    reduced: bool,
    palette: ControlPalette,
    width: f32,
    height: f32,
    gap: f32,
    focus_boost: f32,
    show_detail: bool,
    on_select: Option<Rc<dyn Fn(&mut Context<Self>, Option<usize>)>>,
}

impl ElasticDeck {
    pub fn new(
        cx: &mut Context<Self>,
        id: ElementId,
        items: Vec<ElasticBarItem>,
        width: f32,
        palette: ControlPalette,
    ) -> Self {
        let mut deck = Self {
            id,
            items,
            focus: None,
            focus_handle: cx.focus_handle(),
            morph: MorphLayout::new(),
            clock: MotionClock::new(),
            reduced: false,
            palette,
            width: width.max(120.0),
            height: 56.0,
            gap: 8.0,
            focus_boost: 4.0,
            show_detail: true,
            on_select: None,
        };
        deck.rebuild(deck.focus);
        deck
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(120.0);
        self.height = height.max(24.0);
        self.rebuild(self.focus);
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.0);
        self.rebuild(self.focus);
        self
    }

    pub fn focus_boost(mut self, boost: f32) -> Self {
        self.focus_boost = boost.max(1.0);
        self.rebuild(self.focus);
        self
    }

    pub fn show_detail(mut self, show: bool) -> Self {
        self.show_detail = show;
        self
    }

    pub fn on_select(
        mut self,
        handler: impl Fn(&mut Context<Self>, Option<usize>) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    pub fn selected(&self) -> Option<usize> {
        self.focus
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

    fn targets(&self, focus: Option<usize>) -> Vec<(u64, f32, f32)> {
        let layout = ElasticLayout {
            items: self
                .items
                .iter()
                .map(|item| ElasticItem::new(item.min, item.max, item.weight))
                .collect(),
            gap: self.gap,
            focus,
            focus_boost: self.focus_boost,
            compact_at: 100.0,
            detail_at: 230.0,
        };
        elastic_positions(&layout, self.width)
            .into_iter()
            .enumerate()
            .map(|(index, (x, width))| (index as u64, x, width))
            .collect()
    }

    fn rebuild(&mut self, focus: Option<usize>) {
        self.morph = MorphLayout::new();
        for (id, x, width) in self.targets(focus) {
            self.morph
                .add(id, MorphRect::new(x, 0.0, width, self.height), 7.0);
            self.morph
                .retarget(id, MorphRect::new(x, 0.0, width, self.height), 7.0, 1.0);
        }
        if self.reduced {
            self.morph.finish();
        }
    }

    fn retarget(&mut self, focus: Option<usize>) {
        for (id, x, width) in self.targets(focus) {
            self.morph
                .retarget(id, MorphRect::new(x, 0.0, width, self.height), 7.0, 1.0);
        }
    }

    pub fn select(&mut self, focus: Option<usize>, cx: &mut Context<Self>) {
        if self.focus == focus {
            return;
        }
        if let Some(index) = focus
            && index >= self.items.len()
        {
            return;
        }
        self.focus = focus;
        self.retarget(focus);
        self.clock.retargeted(&mut self.morph, self.reduced || cx.reduce_motion());
        if let Some(handler) = self.on_select.as_ref() {
            handler(cx, focus);
        }
        cx.notify();
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.morph.step(dt.max(1.0 / 240.0))
    }

    pub fn element_width(&self, index: usize) -> Option<f32> {
        self.morph.element(index as u64).map(|element| element.rect().w)
    }
}

impl Render for ElasticDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        self.clock.tick_morph(&mut self.morph, window, reduced);

        let bar = ElasticBar::<Self>::new(
            self.id.clone(),
            self.items.clone(),
            self.focus,
            self.width,
            &self.focus_handle,
        )
        .height(self.height)
        .gap(self.gap)
        .focus_boost(self.focus_boost)
        .show_detail(self.show_detail)
        .reduced_motion(reduced)
        .morph(self.morph.clone())
        .on_focus(|this, focus, _, cx| this.select(focus, cx))
        .on_activate(|this, index, _, cx| this.select(Some(index), cx))
        .into_element(self.palette, ControlMetrics::DEFAULT, cx);

        div().flex().flex_col().child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn focus_retargets_widths(cx: &mut TestAppContext) {
        let deck = cx.new(|cx| {
            ElasticDeck::new(
                cx,
                ElementId::Name("test:elastic".into()),
                vec![
                    ElasticBarItem::new("一", 100.0, 300.0, 1.0),
                    ElasticBarItem::new("二", 100.0, 300.0, 1.0),
                    ElasticBarItem::new("三", 100.0, 300.0, 0.7),
                ],
                480.0,
                ControlPalette::DARK,
            )
        });
        let before = deck.update(cx, |deck, _| deck.element_width(2).unwrap());
        deck.update(cx, |deck, cx| deck.select(Some(2), cx));
        for _ in 0..30 {
            deck.update(cx, |deck, _| {
                deck.advance(1.0 / 60.0);
            });
        }
        let after = deck.update(cx, |deck, _| deck.element_width(2).unwrap());
        assert!(after > before, "focused segment should widen: {before} -> {after}");
        assert_eq!(deck.update(cx, |deck, _| deck.selected()), Some(2));
        deck.update(cx, |deck, cx| {
            deck.set_reduced_motion(true, cx);
            deck.select(None, cx);
            assert_eq!(deck.element_width(2), Some(before));
            assert!(!deck.advance(1. / 60.));
        });
    }
}

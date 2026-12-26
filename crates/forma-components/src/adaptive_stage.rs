use std::rc::Rc;

use forma_layout::{adaptive_is_wide, MorphLayout, MorphRect};
use forma_theme::ControlPalette;
use gpui::{AnyElement, Context, ElementId, Render, Window, canvas, div, prelude::*, px, rgb};

use crate::motion_clock::{MotionClock, morph_face};

/// Two-pane layout with a continuous wide/stacked transition. The host owns
/// the stage size; resizing retargets the shared main/side rects and the deck
/// advances the geometry itself.
pub struct AdaptiveStage {
    id: ElementId,
    width: f32,
    height: f32,
    breakpoint: f32,
    side_width: f32,
    gap: f32,
    morph: MorphLayout,
    clock: MotionClock,
    reduced: bool,
    palette: ControlPalette,
    main: Rc<dyn Fn() -> AnyElement>,
    side: Rc<dyn Fn() -> AnyElement>,
}

impl AdaptiveStage {
    pub fn new(
        _cx: &mut Context<Self>,
        id: ElementId,
        width: f32,
        height: f32,
        palette: ControlPalette,
        main: impl Fn() -> AnyElement + 'static,
        side: impl Fn() -> AnyElement + 'static,
    ) -> Self {
        let mut stage = Self {
            id,
            width: width.max(1.0),
            height: height.max(1.0),
            breakpoint: 900.0,
            side_width: 300.0,
            gap: 16.0,
            morph: MorphLayout::new(),
            clock: MotionClock::new(),
            reduced: false,
            palette,
            main: Rc::new(main),
            side: Rc::new(side),
        };
        stage.rebuild();
        stage
    }

    pub fn breakpoint(mut self, breakpoint: f32) -> Self {
        self.breakpoint = breakpoint.max(1.0);
        self.rebuild();
        self
    }

    pub fn side_width(mut self, side_width: f32) -> Self {
        self.side_width = side_width.max(1.0);
        self.rebuild();
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap.max(0.0);
        self.rebuild();
        self
    }

    pub fn set_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let width = width.max(1.0);
        if self.width == width {
            return;
        }
        self.width = width;
        self.retarget();
        self.clock.retargeted(&mut self.morph, self.reduced || cx.reduce_motion());
        cx.notify();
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

    pub fn advance(&mut self, dt: f32) -> bool {
        self.morph.step(dt.max(1.0 / 240.0))
    }

    pub fn main_rect(&self) -> Option<MorphRect> {
        self.morph.element(0).map(|element| element.rect())
    }

    pub fn side_rect(&self) -> Option<MorphRect> {
        self.morph.element(1).map(|element| element.rect())
    }

    fn targets(&self) -> (MorphRect, MorphRect) {
        if adaptive_is_wide(self.width, self.breakpoint) {
            let side = self.side_width.min(self.width * 0.5);
            let main_w = (self.width - side - self.gap).max(1.0);
            (
                MorphRect::new(0.0, 0.0, main_w, self.height),
                MorphRect::new(self.width - side, 0.0, side, self.height),
            )
        } else {
            let usable = (self.height - self.gap).max(2.0);
            let main_h = usable * 0.6;
            let side_h = usable - main_h;
            (
                MorphRect::new(0.0, 0.0, self.width, main_h),
                MorphRect::new(0.0, main_h + self.gap, self.width, side_h),
            )
        }
    }

    fn rebuild(&mut self) {
        let (main, side) = self.targets();
        self.morph = MorphLayout::new();
        self.morph.add(0, main, 9.0);
        self.morph.add(1, side, 7.0);
        self.morph.retarget(0, main, 9.0, 1.0);
        self.morph.retarget(1, side, 7.0, 1.0);
        if self.reduced {
            self.morph.finish();
        }
    }

    fn retarget(&mut self) {
        let (main, side) = self.targets();
        self.morph.retarget(0, main, 9.0, 1.0);
        self.morph.retarget(1, side, 7.0, 1.0);
    }

    fn pane(&self, rect: MorphRect, exponent: f32, content: &Rc<dyn Fn() -> AnyElement>) -> AnyElement {
        let w = rect.w.max(1.0);
        let h = rect.h.max(1.0);
        let palette = self.palette;
        div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .child(canvas(
                |_, _, _| (),
                move |bounds, (), window, _| morph_face(palette, exponent, 0., 0., bounds, window),
            ).absolute().inset_0())
            .child(div().relative().size_full().p(px(14.0)).child(content()))
            .into_any_element()
    }
}

impl Render for AdaptiveStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        self.clock.tick_morph(&mut self.morph, window, reduced);
        let mut root = div()
            .id(self.id.clone())
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .bg(rgb(self.palette.canvas));
        if let Some(main) = self.morph.element(0) {
            root = root.child(self.pane(main.rect(), main.exponent(), &self.main));
        }
        if let Some(side) = self.morph.element(1) {
            root = root.child(self.pane(side.rect(), side.exponent(), &self.side));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn width_change_moves_panes(cx: &mut TestAppContext) {
        let stage = cx.new(|cx| {
            AdaptiveStage::new(
                cx,
                ElementId::Name("test:adaptive".into()),
                1000.0,
                400.0,
                ControlPalette::DARK,
                || div().child("main").into_any_element(),
                || div().child("side").into_any_element(),
            )
            .breakpoint(800.0)
            .side_width(300.0)
        });
        let wide = stage.update(cx, |stage, _| stage.side_rect().unwrap());
        assert!(wide.x > 500.0);

        stage.update(cx, |stage, cx| stage.set_width(600.0, cx));
        for _ in 0..30 {
            stage.update(cx, |stage, _| {
                stage.advance(1.0 / 60.0);
            });
        }
        let stacked = stage.update(cx, |stage, _| stage.side_rect().unwrap());
        assert!(stacked.x < 1.0);
        assert!(stacked.y > 100.0);
        stage.update(cx, |stage, cx| {
            stage.set_width(1000., cx);
            assert!(stage.advance(1. / 60.));
            stage.set_reduced_motion(true, cx);
            assert_eq!(stage.side_rect(), Some(wide));
            assert!(!stage.advance(1. / 60.));
            stage.set_width(600., cx);
            assert_eq!(stage.side_rect(), Some(stage.targets().1));
            stage.set_reduced_motion(false, cx);
            stage.set_width(1000., cx);
            assert!(stage.advance(1. / 60.));
        });
    }
}

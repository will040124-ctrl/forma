use std::{rc::Rc, time::Instant};

use forma_interaction::ScrollModel;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{AnyElement, Context, ElementId, FocusHandle, Render, Window, div, prelude::*};

use crate::scroll_area::ScrollArea;

/// Scroll container with wheel inertia and edge resistance. It owns the
/// `ScrollModel` and advances it each frame; callers pass content as a factory.
pub struct ScrollDeck {
    id: ElementId,
    model: ScrollModel,
    focus: FocusHandle,
    palette: ControlPalette,
    reduced: bool,
    width: f32,
    height: f32,
    content: Rc<dyn Fn() -> AnyElement>,
    last: Instant,
}

impl ScrollDeck {
    pub fn new(
        cx: &mut Context<Self>,
        id: ElementId,
        viewport: f32,
        content_height: f32,
        palette: ControlPalette,
        content: impl Fn() -> AnyElement + 'static,
    ) -> Self {
        Self {
            id,
            model: ScrollModel::new(viewport.max(1.), content_height),
            focus: cx.focus_handle(),
            palette,
            reduced: false,
            width: 320.0,
            height: viewport.max(1.0),
            content: Rc::new(content),
            last: Instant::now(),
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self.model.set_viewport(self.height);
        self
    }

    pub fn content_height(mut self, height: f32) -> Self {
        self.model.set_content(height);
        self
    }

    pub fn scroll(&self) -> ScrollModel {
        self.model
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        if reduced {
            self.model.scroll_by(0.);
        }
        self
    }

    pub fn set_reduced_motion(&mut self, reduced: bool, cx: &mut Context<Self>) {
        if self.reduced != reduced {
            self.reduced = reduced;
            if reduced || cx.reduce_motion() {
                self.model.scroll_by(0.);
            }
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn flick(&mut self, delta: f32, velocity: f32, cx: &mut Context<Self>) {
        if self.reduced || cx.reduce_motion() || self.model.max_offset() == 0. {
            self.scroll_by(delta, cx);
            return;
        }
        self.model.scroll_with_velocity(delta, velocity);
        self.last = Instant::now();
        cx.notify();
    }

    fn scroll_by(&mut self, delta: f32, cx: &mut Context<Self>) {
        let before = self.model;
        self.model.scroll_by(if delta.is_finite() { delta } else { 0. });
        if before != self.model {
            cx.notify();
        }
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.model.step(dt.max(1.0 / 240.0))
    }
}

impl Render for ScrollDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last = now;
        let reduced = self.reduced || cx.reduce_motion();
        if reduced {
            // A system preference change also stops an in-flight flick.
            self.model.scroll_by(0.);
        } else if self.advance(dt) {
            window.request_animation_frame();
        }

        let palette = self.palette;
        let area = ScrollArea::<Self>::new(
            self.id.clone(),
            self.model,
            &self.focus,
            |this, delta, _, cx| this.scroll_by(delta, cx),
        )
        .on_wheel(|this, delta, _, cx| this.flick(delta, delta * 30.0, cx))
        .reduced_motion(reduced)
        .size(self.width, self.height)
        .content_height(self.model.content)
        .child((self.content)())
        .into_element(palette, ControlMetrics::DEFAULT, cx);

        div().flex().flex_col().child(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, size, px};

    #[gpui::test]
    fn flick_is_interruptible_and_direct_seeks_never_coast(cx: &mut TestAppContext) {
        use gpui::{MouseButton, point};

        let (deck, window) = cx.add_window_view(|_, cx| {
            ScrollDeck::new(cx, "deck".into(), 100., 500., ControlPalette::LIGHT, || {
                div().h(px(500.)).into_any_element()
            }).size(220., 100.)
        });
        let left = MouseButton::Left;
        window.simulate_mouse_down(point(px(212.), px(10.)), left, Default::default());
        window.simulate_mouse_move(point(px(242.), px(46.)), left, Default::default());
        window.simulate_mouse_up(point(px(242.), px(46.)), left, Default::default());
        window.update(|_, cx| {
            let scroll = deck.read(cx).scroll();
            assert!((scroll.offset - 200.).abs() < 0.1);
            assert_eq!(scroll.velocity, 0.);
        });
        window.simulate_keystrokes("end");
        window.update(|_, cx| {
            deck.update(cx, |deck, cx| {
                assert_eq!(deck.scroll().offset, 400.);
                assert!(!deck.advance(1. / 60.));
                deck.flick(-20., -650., cx);
                assert!(deck.advance(1. / 60.));
                let offset = deck.scroll().offset;
                deck.set_reduced_motion(true, cx);
                assert_eq!(deck.scroll().offset, offset);
                assert!(!deck.advance(1. / 60.));
                deck.flick(-999., -920., cx);
                assert_eq!(deck.scroll().offset, 0.);
                assert_eq!(deck.scroll().velocity, 0.);
                deck.set_reduced_motion(false, cx);
                deck.flick(20., 720., cx);
                assert!(deck.advance(1. / 60.));
            });
        });
    }

    #[gpui::test]
    fn retains_model_after_flick(cx: &mut TestAppContext) {
        let deck = cx.new(|cx| {
            ScrollDeck::new(
                cx,
                ElementId::Name("test:scroll".into()),
                200.0,
                1000.0,
                ControlPalette::DARK,
                || div().h(px(1000.0)).into_any_element(),
            )
            .size(320.0, 200.0)
        });
        let _window = cx.open_window(size(px(360.0), px(240.0)), |_, _cx| {
            ScrollHost {
                deck: deck.clone(),
            }
        });
        cx.run_until_parked();

        deck.update(cx, |deck, cx| deck.flick(40.0, 1200.0, cx));
        for _ in 0..20 {
            deck.update(cx, |deck, _| {
                deck.advance(1.0 / 60.0);
            });
        }
        assert!(deck.update(cx, |deck, _| deck.scroll().offset) > 40.0);
    }

    struct ScrollHost {
        deck: gpui::Entity<ScrollDeck>,
    }

    impl Render for ScrollHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.deck.clone())
        }
    }
}

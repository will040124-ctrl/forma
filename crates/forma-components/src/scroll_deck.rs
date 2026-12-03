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
            model: ScrollModel::new(viewport, content_height),
            focus: cx.focus_handle(),
            palette,
            width: 320.0,
            height: viewport.max(1.0),
            content: Rc::new(content),
            last: Instant::now(),
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self.model.set_viewport(height);
        self
    }

    pub fn content_height(mut self, height: f32) -> Self {
        self.model.set_content(height);
        self
    }

    pub fn scroll(&self) -> ScrollModel {
        self.model
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn flick(&mut self, delta: f32, velocity: f32, cx: &mut Context<Self>) {
        self.model.scroll_with_velocity(delta, velocity);
        self.last = Instant::now();
        cx.notify();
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
        if self.model.step(dt.max(1.0 / 240.0)) {
            window.request_animation_frame();
        }

        let palette = self.palette;
        let area = ScrollArea::<Self>::new(
            self.id.clone(),
            self.model,
            &self.focus,
            |this, delta, _, cx| {
                this.model.scroll_with_velocity(delta, delta * 30.0);
                this.last = Instant::now();
                cx.notify();
            },
        )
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
use std::time::Instant;

use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, Render, Window, div, prelude::*};

use crate::text_morph::{TextAnchor, TextMorph};

/// Stateful text transition: callers set the target string and the deck
/// crossfades inside a fixed line box, respecting the app's reduced-motion
/// preference.
pub struct TextDeck {
    previous: String,
    current: String,
    progress: MotionValue,
    palette: ControlPalette,
    width: f32,
    height: f32,
    font_size: f32,
    anchor: TextAnchor,
    last: Instant,
}

impl TextDeck {
    pub fn new(cx: &Context<Self>, text: impl Into<String>, palette: ControlPalette) -> Self {
        let mut progress = MotionValue::new(1.0, MotionPreset::Focus);
        progress.set_reduced(cx.reduce_motion());
        let text = text.into();
        Self {
            previous: text.clone(),
            current: text,
            progress,
            palette,
            width: 240.0,
            height: 28.0,
            font_size: 13.0,
            anchor: TextAnchor::Start,
            last: Instant::now(),
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size.max(1.0);
        self
    }

    pub fn anchor(mut self, anchor: TextAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Self>) {
        self.progress.set_reduced(reduced);
        cx.notify();
    }

    pub fn progress(&self) -> f32 {
        self.progress.value().clamp(0.0, 1.0)
    }

    pub fn text(&self) -> &str {
        &self.current
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text = text.into();
        if text == self.current {
            return;
        }
        self.previous = self.current.clone();
        self.current = text;
        self.progress.jump_to(0.0);
        self.progress.retarget(1.0);
        self.last = Instant::now();
        cx.notify();
    }

    pub fn advance(&mut self, dt: f32) -> bool {
        self.progress.step(dt.max(1.0 / 240.0))
    }
}

impl Render for TextDeck {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last = now;
        if self.progress.step(dt.max(1.0 / 240.0)) {
            window.request_animation_frame();
        } else if self.progress.is_settled() {
            self.previous = self.current.clone();
        }
        let from = self.previous.clone();
        let to = self.current.clone();

        div().flex().flex_col().child(
            TextMorph::new(from, to, self.progress.value())
                .size(self.width, self.height)
                .font_size(self.font_size)
                .anchor(self.anchor)
                .into_element(self.palette, ControlMetrics::DEFAULT),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn text_transition_completes(cx: &mut TestAppContext) {
        let deck = cx.new(|cx| TextDeck::new(cx, "甲", ControlPalette::DARK));
        deck.update(cx, |deck, cx| deck.set_text("乙", cx));
        for _ in 0..30 {
            deck.update(cx, |deck, _| {
                deck.advance(1.0 / 60.0);
            });
        }
        assert!(deck.update(cx, |deck, _| deck.progress()) > 0.9);
    }

    #[gpui::test]
    fn reduced_motion_snaps(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let deck = cx.new(|cx| TextDeck::new(cx, "甲", ControlPalette::DARK));
        deck.update(cx, |deck, cx| deck.set_text("乙", cx));
        assert_eq!(deck.update(cx, |deck, _| deck.progress()), 1.0);
    }
}
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Div, div, prelude::*, px, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAnchor {
    Start,
    Center,
    End,
}

impl TextAnchor {
    fn justify(self, layer: Div) -> Div {
        match self {
            TextAnchor::Start => layer.justify_start(),
            TextAnchor::Center => layer.justify_center(),
            TextAnchor::End => layer.justify_end(),
        }
    }
}

/// Crossfade weights for a text transition, clamped to `0..=1`.
pub fn crossfade_weights(progress: f32) -> (f32, f32) {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    (1.0 - t, t)
}

/// Text choreography primitive: fixed line box, stable anchor, in-place
/// crossfade. Text never reflows or changes size during the transition; the
/// caller drives `progress` from a `MotionValue` or `with_animation`.
pub struct TextMorph {
    from: String,
    to: String,
    progress: f32,
    anchor: TextAnchor,
    width: f32,
    height: f32,
    size: Option<f32>,
    line_height: Option<f32>,
    color: Option<u32>,
    muted: bool,
}

impl TextMorph {
    pub fn new(from: impl Into<String>, to: impl Into<String>, progress: f32) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            progress,
            anchor: TextAnchor::Start,
            width: 200.0,
            height: 24.0,
            size: None,
            line_height: None,
            color: None,
            muted: false,
        }
    }

    pub fn anchor(mut self, anchor: TextAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width.max(1.0);
        self.height = height.max(1.0);
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.size = Some(size.max(1.0));
        self
    }

    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = Some(line_height.max(1.0));
        self
    }

    pub fn color(mut self, color: u32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Div {
        let size = self.size.unwrap_or(metrics.body_size);
        let line_height = self.line_height.unwrap_or(size * 1.4);
        let color = self
            .color
            .unwrap_or(if self.muted { palette.text_muted } else { palette.text });
        let (from_alpha, to_alpha) = crossfade_weights(self.progress);

        let from = self.anchor
            .justify(div())
            .child(
                div()
                    .opacity(from_alpha)
                    .text_size(px(size))
                    .line_height(px(line_height))
                    .text_color(rgb(color))
                    .child(self.from),
            );
        let to = self.anchor.justify(div()).child(
            div()
                .opacity(to_alpha)
                .text_size(px(size))
                .line_height(px(line_height))
                .text_color(rgb(color))
                .child(self.to),
        );

        div()
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .flex()
                    .items_center()
                    .child(from),
            )
            .child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .flex()
                    .items_center()
                    .child(to),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossfade_weights_are_clamped() {
        assert_eq!(crossfade_weights(0.0), (1.0, 0.0));
        assert_eq!(crossfade_weights(1.0), (0.0, 1.0));
        assert_eq!(crossfade_weights(2.0), (0.0, 1.0));
        assert_eq!(crossfade_weights(f32::NAN), (1.0, 0.0));
    }
}
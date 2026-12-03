//! Presentational tooltip bubble.
//!
//! The component owns no hover state: the caller renders it only while the
//! trigger is hovered or focused, which keeps the tooltip cheap and keeps
//! open/close policy (delay, escape, pointer capture) with the caller.

use gpui::{Div, ElementId, Role, div, prelude::*, px, rgb};
use forma_theme::{ControlMetrics, ControlPalette};

/// An absolutely positioned label rendered above its trigger.
pub struct Tooltip {
    id: ElementId,
    text: String,
    offset: f32,
    progress: f32,
}

impl Tooltip {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            id: ElementId::Name(format!("tooltip:{text}").into()),
            text,
            offset: 30.0,
            progress: 1.0,
        }
    }

    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = progress.clamp(0.0, 1.0);
        self
    }

    pub fn id(mut self, id: ElementId) -> Self {
        self.id = id;
        self
    }

    /// Distance in logical pixels between the bubble's bottom edge and the
    /// bottom edge of the trigger wrapper. Keep it at least the trigger height
    /// so the bubble clears the trigger.
    pub fn offset(mut self, offset: f32) -> Self {
        self.offset = offset.max(0.0);
        self
    }

    pub fn into_element(
        self,
        trigger: impl IntoElement,
        palette: ControlPalette,
        metrics: ControlMetrics,
    ) -> Div {
        div()
            .relative()
            .flex()
            .flex_col()
            .child(trigger)
            .child(
                div()
                    .id(self.id.clone())
                    .absolute()
                    .left(px(0.0))
                    .bottom(px(self.offset))
                    .opacity(self.progress)
                    .max_w(px(260.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(metrics.control_radius))
                    .role(Role::Tooltip)
                    .aria_label(self.text.clone())
                    .bg(rgb(palette.card))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .text_size(px(metrics.meta_size))
                    .text_color(rgb(palette.text))
                    .line_height(px(metrics.meta_size * 1.5))
                    .whitespace_normal()
                    .child(self.text),
            )
    }
}
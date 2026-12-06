//! Presentational tooltip bubble.
//!
//! The component owns no hover state: the caller renders it only while the
//! trigger is hovered or focused, which keeps the tooltip cheap and keeps
//! open/close policy (delay, escape, pointer capture) with the caller.

use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{Div, ElementId, Role, div, prelude::*, px, rgb, rgba};

/// An absolutely positioned label rendered above its trigger.
pub struct Tooltip {
    id: ElementId,
    text: String,
    offset: f32,
    progress: f32,
    keycap: Option<(String, String)>,
}

impl Tooltip {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            id: ElementId::Name(format!("tooltip:{text}").into()),
            text,
            offset: 30.0,
            progress: 1.0,
            keycap: None,
        }
    }

    pub fn keycap(
        key: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
    ) -> Self {
        let mut tooltip = Self::new(title);
        tooltip.keycap = Some((key.into(), subtitle.into()));
        tooltip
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
        let cap = palette.elevation();
        let mut bubble = div()
            .id(self.id)
            .absolute()
            .left_0()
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
            .whitespace_normal();
        bubble = if let Some((key, subtitle)) = self.keycap {
            bubble
                .rounded_full()
                .bg(rgba(cap.cap_bg))
                .border_color(rgba(cap.cap_border))
                .shadow(crate::support::cap_shadow(palette))
                .flex()
                .items_center()
                .gap(px(8.0))
                .aria_description(subtitle.clone())
                .aria_keyshortcuts(key.clone())
                .child(
                    div()
                        .rounded(px(RadiusScale::CHIP))
                        .border_1()
                        .border_color(rgba(cap.hairline))
                        .min_w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(key),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .pr(px(4.0))
                        .child(self.text)
                        .child(div().text_color(rgb(palette.text_muted)).child(subtitle)),
                )
        } else {
            bubble.child(self.text)
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .child(trigger)
            .child(bubble)
    }
}

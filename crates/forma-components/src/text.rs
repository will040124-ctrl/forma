use forma_theme::{ControlMetrics, ControlPalette};
use forma_typography::type_scale;
use gpui::{Div, div, prelude::*, px, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Hero,
    Display,
    Heading,
    Body,
    Meta,
    Caption,
}

impl TextKind {
    fn size(self, metrics: ControlMetrics) -> f32 {
        match self {
            TextKind::Hero => type_scale::HERO,
            TextKind::Display => type_scale::DISPLAY,
            TextKind::Heading => type_scale::HEADING,
            TextKind::Body => metrics.body_size,
            TextKind::Meta => metrics.meta_size,
            TextKind::Caption => type_scale::CAPTION,
        }
    }
}

/// Semantic text run using the shared type scale. Color comes from the control
/// palette unless overridden.
pub struct Text {
    content: String,
    kind: TextKind,
    muted: bool,
    color: Option<u32>,
    line_height: Option<f32>,
}

impl Text {
    pub fn new(content: impl Into<String>, kind: TextKind) -> Self {
        Self {
            content: content.into(),
            kind,
            muted: false,
            color: None,
            line_height: None,
        }
    }

    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    pub fn color(mut self, color: u32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = Some(line_height.max(1.0));
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Div {
        let size = self.kind.size(metrics);
        div()
            .text_size(px(size))
            .line_height(px(self.line_height.unwrap_or(size * 1.5)))
            .text_color(rgb(self.color.unwrap_or(if self.muted {
                palette.text_muted
            } else {
                palette.text
            })))
            .child(self.content)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerAxis {
    Horizontal,
    Vertical,
}

/// One-pixel separator with token color and optional inset.
pub struct Divider {
    axis: DividerAxis,
    length: Option<f32>,
    inset: f32,
}

impl Divider {
    pub fn horizontal() -> Self {
        Self {
            axis: DividerAxis::Horizontal,
            length: None,
            inset: 0.0,
        }
    }

    pub fn vertical() -> Self {
        Self {
            axis: DividerAxis::Vertical,
            length: None,
            inset: 0.0,
        }
    }

    pub fn length(mut self, length: f32) -> Self {
        self.length = Some(length.max(1.0));
        self
    }

    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset.max(0.0);
        self
    }

    pub fn into_element(self, palette: ControlPalette) -> Div {
        let line = div().bg(rgb(palette.border));
        match self.axis {
            DividerAxis::Horizontal => {
                let mut element = line.h(px(1.0)).mx(px(self.inset));
                if let Some(length) = self.length {
                    element = element.w(px(length));
                } else {
                    element = element.w_full();
                }
                element
            }
            DividerAxis::Vertical => {
                let mut element = line.w(px(1.0)).my(px(self.inset));
                if let Some(length) = self.length {
                    element = element.h(px(length));
                } else {
                    element = element.h_full();
                }
                element
            }
        }
    }
}

use gpui::{App, ClickEvent, Div, ElementId, FocusHandle, Stateful, Window};
use forma_theme::{ControlMetrics, ControlPalette, tokens};

use crate::button::{Button, ButtonVariant};
use crate::icon::{IconKind, IconSource};

/// Square button carrying a single glyph. All layout, state and focus behavior
/// come from [`Button`]; this only fixes the shape.
pub struct IconButton {
    inner: Button,
}

impl IconButton {
    pub fn new(id: ElementId, glyph: impl Into<String>) -> Self {
        Self {
            inner: Button::new(id, glyph).square(true),
        }
    }

    /// Icon-only button. `label` is the accessible name and is required: an icon
    /// alone is not a readable label for assistive technology.
    pub fn with_icon(id: ElementId, label: impl Into<String>, source: IconSource) -> Self {
        Self {
            inner: Button::new(id, label)
                .square(true)
                .with_icon(source, tokens::icon_size::MEDIUM),
        }
    }

    pub fn transport(id: ElementId, kind: IconKind) -> Self {
        Self::with_icon(id, kind.label_zh(), IconSource::Builtin(kind))
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        self.inner = self.inner.icon_size(size);
        self
    }

    /// Sets the square control's edge length in logical pixels.
    pub fn size(mut self, size: f32) -> Self {
        self.inner = self.inner.square_size(size);
        self
    }

    pub fn variant(self, variant: ButtonVariant) -> Self {
        Self {
            inner: self.inner.variant(variant),
        }
    }

    pub fn disabled(self, disabled: bool) -> Self {
        Self {
            inner: self.inner.disabled(disabled),
        }
    }

    pub fn focus(self, focus: &FocusHandle) -> Self {
        Self {
            inner: self.inner.focus(focus),
        }
    }

    pub fn on_click(
        self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            inner: self.inner.on_click(handler),
        }
    }

    pub fn into_animated_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        reduced: bool,
    ) -> Stateful<Div> {
        self.inner.into_animated_element(palette, metrics, reduced)
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        self.inner.into_element(palette, metrics)
    }
}

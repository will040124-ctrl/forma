use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, MouseButton,
    MouseDownEvent, Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use forma_theme::{ControlMetrics, ControlPalette};

use crate::icon::{Icon, IconSource};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
}

fn content_for(icon: &Option<(IconSource, f32)>, label: &str, color: u32) -> AnyElement {
    match icon {
        Some((source, size)) => Icon::new(source.clone(), *size, color).into_element(),
        None => label.to_string().into_any_element(),
    }
}

pub struct Button {
    id: ElementId,
    label: String,
    variant: ButtonVariant,
    enabled: bool,
    error: bool,
    square: bool,
    square_size: f32,
    icon: Option<(IconSource, f32)>,
    focus: Option<FocusHandle>,
    on_click: Option<Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>>,
}

impl Button {
    pub fn new(id: ElementId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            variant: ButtonVariant::Secondary,
            enabled: true,
            error: false,
            square: false,
            square_size: 36.0,
            icon: None,
            focus: None,
            on_click: None,
        }
    }

    /// Replaces the visible text with a vector icon. `label` stays the accessible
    /// name, so an icon-only button still needs a readable one.
    pub fn with_icon(mut self, source: IconSource, size: f32) -> Self {
        self.icon = Some((source, size));
        self
    }

    pub fn icon_size(mut self, size: f32) -> Self {
        if let Some((_, current)) = &mut self.icon {
            *current = size.max(1.0);
        }
        self
    }


    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn square(mut self, square: bool) -> Self {
        self.square = square;
        self
    }

    pub(crate) fn square_size(mut self, size: f32) -> Self {
        if size.is_finite() && size > 0.0 {
            self.square_size = size;
        }
        self
    }

    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let (bg, hover, active, text) = match self.variant {
            ButtonVariant::Primary => (
                Some(palette.accent),
                palette.accent_hover,
                palette.accent_pressed,
                palette.on_accent,
            ),
            ButtonVariant::Secondary => (
                Some(palette.card),
                palette.card_hover,
                palette.surface_pressed,
                palette.text,
            ),
            ButtonVariant::Ghost => (
                None,
                palette.card_hover,
                palette.surface_pressed,
                palette.text,
            ),
        };

        let icon = self.icon.clone();
        let label = self.label.clone();

        let mut element = div()
            .id(self.id)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                rgba(0x00000000)
            })
            .text_size(px(metrics.body_size))
            .text_color(rgb(text))
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_description(if self.error { "操作有误" } else { "" })
            .font_weight(if self.variant == ButtonVariant::Primary {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            });
        if self.square {
            element = element.w(px(self.square_size)).h(px(self.square_size));
        } else {
            element = element.px(px(16.0)).py(px(7.0));
        }

        if let Some(background) = bg {
            element = element.bg(rgb(background));
        }

        if !self.enabled {
            let content = content_for(&icon, &label, palette.text_muted);
            return element
                .opacity(0.45)
                .text_color(rgb(palette.text_muted))
                .child(content);
        }

        element = element
            .hover(move |style| style.bg(rgb(hover)))
            .active(move |style| style.bg(rgb(active)))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .tab_index(0)
            .cursor_pointer();

        if let Some(focus) = self.focus.clone() {
            element = element
                .track_focus(&focus)
                .on_mouse_down(
                    MouseButton::Left,
                    move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                        focus.focus(window, cx);
                    },
                );
        }
        if let Some(handler) = self.on_click {
            element = element.on_click(move |event, window, cx| handler(event, window, cx));
        }

        let content = content_for(&icon, &label, text);
        element.child(content)
    }
}

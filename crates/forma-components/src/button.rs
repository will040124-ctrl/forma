use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    AnyElement, App, Background, ClickEvent, Div, ElementId, FocusHandle, FontWeight, MouseButton,
    MouseDownEvent, Role, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::icon::{Icon, IconSource};
use crate::support::{cap_finish, well_finish};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Tinted,
    Elevated,
    Recessed,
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
    pill: bool,
    icon: Option<(IconSource, f32)>,
    leading_icon: Option<(IconSource, f32)>,
    trailing_icon: Option<IconSource>,
    badge: Option<String>,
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
            pill: false,
            icon: None,
            leading_icon: None,
            trailing_icon: None,
            badge: None,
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

    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    /// Adds a leading vector icon alongside the button text label.
    pub fn leading_icon(mut self, icon: IconSource, size: f32) -> Self {
        self.leading_icon = Some((icon, size.max(1.0)));
        self
    }

    pub fn trailing_icon(mut self, icon: IconSource) -> Self {
        self.trailing_icon = Some(icon);
        self
    }

    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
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
        let elevation = palette.elevation();
        let accent = rgb(palette.accent);
        let (bg, hover, active, text) = match self.variant {
            ButtonVariant::Primary => (
                Some(accent),
                rgb(palette.accent_hover),
                rgb(palette.accent_pressed),
                palette.on_accent,
            ),
            ButtonVariant::Secondary => (
                Some(rgb(palette.card)),
                rgb(palette.card_hover),
                rgb(palette.surface_pressed),
                palette.text,
            ),
            ButtonVariant::Ghost => (
                None,
                rgb(palette.card_hover),
                rgb(palette.surface_pressed),
                palette.text,
            ),
            ButtonVariant::Tinted => (
                Some(accent.opacity(0.14)),
                accent.opacity(0.20),
                accent.opacity(0.24),
                palette.text,
            ),
            ButtonVariant::Elevated => (
                Some(rgba(elevation.cap_bg)),
                rgba(elevation.cap_hover),
                rgb(palette.surface_pressed),
                palette.text,
            ),
            ButtonVariant::Recessed => (
                Some(rgba(elevation.well_bg)),
                rgba(elevation.well_hover),
                rgba(elevation.well_hover),
                palette.text,
            ),
        };

        let icon = self.icon.clone();
        let label = self.label.clone();

        let tactile = matches!(
            self.variant,
            ButtonVariant::Primary
                | ButtonVariant::Tinted
                | ButtonVariant::Elevated
                | ButtonVariant::Recessed
        );
        let group = format!("button:{:?}", self.id);
        let mut element = div()
            .id(self.id)
            .group(group.clone())
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if self.pill {
                RadiusScale::PILL
            } else if tactile {
                RadiusScale::CONTROL
            } else {
                metrics.control_radius
            }))
            .border_1()
            .border_color(if self.error {
                rgb(palette.error)
            } else {
                match self.variant {
                    ButtonVariant::Elevated => rgba(elevation.cap_border),
                    ButtonVariant::Secondary | ButtonVariant::Recessed => rgba(elevation.hairline),
                    ButtonVariant::Tinted => rgba((palette.accent << 8) | 0x38),
                    ButtonVariant::Primary | ButtonVariant::Ghost => rgba(0x00000000),
                }
            })
            .text_size(px(metrics.body_size))
            .text_color(rgb(text))
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_description(if self.error { "操作有误" } else { "" })
            .font_weight(if matches!(self.variant, ButtonVariant::Primary | ButtonVariant::Tinted) {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            });
        if self.square {
            element = element.w(px(self.square_size)).h(px(self.square_size));
        } else {
            let h_pad = if self.leading_icon.is_some() { 13.0 } else { 15.0 };
            element = element.px(px(h_pad)).py(px(7.0));
        }

        let variant = self.variant;
        let finish = move |color, pressure| -> Background {
            match variant {
                ButtonVariant::Primary | ButtonVariant::Elevated => cap_finish(color, pressure),
                ButtonVariant::Recessed => well_finish(color, false),
                _ => color.into(),
            }
        };
        if let Some(background) = bg {
            element = element.bg(finish(background, 0.0));
        }
        if matches!(self.variant, ButtonVariant::Elevated | ButtonVariant::Primary) {
            element = element.shadow(crate::support::cap_shadow(palette));
        }

        if !self.enabled {
            let content = content_for(&icon, &label, palette.text_muted);
            return element
                .opacity(0.45)
                .text_color(rgb(palette.text_muted))
                .when_some(self.leading_icon, |el, (src, sz)| {
                    el.gap(px(6.0))
                        .child(Icon::new(src, sz, palette.text_muted).into_element())
                })
                .child(content);
        }

        let keep_borderless_hover =
            !self.error && matches!(self.variant, ButtonVariant::Primary | ButtonVariant::Ghost);
        let hover_border = if keep_borderless_hover {
            rgba(0x00000000)
        } else {
            rgba(elevation.cap_border)
        };
        element = element
            .hover(move |style| style.bg(finish(hover, 0.0)).border_color(hover_border))
            .active(move |style| {
                let style = style.bg(finish(active, 1.0));
                if matches!(variant, ButtonVariant::Primary | ButtonVariant::Elevated) {
                    style.shadow(Vec::new())
                } else {
                    style
                }
            })
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .tab_index(0)
            .cursor_pointer();

        if let Some(focus) = self.focus.clone() {
            element = element.track_focus(&focus).on_mouse_down(
                MouseButton::Left,
                move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    focus.focus(window, cx);
                },
            );
        }
        if let Some(handler) = self.on_click {
            element = element.on_click(move |event, window, cx| handler(event, window, cx));
        }

        let mut content = div()
            .id("face")
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.0));
        if icon.is_none()
            && let Some((lead_src, lead_size)) = self.leading_icon
        {
            content = content.child(Icon::new(lead_src, lead_size, text).alpha(0.92).into_element());
        }
        content = content.child(content_for(&icon, &label, text));
        if tactile {
            content = content.group_active(group, |style| style.top(px(0.5)).opacity(0.84));
        }
        if let Some(icon) = self.trailing_icon {
            content = content.child(Icon::new(icon, 12.0, text).into_element());
        }
        if let Some(badge) = self.badge {
            content = content.child(
                div()
                    .rounded(px(RadiusScale::CHIP))
                    .px(px(4.0))
                    .border_1()
                    .border_color(rgba(elevation.hairline))
                    .text_size(px(metrics.meta_size))
                    .child(badge),
            );
        }
        element.child(content)
    }
}

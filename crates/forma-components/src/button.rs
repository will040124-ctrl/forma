use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, MouseButton,
    MouseDownEvent, Role, Stateful, Window, canvas, div, prelude::*, px, rgb, rgba,
};

use crate::icon::{Icon, IconSource};
use crate::{
    ControlFeedback, ReliefKind, ReliefMotion,
    feedback::{Travel, button_interaction},
    relief::Cap,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Tinted,
    Elevated,
    Recessed,
}

pub struct Button {
    id: ElementId,
    label: String,
    variant: ButtonVariant,
    choice: Option<bool>,
    enabled: bool,
    error: bool,
    square: bool,
    square_size: f32,
    ceramic_size: Option<(f32, f32)>,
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
            choice: None,
            enabled: true,
            error: false,
            square: false,
            square_size: 36.0,
            ceramic_size: None,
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

    /// A retained choice. Command emphasis alone must never imply selection.
    pub fn selected(mut self, selected: bool) -> Self {
        self.choice = Some(selected);
        self
    }

    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    /// A fixed-size ceramic command key. When unavailable the key stays
    /// raised and only its printed label and icons are dimmed.
    pub fn ceramic_size(mut self, width: f32, height: f32) -> Self {
        if width.is_finite() && width > 0. && height.is_finite() && height > 0. {
            self.ceramic_size = Some((width, height));
        }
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
        self.into_animated_element(palette, metrics, false)
    }

    pub fn into_animated_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        reduced: bool,
    ) -> Stateful<Div> {
        // Only the main action and explicitly elevated keys occupy a raised
        // surface at rest. Keep the same geometry in all interaction states.
        let primary = self.variant == ButtonVariant::Primary;
        let ceramic = self.ceramic_size.is_some();
        let choice = self.choice;
        let raised =
            choice.is_none() && (ceramic || primary || self.variant == ButtonVariant::Elevated);
        let tinted = self.variant == ButtonVariant::Tinted;
        let text = match self.variant {
            _ if self.error => palette.error,
            ButtonVariant::Primary => palette.text,
            ButtonVariant::Tinted => palette.accent,
            ButtonVariant::Ghost if self.icon.is_none() => palette.text_muted,
            _ => palette.text,
        };
        let radius = if ceramic || self.pill || (self.square && !raised) {
            RadiusScale::PILL
        } else if raised {
            14.
        } else {
            metrics.control_radius.max(8.)
        };
        let mut element = div()
            .id(self.id)
            .relative()
            .flex()
            .min_w_0()
            .items_center()
            .justify_center()
            .rounded(px(radius))
            .border_1()
            .border_color(rgba(0))
            .text_size(px(metrics.body_size))
            .line_height(px(18.))
            .text_color(rgb(text))
            .role(Role::Button)
            .aria_label(self.label.clone())
            .aria_description(if self.error {
                crate::control_text("操作有误", "Action failed")
            } else {
                ""
            })
            .when_some(choice, |d, active| {
                d.aria_toggled(if active {
                    gpui::Toggled::True
                } else {
                    gpui::Toggled::False
                })
            })
            .font_weight(if choice == Some(true) {
                FontWeight::SEMIBOLD
            } else if ceramic {
                FontWeight::NORMAL
            } else if primary {
                FontWeight::SEMIBOLD
            } else if tinted || raised {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            });
        if let Some((width, height)) = self.ceramic_size {
            element = element
                .w(px(width))
                .h(px(height))
                .flex_none()
                .px(px(8.))
                .text_size(px(Travel::key_font_size(height)))
                .line_height(px(20.));
        } else if self.square {
            element = element.size(px(self.square_size)).flex_none();
        } else {
            element = element.px(px(if raised { 13. } else { 9. })).py(px(6.));
        }
        let legend = Travel::default();
        let motion = (self.enabled && !raised).then(ReliefMotion::default);
        // On a porcelain key the legend already travels with the cap. Only
        // share the pressure with its ink, never add a second translation.
        let has_icon = self.icon.is_some() || self.leading_icon.is_some() || self.trailing_icon.is_some();
        let cap_ink = (self.enabled && raised && has_icon).then(ReliefMotion::default);
        let kind = ReliefKind::Inscription;
        if self.enabled {
            element = element
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .tab_index(0)
                .cursor_pointer();
            let key_focus = self.focus.as_ref().filter(|_| self.on_click.is_some());
            if let Some(focus) = self.focus.clone() {
                element = element
                    .track_focus(&focus.clone().tab_stop(true))
                    .on_mouse_down(
                        MouseButton::Left,
                        move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                            focus.focus(window, cx);
                        },
                    );
            }
            if let Some(handler) = self.on_click {
                element = element
                    .block_mouse_except_scroll()
                    .on_click(move |event, window, cx| handler(event, window, cx));
            }
            if let Some(motion) = &motion {
                let selected = choice.unwrap_or(false);
                element = if let Some(focus) = key_focus {
                    element.relief_feedback_with_focus(
                        palette,
                        selected,
                        reduced,
                        kind,
                        motion.clone(),
                        focus,
                    )
                } else {
                    element.relief_feedback(palette, selected, reduced, kind, motion.clone())
                };
            } else {
                let travel = legend.clone();
                let ink = cap_ink.clone();
                element = button_interaction(
                    element,
                    key_focus,
                    false,
                    reduced,
                    move |bounds, state, w| {
                        if let Some(ink) = ink {
                            ink.update_pose(state);
                        }
                        travel.set(if state.reduced {
                            0.
                        } else {
                            1.12 * state.press
                        });
                        let mut cap = Cap::neutral(palette);
                        cap.pressure = state.press;
                        cap.hover = state.hover;
                        cap.paint(bounds, radius, w);
                    },
                );
            }
        } else if choice.is_some() {
            element = element.block_mouse_except_scroll().opacity(0.48);
        } else if ceramic {
            // Paint the same resting surface without any press listeners,
            // focus handle or key binding.
            element = element.block_mouse_except_scroll().child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| Cap::neutral(palette).paint(bounds, radius, w),
                )
                .absolute()
                .inset_0(),
            );
        } else {
            element = element.opacity(0.48);
            if raised {
                element = element.bg(Cap::neutral(palette).base);
            }
        }
        let mut content = div()
            .min_w_0()
            .when(ceramic && !self.enabled && choice.is_none(), |d| {
                d.opacity(0.48)
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.));
        let icon = |source, size| -> AnyElement {
            let icon = Icon::new(source, size, text);
            match motion.as_ref().or(cap_ink.as_ref()) {
                Some(m) => icon.relief(m.clone(), palette).into_element(),
                None => icon.into_element(),
            }
        };
        if self.icon.is_none()
            && let Some((src, size)) = self.leading_icon
        {
            content = content.child(icon(src, size));
        }
        content = if let Some((src, size)) = self.icon {
            content.child(icon(src, size))
        } else if let Some(m) = &motion {
            content.child(crate::tabs::relief_label(self.label, text, palette, m.clone()))
        } else {
            content.child(div().min_w_0().truncate().child(self.label))
        };
        if let Some(src) = self.trailing_icon {
            content = content.child(icon(src, 12.0));
        }
        if let Some(badge) = self.badge {
            content = content.child(
                div()
                    .flex_none()
                    .text_size(px(metrics.meta_size))
                    .opacity(0.82)
                    .child(badge),
            );
        }
        match motion {
            Some(m) => element.child(m.wrap(content)),
            None => element.child(legend.wrap(content)),
        }
    }
}

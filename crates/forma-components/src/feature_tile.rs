use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    App, ClickEvent, Div, ElementId, Role, Stateful, Toggled, Window, div, prelude::*, px, rgb,
    rgba,
};

use crate::{
    Icon, IconSource,
    support::{cap_shadow, chevron},
};

pub(crate) type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub struct FeatureTile {
    id: ElementId,
    label: String,
    icon: IconSource,
    active: bool,
    navigation: bool,
    on_click: Option<Press>,
}

impl FeatureTile {
    pub fn new(id: ElementId, label: impl Into<String>, icon: IconSource) -> Self {
        Self {
            id,
            label: label.into(),
            icon,
            active: false,
            navigation: false,
            on_click: None,
        }
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn navigation(mut self, navigation: bool) -> Self {
        self.navigation = navigation;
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
        let tint = if self.active {
            palette.accent
        } else {
            palette.glass_text_muted()
        };
        let (bg, hover, border) = if self.active {
            (elevation.cap_bg, elevation.cap_hover, elevation.cap_border)
        } else {
            (elevation.well_bg, elevation.well_hover, elevation.hairline)
        };
        let icon_badge_bg = if self.active {
            rgba((palette.accent << 8) | 0x24)
        } else {
            rgba((palette.text << 8) | 0x0b)
        };
        let mut top = div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded_full()
                    .bg(icon_badge_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(self.icon, 16.0, tint).into_element()),
            );
        if self.navigation {
            top = top.child(Icon::new(chevron(0), 12.0, palette.glass_text_muted()).into_element());
        }
        let mut tile = div()
            .id(self.id)
            .relative()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .min_h(px(72.0))
            .min_w_0()
            .flex_1()
            .p(px(10.0))
            .flex()
            .flex_col()
            .justify_between()
            .rounded(px(RadiusScale::TILE))
            .bg(rgba(bg))
            .border_1()
            .border_color(rgba(border))
            .text_color(rgb(palette.text))
            .text_size(px(metrics.meta_size))
            .font_weight(if self.active {
                gpui::FontWeight::MEDIUM
            } else {
                gpui::FontWeight::NORMAL
            })
            .child(top)
            .child(div().truncate().child(self.label));
        if !self.navigation {
            tile = tile.aria_toggled(if self.active {
                Toggled::True
            } else {
                Toggled::False
            });
        }
        if self.active {
            tile = tile.shadow(cap_shadow(palette));
        }
        if let Some(handler) = self.on_click {
            tile = tile
                .tab_index(0)
                .cursor_pointer()
                .hover(move |style| style.bg(rgba(hover)))
                .active(|style| style.top(px(0.75)).opacity(0.90))
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .on_click(move |event, window, cx| handler(event, window, cx));
        }
        tile
    }
}

use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, ClickEvent, Div, ElementId, Role, Stateful, Toggled, Window, div, prelude::*, px, rgb,
    rgba,
};

use crate::{ControlFeedback, Icon, IconSource, support::chevron};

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
        self.into_animated_element(palette, metrics, false)
    }
    pub fn into_animated_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        reduced: bool,
    ) -> Stateful<Div> {
        let selected = self.active && !self.navigation;
        let tint = if selected { palette.accent } else { palette.text };
        let mut tile = div()
            .id(self.id)
            .relative()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .min_h(px(54.))
            .min_w_0()
            .flex_1()
            .px(px(4.))
            .py(px(6.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgba(0))
            .text_color(rgb(tint))
            .text_size(px(metrics.meta_size))
            .font_weight(if selected {
                gpui::FontWeight::MEDIUM
            } else {
                gpui::FontWeight::NORMAL
            });
        if !self.navigation {
            tile = tile.aria_toggled(if self.active {
                Toggled::True
            } else {
                Toggled::False
            });
        }
        if let Some(handler) = self.on_click {
            tile = tile
                .tab_index(0)
                .cursor_pointer()
                .block_mouse_except_scroll()
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .key_feedback(palette, selected, reduced, 10.)
                .on_click(move |event, window, cx| handler(event, window, cx));
        } else {
            tile = tile.opacity(0.48);
        }
        // The navigation cue sits outside the icon's flow so all three
        // columns stay centered as the captions change language.
        let glyph = div()
            .relative()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(self.icon, 17., tint).into_element())
            .when(self.navigation, |row| {
                row.child(div().absolute().right(px(5.)).child(
                    Icon::new(chevron(0), 12., palette.glass_text_muted()).into_element(),
                ))
            });
        tile.child(glyph).child(
            div()
                .w_full()
                .min_w_0()
                .text_center()
                .line_clamp(2)
                .line_height(px(16.))
                .child(self.label),
        )
    }
}

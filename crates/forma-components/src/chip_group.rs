use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    App, ClickEvent, Div, ElementId, Role, Stateful, Toggled, Window, div, prelude::*, px, rgb,
    rgba,
};

use crate::{
    feature_tile::Press,
    support::{cap_shadow, sub_id},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChipSelection {
    Single,
    #[default]
    Multiple,
}

pub struct Chip {
    label: String,
    selected: bool,
    on_click: Press,
}

impl Chip {
    pub fn new(
        label: impl Into<String>,
        selected: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            selected,
            on_click: Rc::new(on_click),
        }
    }
}

/// Controlled selection. The caller updates its selected value or set in the click handler.
pub struct ChipGroup {
    id: ElementId,
    label: String,
    mode: ChipSelection,
    chips: Vec<Chip>,
}

impl ChipGroup {
    pub fn new(id: ElementId, label: impl Into<String>, chips: Vec<Chip>) -> Self {
        Self {
            id,
            label: label.into(),
            mode: ChipSelection::Multiple,
            chips,
        }
    }

    pub fn selection(mut self, mode: ChipSelection) -> Self {
        self.mode = mode;
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let elevation = palette.elevation();
        let single = self.mode == ChipSelection::Single;
        let mut group = div()
            .id(self.id.clone())
            .role(if single {
                Role::RadioGroup
            } else {
                Role::Group
            })
            .aria_label(self.label)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.0));
        for (index, chip) in self.chips.into_iter().enumerate() {
            let (bg, hover, border, text) = if chip.selected {
                (
                    elevation.cap_bg,
                    elevation.cap_hover,
                    elevation.cap_border,
                    palette.text,
                )
            } else {
                (
                    elevation.well_bg,
                    elevation.well_hover,
                    0,
                    palette.glass_text_muted(),
                )
            };
            let action = chip.on_click;
            let mut item = div()
                .id(sub_id(&self.id, &format!("chip:{index}")))
                .relative()
                .role(if single {
                    Role::RadioButton
                } else {
                    Role::CheckBox
                })
                .aria_label(chip.label.clone())
                .aria_toggled(if chip.selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .tab_index(0)
                .cursor_pointer()
                .h(px(26.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .rounded(px(RadiusScale::CHIP))
                .bg(rgba(bg))
                .border_1()
                .border_color(rgba(border))
                .text_color(rgb(text))
                .text_size(px(metrics.meta_size))
                .hover(move |style| style.bg(rgba(hover)).border_color(rgba(elevation.cap_border)))
                .active(|style| style.top(px(0.5)).opacity(0.88))
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .on_click(move |event, window, cx| action(event, window, cx))
                .child(chip.label);
            if chip.selected {
                item = item.shadow(cap_shadow(palette));
            }
            group = group.child(item);
        }
        group
    }
}

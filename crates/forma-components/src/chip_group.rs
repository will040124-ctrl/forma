pub(crate) mod indicator;
pub(crate) mod keys;

use std::{cell::Cell, rc::Rc};

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    App, ClickEvent, Div, ElementId, Role, Stateful, Toggled, Window, div, prelude::*, px, rgb,
    rgba,
};

use crate::{Icon, IconKind, feature_tile::Press, feedback::Travel, support::sub_id};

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
    bounds: Option<Rc<Cell<gpui::Bounds<gpui::Pixels>>>>,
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
            bounds: None,
        }
    }

    /// Track the visible key in window coordinates, including wrapped rows.
    /// Useful for positioning a tooltip or driving a native interaction test.
    pub fn track_bounds(mut self, target: &Rc<Cell<gpui::Bounds<gpui::Pixels>>>) -> Self {
        self.bounds = Some(target.clone());
        self
    }
}

/// Controlled selection. The caller updates its selected value or set in the click handler.
pub struct ChipGroup {
    id: ElementId,
    label: String,
    mode: ChipSelection,
    compact: bool,
    align_end: bool,
    segmented: bool,
    enabled: bool,
    key_size: Option<(f32, f32)>,
    chips: Vec<Chip>,
}

impl ChipGroup {
    pub fn new(id: ElementId, label: impl Into<String>, chips: Vec<Chip>) -> Self {
        Self {
            id,
            label: label.into(),
            mode: ChipSelection::Multiple,
            compact: false,
            align_end: false,
            segmented: false,
            enabled: true,
            key_size: None,
            chips,
        }
    }

    pub fn selection(mut self, mode: ChipSelection) -> Self {
        self.mode = mode;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Use one shallow recess for a related set of choices.
    pub fn segmented(mut self, segmented: bool) -> Self {
        self.segmented = segmented;
        self
    }

    /// Equal dimensions per key in a segmented, single-selection bank.
    /// A narrow row wraps whole keys, preserving their common pitch.
    pub fn key_size(mut self, width: f32, height: f32) -> Self {
        if width.is_finite() && width > 0. && height.is_finite() && height > 0. {
            self.key_size = Some((width, height));
        }
        self
    }

    pub fn align_end(mut self, align_end: bool) -> Self {
        self.align_end = align_end;
        self
    }

    /// A group leaving the panel can finish fading without retaining keyboard
    /// stops or triggering another choice during its exit.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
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
        use crate::ControlFeedback;
        let single = self.mode == ChipSelection::Single;
        let compact = self.compact;
        let segmented = self.segmented;
        let key_size = self.key_size.filter(|_| single && segmented);
        let font_size = if let Some((_, height)) = key_size {
            Travel::key_font_size(height)
        } else if compact {
            11.5
        } else {
            metrics.body_size.min(13.)
        };
        let bank =
            (single && segmented).then(|| keys::KeyBank::new(self.chips.len(), palette, reduced));
        let mut group = div()
            .id(self.id.clone())
            .role(if single {
                Role::RadioGroup
            } else {
                Role::Group
            })
            .aria_label(self.label)
            .relative()
            .min_w_0()
            .max_w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(if bank.is_some() { 0. } else { 3. }))
            .gap_y(px(4.));
        if let Some(bank) = &bank {
            group = group.child(bank.wells());
        }
        if self.align_end {
            group = group.justify_end();
        }
        for (index, chip) in self.chips.into_iter().enumerate() {
            let selected = chip.selected;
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
                .aria_toggled(if selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .min_w_0()
                .max_w_full()
                .when_some(key_size, |d, (width, height)| {
                    d.flex_none().w(px(width)).h(px(height)).px(px(6.))
                })
                .when(key_size.is_none(), |d| {
                    d.h(px(if compact { 28. } else { 34. }))
                        .px(px(if compact { 7. } else { 11. }))
                })
                .flex()
                .justify_center()
                .items_center()
                .rounded(px(9.))
                .border_1()
                .border_color(rgba(0))
                .text_color(if segmented && !selected && palette.is_dark() {
                    crate::relief::blend(rgb(palette.text_muted), rgb(palette.text), 0.32)
                } else {
                    rgb(if selected && segmented {
                        palette.text
                    } else if selected {
                        palette.accent
                    } else {
                        palette.text_muted
                    })
                })
                .text_size(px(font_size))
                .font_weight(if key_size.is_some() {
                    if selected {
                        gpui::FontWeight::MEDIUM
                    } else {
                        gpui::FontWeight::NORMAL
                    }
                } else if selected && segmented {
                    gpui::FontWeight::SEMIBOLD
                } else {
                    gpui::FontWeight::MEDIUM
                })
                .when(self.enabled, |d| {
                    d.tab_index(0)
                        .cursor_pointer()
                        .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                        .on_click(move |event, window, cx| action(event, window, cx))
                });
            if let Some(target) = chip.bounds {
                item = item.child(
                    gpui::canvas(
                        move |rect, window, _| {
                            target.set(rect.intersect(&window.content_mask().bounds))
                        },
                        |_, _, _, _| (),
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            let label = if segmented {
                Travel::stable_label(chip.label)
            } else {
                div().min_w_0().truncate().child(chip.label)
            };
            if let Some(bank) = &bank {
                let travel = Travel::default();
                // Include the fixed focus border horizontally so adjacent keys meet.
                item = item.child(
                    div()
                        .absolute()
                        .left(px(-1.))
                        .right(px(-1.))
                        .top_0()
                        .bottom_0()
                        .child(bank.face(index, selected, travel.clone())),
                );
                group = group.child(item.child(travel.wrap(label)));
                continue;
            }
            // An unjoined choice sinks in its own slot, including wrapped
            // rows. It never slides a raised cap across other choices.
            item = item.key_feedback(palette, selected, reduced, 8.);
            if !single {
                // Keep the glyph's advance even when it is absent. Toggling
                // several options cannot reflow the following choices.
                let check = div().size(px(13.)).flex_none().when(selected, |d| {
                    d.child(Icon::builtin(IconKind::Check, 13., palette.accent).into_element())
                });
                item = item.gap(px(4.)).child(check);
            }
            group = group.child(item.child(label));
        }
        group
    }
}

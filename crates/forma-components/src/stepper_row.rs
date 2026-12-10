use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Role, SpringAnimation,
    SpringConfig, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

use crate::{
    Button, ButtonVariant, Icon,
    feature_tile::Press,
    support::{chevron, spring_playback, sub_id},
};

pub struct StepperPreviewRow {
    id: ElementId,
    title: String,
    value: String,
    preview: Option<AnyElement>,
    mode: Option<AnyElement>,
    chips: Option<AnyElement>,
    action: Option<Press>,
    previous: Option<Press>,
    next: Option<Press>,
    expanded: bool,
    reduced_motion: bool,
}

impl StepperPreviewRow {
    pub fn new(id: ElementId, title: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            value: value.into(),
            preview: None,
            mode: None,
            chips: None,
            action: None,
            previous: None,
            next: None,
            expanded: false,
            reduced_motion: false,
        }
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn preview(mut self, preview: impl IntoElement) -> Self {
        self.preview = Some(preview.into_any_element());
        self
    }

    pub fn mode(mut self, mode: impl IntoElement) -> Self {
        self.mode = Some(mode.into_any_element());
        self
    }

    pub fn sub_chips(mut self, chips: impl IntoElement) -> Self {
        self.chips = Some(chips.into_any_element());
        self
    }

    pub fn picker(
        mut self,
        expanded: bool,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.expanded = expanded;
        self.action = Some(Rc::new(action));
        self
    }

    pub fn steps(
        mut self,
        previous: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        next: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.previous = Some(Rc::new(previous));
        self.next = Some(Rc::new(next));
        self
    }

    pub fn into_element(self, palette: ControlPalette, metrics: ControlMetrics) -> Stateful<Div> {
        let elevation = palette.elevation();
        let glass = palette.glass();
        let step = |suffix: &str, label: &str, turns: i32, action: Press| {
            Button::new(sub_id(&self.id, suffix), label)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .square_size(28.0)
                .with_icon(chevron(turns), 13.0)
                .on_click(move |event, window, cx| action(event, window, cx))
                .into_element(palette, metrics)
        };
        let mut row = div().flex().items_center().gap(px(8.0));
        if let Some(previous) = self.previous {
            row = row.child(step("prev", &format!("上一个{}", self.title), 2, previous));
        }
        if let Some(preview) = self.preview {
            row = row.child(
                div()
                    .w(px(34.0))
                    .h(px(34.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(rgba(elevation.hairline))
                    .overflow_hidden()
                    .bg(rgba(glass.plate_sub_tint))
                    .child(preview),
            );
        }
        let mut label = div()
            .id(sub_id(&self.id, "picker"))
            .min_w_0()
            .flex_1()
            .px(px(4.0))
            .py(px(2.0))
            .flex()
            .flex_col()
            .gap(px(1.5))
            .rounded(px(RadiusScale::CHIP))
            .border_1()
            .border_color(rgba(0))
            .child(
                div()
                    .text_color(rgb(palette.glass_text_muted()))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(self.title.clone()),
            );
        let mut value = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_color(rgb(palette.text))
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().truncate().child(self.value.clone()));
        if let Some(action) = self.action {
            let arrow_turns = if self.expanded { 3 } else { 1 };
            value =
                value.child(Icon::new(chevron(arrow_turns), 10.0, palette.glass_text_muted()).into_element());
            label = label
                .role(Role::Button)
                .aria_label(format!("{}，{}", self.title, self.value))
                .aria_expanded(self.expanded)
                .tab_index(0)
                .cursor_pointer()
                .hover(move |style| style.bg(rgba(elevation.well_hover)))
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .on_click(move |event, window, cx| action(event, window, cx));
        }
        row = row.child(label.child(value));
        if let Some(mode) = self.mode {
            row = row.child(mode);
        }
        if let Some(next) = self.next {
            row = row.child(step("next", &format!("下一个{}", self.title), 0, next));
        }
        let chips_id = sub_id(&self.id, "chips-reveal");
        let mut root = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title)
            .w_full()
            .flex_none()
            .px(px(10.0))
            .py(px(9.0))
            .rounded(px(RadiusScale::TILE))
            .border_1()
            .border_color(rgba(elevation.hairline))
            .bg(rgba(elevation.well_bg))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(row);
        if let Some(chips) = self.chips {
            let playback = spring_playback(self.reduced_motion);
            root = root.child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(rgba(elevation.hairline))
                    .child(
                        div().relative().w_full().child(chips).with_spring(
                            chips_id,
                            SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                                .to(1.0)
                                .from(0.0)
                                .playback(playback),
                            |el, p| {
                                let t = p.clamp(0.0, 1.0);
                                el.top(px(-5.0 * (1.0 - t))).opacity(t)
                            },
                        ),
                    ),
            );
        }
        root
    }
}

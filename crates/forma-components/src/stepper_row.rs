use std::rc::Rc;

use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Role, Stateful, Window, canvas, div,
    point, prelude::*, px, rgb, rgba,
};

use crate::{
    Button, ButtonVariant, ReliefKind, ReliefMotion,
    feature_tile::Press,
    support::{chevron, sub_id},
};

pub struct StepperPreviewRow {
    id: ElementId,
    title: String,
    value: String,
    preview: Option<AnyElement>,
    ink: ReliefMotion,
    mode: Option<AnyElement>,
    chips: Option<AnyElement>,
    action: Option<Press>,
    previous: Option<Press>,
    next: Option<Press>,
    expanded: bool,
    picker_progress: Option<f32>,
    reduced_motion: bool,
}

impl StepperPreviewRow {
    pub fn new(id: ElementId, title: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            value: value.into(),
            preview: None,
            ink: ReliefMotion::default(),
            mode: None,
            chips: None,
            action: None,
            previous: None,
            next: None,
            expanded: false,
            picker_progress: None,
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

    /// Illuminate the preview from the same input as the disclosure arrow.
    /// The row moves both parts, so the preview should not add travel.
    pub fn preview_with_relief<E: IntoElement>(self, preview: impl FnOnce(ReliefMotion) -> E) -> Self {
        let artwork = preview(self.ink.clone());
        self.preview(artwork)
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

    /// Reuse the picker reveal so its arrow reverses on the same frame.
    pub fn picker_progress(mut self, progress: f32) -> Self {
        self.picker_progress = Some(progress.clamp(0., 1.));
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
        use crate::ControlFeedback;
        let step = |suffix: &str, label: String, turns: i32, action: Press| {
            Button::new(sub_id(&self.id, suffix), label)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .square_size(32.)
                .with_icon(chevron(turns), 14.)
                .on_click(move |event, window, cx| action(event, window, cx))
                .into_animated_element(palette, metrics, self.reduced_motion)
                .flex_none()
        };
        let mut label = div()
            .id(sub_id(&self.id, "picker"))
            .relative()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(3.))
            .min_h(px(42.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgba(0));
        let mut value = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_color(rgb(palette.text))
            .text_size(px(14.5))
            .line_height(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().min_w_0().truncate().child(self.value.clone()));
        if let Some(action) = self.action {
            let progress = self.picker_progress.filter(|_| !self.reduced_motion)
                .unwrap_or(if self.expanded { 1. } else { 0. });
            value = value.child(disclosure(progress, palette, self.ink.clone()));
            label = label
                .role(Role::Button)
                .aria_label(format!(
                    "{}{}{}",
                    self.title,
                    crate::control_text("，", ", "),
                    self.value
                ))
                .aria_expanded(self.expanded)
                .tab_index(0)
                .cursor_pointer()
                .block_mouse_except_scroll()
                .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
                .on_click(move |e, w, cx| action(e, w, cx))
                .relief_feedback(
                    palette, self.expanded, self.reduced_motion, ReliefKind::Inscription, self.ink.clone(),
                );
        }
        if let Some(preview) = self.preview {
            label = label.child(self.ink.wrap(div().size(px(41.)).flex_none().child(preview)));
        }
        let summary = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .truncate()
                    .text_color(rgb(palette.glass_text_muted()))
                    .text_size(px(11.5))
                    .line_height(px(15.))
                    .child(self.title.clone()),
            )
            .child(value);
        let mut row = div()
            .w_full()
            .min_w_0()
            .flex_none()
            .flex()
            .gap(px(6.))
            .items_center()
            .child(label.child(self.ink.wrap(summary)));
        if let Some(mode) = self.mode {
            row = row.child(mode);
        }
        if self.previous.is_some() || self.next.is_some() {
            let mut pair = div().flex_none().flex().items_center().gap(px(3.));
            if let Some(prev) = self.previous {
                pair = pair.child(step(
                    "prev",
                    format!(
                        "{}{}",
                        crate::control_text("上一个", "Previous "),
                        self.title
                    ),
                    2,
                    prev,
                ));
            }
            if let Some(next) = self.next {
                pair = pair.child(step(
                    "next",
                    format!("{}{}", crate::control_text("下一个", "Next "), self.title),
                    0,
                    next,
                ));
            }
            row = row.child(pair);
        }
        let mut root = div()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title)
            .w_full()
            .flex_none()
            .px(px(10.0))
            .py(px(9.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(row);
        if let Some(chips) = self.chips {
            // The picker owns its expansion. Keep the other options in place
            // and immediately usable when changing pages with the keyboard.
            root = root.child(div().w_full().min_w_0().child(chips));
        }
        root
    }
}

fn disclosure(progress: f32, palette: ControlPalette, ink: ReliefMotion) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let center = bounds.center();
            let direction = 1. - 2. * progress;
            let mut path = gpui::PathBuilder::default().with_style(gpui::PathStyle::Stroke(
                gpui::StrokeOptions {
                    line_cap: gpui::LineCap::Round,
                    line_join: gpui::LineJoin::Round,
                    line_width: 1.18,
                    ..Default::default()
                },
            ));
            // Match the optical endpoints of the 12 px up/down chevrons.
            let y = px(-1.4 * direction);
            path.move_to(center + point(px(-3.1), y));
            path.line_to(center + point(px(0.), px(1.7 * direction)));
            path.line_to(center + point(px(3.1), y));
            ink.paint_paths(w, &[path.build().ok()], palette.glass_text_muted(), 0.82, palette);
        },
    ).size(px(12.)).flex_none()
}

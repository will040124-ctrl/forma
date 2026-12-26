use super::*;
use crate::music_map::MadElement;
use forma_ui::{ControlFeedback, ReliefKind, ReliefMotion};
use gpui::rgba;

impl AppState {
    pub(super) fn mad_element_picker(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.center_palette();
        let selected = self.mad_choice();
        let generation = self.playback_generation;
        let detail = if selected == MadElement::Auto {
            crate::ui_format!("自动 · {}", "Auto · {}", self.mad_element().label())
        } else {
            crate::i18n::text("仅这首歌", "This track").to_owned()
        };
        let mut row = div()
            .id("mad-element")
            .role(Role::RadioGroup)
            .aria_label(crate::i18n::text(
                "本曲 MAD 背景元素",
                "MAD background for this track",
            ))
            .flex()
            .w_full()
            .gap(px(4.));
        for (index, choice) in MadElement::ALL.into_iter().enumerate() {
            let active = selected == choice;
            let motion = ReliefMotion::default();
            let focus = self.focus.get(format!("center:mad:{index}"), cx).tab_stop(active);
            let ink = if active {
                palette.text
            } else {
                palette.glass_text_muted()
            };
            row = row.child(
                div()
                    .id(("mad-choice", choice as usize))
                    .role(Role::RadioButton)
                    .aria_label(choice.label())
                    .aria_toggled(if active {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .track_focus(&focus)
                    .cursor_pointer()
                    .min_w_0()
                    .flex_1()
                    .h(px(54.))
                    .relative()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgba(0))
                    .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                    .relief_feedback_with_focus(
                        palette, active, self.reduced, ReliefKind::Inscription, motion.clone(), &focus,
                    )
                    .on_key_down(cx.listener(move |this, e: &KeyDownEvent, w, cx| {
                        if e.keystroke.modifiers.modified() { return; }
                        let count = MadElement::ALL.len();
                        if let Some(next) = super::scenes::choice_target(&e.keystroke.key, index, count, count) {
                            cx.stop_propagation();
                            this.focus.get(format!("center:mad:{next}"), cx).focus(w, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if this.playback_generation == generation {
                            this.set_mad_element(choice, cx);
                        }
                    }))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap(px(3.))
                    .child(div().w(px(45.)).max_w_full().h(px(27.)).child(
                        super::scenes::element_sample(
                            choice,
                            if active { palette.accent } else { ink },
                            motion.clone(),
                            palette,
                        ),
                    ))
                    .child(
                        div()
                            .text_color(rgb(ink))
                            .text_size(px(11.))
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .line_height(px(15.))
                            .truncate()
                            .max_w_full()
                            .child(motion.wrap(motion.lettering(choice.label(), ink, palette))),
                    ),
            );
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .w_full()
                    .gap(px(8.))
                    .justify_between()
                    .text_color(rgb(palette.glass_text_muted()))
                    .text_size(px(11.5))
                    .child(div().flex_none().child(crate::i18n::text("本曲元素", "Elements")))
                    .child(div().min_w_0().truncate().child(detail)),
            )
            .child(row)
    }
}

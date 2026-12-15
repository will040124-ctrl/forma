use super::*;
use crate::music_map::MadElement;
use gpui::{PathBuilder, point, rgba};

// Draw small silhouettes without starting a projector for every option.
fn mark(element: MadElement, ink: u32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let origin = bounds.center();
            let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
            let mut stroke = |weight: f32, path: &dyn Fn(&mut PathBuilder)| {
                let mut p = PathBuilder::stroke(px(weight));
                path(&mut p);
                if let Ok(shape) = p.build() {
                    window.paint_path(shape, rgb(ink));
                }
            };
            match element {
                MadElement::Auto => stroke(1.4, &|p| {
                    for (i, h) in [2., 5., 8., 3., 6., 4., 1.].into_iter().enumerate() {
                        let x = (i as f32 - 3.) * 3.3;
                        p.move_to(at(x, -h));
                        p.line_to(at(x, h));
                    }
                }),
                MadElement::Sun => stroke(1.3, &|p| {
                    p.move_to(at(-13., 1.));
                    p.line_to(at(13., 1.));
                    p.move_to(at(-7.5, 1.));
                    for i in 1..=24 {
                        let a = std::f32::consts::PI * i as f32 / 24.;
                        p.line_to(at(-7.5 * a.cos(), 1. - 7.5 * a.sin()));
                    }
                    for (y, w) in [(3.8, 6.7), (6.6, 4.2)] {
                        p.move_to(at(-w, y));
                        p.line_to(at(w, y));
                    }
                }),
                MadElement::Orbit => stroke(1.18, &|p| {
                    for (rx, ry) in [(6.3, 6.3), (13.5, 3.1)] {
                        for i in 0..=36 {
                            let a = std::f32::consts::TAU * i as f32 / 36.;
                            let (x, y) = (rx * a.cos(), ry * a.sin());
                            let point = at(x * 0.94 + y * 0.34, y * 0.94 - x * 0.34);
                            if i == 0 {
                                p.move_to(point);
                            } else {
                                p.line_to(point);
                            }
                        }
                    }
                }),
                MadElement::Rift => stroke(2.25, &|p| {
                    for (i, h) in [3., 6., 4., 7., 4., 5., 2.].into_iter().enumerate() {
                        let x = (i as f32 - 3.) * 3.1;
                        for side in [-1., 1.] {
                            let y = -x * 0.28;
                            p.move_to(at(x + side * 1.6, y + side));
                            p.line_to(at(x + side * 1.6, y + side * h));
                        }
                    }
                }),
                MadElement::Tide => stroke(1.2, &|p| {
                    for y in [-3.8, 0., 3.8] {
                        for i in 0..=32 {
                            let x = (i as f32 - 16.) * 0.8;
                            let point = at(x, y + 2.3 * (x * 0.255 + y * 0.08).sin());
                            if i == 0 {
                                p.move_to(point);
                            } else {
                                p.line_to(point);
                            }
                        }
                    }
                }),
            }
        },
    )
    .w_full()
    .h(px(21.))
}

impl AppState {
    pub(super) fn mad_element_picker(&self, cx: &mut Context<Self>) -> Div {
        let palette = self.palette();
        let caps = palette.elevation();
        let selected = self.mad_choice();
        let generation = self.playback_generation;
        let detail = if selected == MadElement::Auto {
            format!("自动 · {}", self.mad_element().label())
        } else {
            "仅这首歌".to_owned()
        };
        let mut row = div()
            .id("mad-element")
            .role(Role::RadioGroup)
            .aria_label("本曲 MAD 背景元素")
            .flex()
            .w_full()
            .gap(px(4.));
        for choice in MadElement::ALL {
            let active = selected == choice;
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
                    .tab_index(0)
                    .cursor_pointer()
                    .min_w_0()
                    .flex_1()
                    .h(px(49.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgba(if active {
                        caps.cap_border
                    } else {
                        caps.hairline
                    }))
                    .bg(rgba(if active { caps.cap_bg } else { caps.well_bg }))
                    .hover(move |s| s.bg(rgba(caps.cap_hover)))
                    .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                    .active(|s| s.opacity(0.8))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.playback_generation == generation {
                            this.set_mad_element(choice, cx);
                        }
                    }))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap(px(1.))
                    .child(mark(choice, ink))
                    .child(
                        div()
                            .text_color(rgb(ink))
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .child(choice.label()),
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
                    .justify_between()
                    .text_color(rgb(palette.glass_text_muted()))
                    .text_size(px(11.5))
                    .child("本曲元素")
                    .child(detail),
            )
            .child(row)
    }
}

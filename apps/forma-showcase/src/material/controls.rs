use super::*;
use forma_ui::{
    Button, ButtonVariant, FloatingDock, IconSource, PillSwitch, Slider, Tabs, TabsVariant,
};
use std::time::Duration;

#[derive(Clone, Copy)]
enum Adjustment {
    Opacity,
    Optics,
    Interval,
}

impl Showcase {
    pub(super) fn lab_header(&self, p: ControlPalette, cx: &mut Context<Self>) -> Div {
        let theme = Tabs::new(
            "showcase:theme".into(),
            vec!["暖白".into(), "石墨".into()],
            usize::from(!self.light),
            &self.bank.get("shell.theme", cx),
            |this: &mut Self, index, _, cx| {
                if this.light != (index == 0) {
                    this.toggle_theme(cx);
                }
            },
        )
        .variant(TabsVariant::Segmented)
        .key_size(82., 40.)
        .reduced_motion(self.reduced)
        .into_element(p, ControlMetrics::DEFAULT, cx)
        .aria_label("界面主题");

        ui::row(12.)
            .w_full()
            .flex_none()
            .when(self.bench.enabled, |row| row.child(
                Button::new("lab:return".into(), "控件库")
                    .variant(ButtonVariant::Ghost)
                    .leading_icon(IconSource::builtin(IconKind::ChevronLeft), 16.)
                    .focus(&self.bank.get("mat.return", cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_bench(crate::workbench::AUDIO, window, cx);
                    }))
                    .into_animated_element(p, ControlMetrics::DEFAULT, self.reduced)
                    .aria_label("返回控件库")
            ))
            .when(!self.bench.enabled, |row| row.child(Icon::builtin(IconKind::Layers, 23., p.text).into_element()))
            .child(
                ui::heading(p, "Forma 材质实验室")
                    .id("lab:title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(23.)),
            )
            .child(div().flex_1())
            .child(theme)
    }

    fn lab_slider(&self, parameter: Adjustment, p: ControlPalette, cx: &mut Context<Self>) -> Div {
        let page = &self.material;
        let (id, label, value, min, max, step, drag) = match parameter {
            Adjustment::Opacity => (
                "lab:opacity",
                "不透明度",
                page.opacity_scale,
                0.4,
                1.6,
                0.05,
                &page.opacity_drag,
            ),
            Adjustment::Optics => (
                "lab:optics",
                "光效强度",
                page.optics_intensity,
                0.,
                2.,
                0.05,
                &page.optics_drag,
            ),
            Adjustment::Interval => (
                "lab:interval",
                "轮播间隔",
                page.interval,
                2.,
                10.,
                1.,
                &page.interval_drag,
            ),
        };
        let interval = matches!(parameter, Adjustment::Interval);
        let slider = Slider::new(
            id.into(),
            value,
            min,
            max,
            &self.bank.get(id, cx),
            drag.clone(),
            move |s: &mut Self, next, _, cx| {
                match parameter {
                    Adjustment::Opacity => s.material.opacity_scale = next,
                    Adjustment::Optics => s.material.optics_intensity = next,
                    Adjustment::Interval => s.material.interval = next,
                }
                cx.notify();
            },
        )
        .step(step)
        .label(label)
        .tactile()
        .fill(true)
        .reduced_motion(self.reduced)
        .into_element(p, ControlMetrics::DEFAULT, cx);

        ui::row(12.)
            .w_full()
            .flex_none()
            .text_color(rgb(p.text))
            .text_size(px(14.))
            .child(
                div()
                    .flex_none()
                    .child(if interval { "间隔" } else { label }),
            )
            .child(div().min_w_0().flex_1().child(slider))
            .child(
                div()
                    .flex_none()
                    .w(px(if interval { 36. } else { 53. }))
                    .text_right()
                    .text_color(rgb(p.glass_text_muted()))
                    .when(!interval, |d| d.font_family("Consolas"))
                    .child(if interval {
                        format!("{value:.0} 秒")
                    } else {
                        format!("{value:.2}×")
                    }),
            )
    }

    pub(super) fn lab_console(&self, p: ControlPalette, width: f32, cx: &mut Context<Self>) -> Div {
        let m = ControlMetrics::DEFAULT;
        let reset = Button::new("lab:reset".into(), "重置")
            .variant(ButtonVariant::Ghost)
            .leading_icon(IconSource::builtin(IconKind::Refresh), 14.)
            .focus(&self.bank.get("mat.reset", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.material.opacity_scale = 1.;
                this.material.optics_intensity = 1.;
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced)
            .aria_label("重置光学参数");
        let heading = |title: &'static str| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(15.))
                .text_color(rgb(p.text))
                .child(title)
        };
        let tuner = SectionCard::new("lab:tuner".into(), "")
            .instrument(self.material.selected_family)
            .row(
                ui::row(12.)
                    .w_full()
                    .justify_between()
                    .child(heading("光学参数"))
                    .child(reset),
            )
            .row(self.lab_slider(Adjustment::Opacity, p, cx))
            .row(self.lab_slider(Adjustment::Optics, p, cx))
            .into_element(p, m)
            .aria_label("光学参数")
            .flex_none()
            .w(px((width * 0.57).round()))
            .px(px(22.))
            .py(px(16.))
            .gap(px(11.));

        let mut keys = forma_ui::KeyMatrix::new(BACKGROUNDS.len(), 36.)
            .reduced_motion(self.reduced);
        for (index, label) in BACKGROUNDS.into_iter().enumerate() {
            keys = keys.key(
                self.radio(Choice::Background, index, label, cx),
                index == self.material.background,
                label,
            );
        }
        let backdrops = div()
            .id("lab:backgrounds")
            .role(Role::RadioGroup)
            .aria_label("预览背景")
            .w_full()
            .child(keys.into_element(p));
        let reduced = PillSwitch::new(
            "lab:motion".into(),
            self.reduced,
            &self.bank.get("lab:motion", cx),
        )
        .label("减少动效")
        .large(true)
        .reduced_motion(self.reduced)
        .on_toggle(|s: &mut Self, enabled, _, cx| {
            if enabled != s.reduced {
                s.toggle_reduced(cx);
            }
        })
        .into_element(p, m, cx);
        let environment = SectionCard::new("lab:environment".into(), "")
            .plain()
            .row(ui::row(0.).h(px(32.)).child(heading("预览背景")))
            .row(backdrops)
            .row(
                ui::row(8.)
                    .w_full()
                    .justify_between()
                    .text_size(px(14.))
                    .child("减少动效")
                    .child(reduced),
            )
            .into_element(p, m)
            .aria_label("预览环境")
            .px(px(8.))
            .py(px(16.))
            .gap(px(9.));
        ui::row(30.)
            .w_full()
            .flex_none()
            .items_start()
            .child(tuner)
            .child(div().flex_1().min_w_0().child(environment))
    }

    // The transport drives a visual comparison only. No audio device, media
    // session or background timer is kept alive after pause or window close.
    fn toggle_carousel(&mut self, cx: &mut Context<Self>) {
        if self.material.carousel.take().is_none() {
            self.material.carousel = Some(cx.spawn(async move |view, cx| {
                while let Ok(delay) = view.read_with(cx, |s, _| s.material.interval) {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(delay))
                        .await;
                    if view
                        .update_in(cx, |s, _, cx| s.advance_sample(1, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn advance_sample(&mut self, delta: isize, cx: &mut Context<Self>) {
        let next = (self.material.index() as isize + delta).rem_euclid(FINISHES.len() as isize);
        self.material.selected_family = FINISHES[next as usize];
        cx.notify();
    }

    pub(super) fn lab_dock(
        &self,
        p: ControlPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = &self.material;
        let playing = page.carousel.is_some();
        let identity = ui::row(12.)
            .child(Icon::builtin(IconKind::Layers, 24., p.text).into_element())
            .child(
                ui::column(2.)
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .child(page.selected_family.name_zh()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(p.glass_text_muted()))
                            .child(format!(
                                "材质轮播   {:02} / {:02}",
                                page.index() + 1,
                                FINISHES.len()
                            )),
                    ),
            );
        let mut transport = ui::row(10.);
        for (id, label, kind, delta) in [
            ("lab:prev", "上一种材质", IconKind::Prev, -1),
            if playing {
                ("lab:play", "暂停轮播", IconKind::Pause, 0)
            } else {
                ("lab:play", "开始轮播", IconKind::Play, 0)
            },
            ("lab:next", "下一种材质", IconKind::Next, 1),
        ] {
            let button = Button::new(id.into(), label)
                .with_icon(IconSource::builtin(kind), 18.)
                .square(true)
                .focus(&self.bank.get(id, cx))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if delta == 0 {
                        s.toggle_carousel(cx);
                    } else {
                        s.advance_sample(delta, cx);
                    }
                }));
            let button = if delta == 0 {
                button
                    .variant(ButtonVariant::Elevated)
                    .ceramic_size(46., 46.)
            } else {
                button.variant(ButtonVariant::Secondary)
            };
            transport = transport.child(button.into_animated_element(
                p,
                ControlMetrics::DEFAULT,
                self.reduced,
            ));
        }
        let interval =
            div()
                .w(px(224.))
                .max_w_full()
                .child(self.lab_slider(Adjustment::Interval, p, cx));
        FloatingDock::new("lab:dock".into(), identity, transport, interval)
            .material_config(
                page.config(page.selected_family, self.reduced)
                    .with_readability(0.76),
            )
            .backdrop(page.diffuse())
            .reduced_motion(self.reduced)
            .into_element(p)
    }
}

//! Status page: non-interactive progress, static loading placeholders, empty
//! states with a way out, and a host-driven status line.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, EmptyState, MotionClock, ProgressBar,
    ProgressState, Skeleton, Toast, ToastState,
};
use gpui::{AnyElement, Context, ElementId, Window, div, prelude::*, px};

use crate::{Showcase, ui};

pub struct StatusState {
    pub clock: MotionClock,
    pub progress: ProgressState,
    pub toast: ToastState,
}

impl StatusState {
    pub fn new(_cx: &mut Context<Showcase>) -> Self {
        Self {
            clock: MotionClock::new(),
            progress: ProgressState::new(0.42),
            toast: ToastState::new(),
        }
    }

    pub fn set_reduced(&mut self, reduced: bool, _cx: &mut Context<Showcase>) {
        self.progress.set_reduced(reduced);
        self.toast.set_reduced_motion(reduced);
    }
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

impl Showcase {
    pub fn render_status(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.feedback
            .clock
            .tick(&mut self.feedback.progress, window, |p, dt| p.tick(dt));
        self.feedback
            .clock
            .tick(&mut self.feedback.toast, window, |t, dt| t.tick(dt));

        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let spring = self.feedback.progress.value();
        let toast_visible = self.feedback.toast.is_visible();
        let toast_message = self.feedback.toast.message().to_string();
        let toast_progress = self.feedback.toast.progress();

        let bars = ui::section(
            palette,
            metrics,
            "ProgressBar · 非交互",
            "填满父宽，不用手算像素；缓冲区间画在已播放和已缓冲之间",
        )
        .child(ui::field(
            palette,
            metrics,
            "确定 + 缓冲（42% / 71%）",
            ProgressBar::new(ElementId::Name("showcase:st:bar".into()), 0.42)
                .buffer(0.71)
                .height(6.0)
                .label("播放进度")
                .into_element(palette, metrics),
        ))
        .child(ui::field(
            palette,
            metrics,
            format!("弹簧进度 · {}", percent(spring)),
            ProgressBar::new(ElementId::Name("showcase:st:spring".into()), spring)
                .height(6.0)
                .label("弹簧进度")
                .into_element(palette, metrics),
        ))
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:st:less".into()), "−10%")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("st.less", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let target = (this.feedback.progress.value() - 0.1).clamp(0.0, 1.0);
                            this.feedback.progress.set_target(target);
                            this.say(format!("ProgressState::set_target · {}", percent(target)));
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:st:more".into()), "+10%")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.bank.get("st.more", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let target = (this.feedback.progress.value() + 0.1).clamp(0.0, 1.0);
                            this.feedback.progress.set_target(target);
                            this.say(format!("ProgressState::set_target · {}", percent(target)));
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:st:reset".into()), "归零")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("st.reset", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.feedback.progress.jump_to(0.0);
                            this.say("ProgressState::jump_to · 无动画直接落位");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                ),
        )
        .child(ui::field(
            palette,
            metrics,
            "不定态",
            ProgressBar::new(ElementId::Name("showcase:st:unknown".into()), 0.0)
                .indeterminate(true)
                .height(6.0)
                .label("总量未知")
                .into_element(palette, metrics),
        ))
        .child(ui::readout(
            palette,
            metrics,
            "不定态是静止的：design-usage §9 禁止循环呼吸动画",
        ));

        let skeleton = ui::section(
            palette,
            metrics,
            "Skeleton · 静态占位",
            "只用形状说明内容在来的路上，不做 shimmer",
        )
        .child(
            ui::row(16.0)
                .items_start()
                .child(Skeleton::block(72.0, 72.0).into_element(palette))
                .child(ui::column(8.0).flex_1().child(Skeleton::lines(3, 8.0, palette))),
        );

        let toast_row = div().h(px(44.0)).flex().items_center().child(if toast_visible {
            Toast::new(ElementId::Name("showcase:st:toast".into()), toast_message)
                .progress(toast_progress)
                .into_element(palette, metrics)
                .into_any_element()
        } else {
            ui::meta(palette, metrics, "状态条空闲").into_any_element()
        });

        let empty = ui::section(
            palette,
            metrics,
            "EmptyState · 原因 + 下一步",
            "不能只显示「暂无数据」：要说清为什么空，并给出出口",
        )
        .child(
            EmptyState::new(
                ElementId::Name("showcase:st:empty".into()),
                "曲库为空",
                "还没有添加本地文件夹，先选一个包含音频的目录。",
            )
            .action(
                Button::new(ElementId::Name("showcase:st:add".into()), "添加文件夹")
                    .variant(ButtonVariant::Primary)
                    .focus(&self.bank.get("st.add", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.feedback.toast.show("正在打开文件夹选择…");
                        this.say("ToastState::show · 停留后自动退场");
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            )
            .into_element(palette, metrics),
        );

        let toast_section = ui::section(
            palette,
            metrics,
            "Toast · 状态条",
            "ToastState 自己计停留与退场；调用方只负责 tick",
        )
        .child(toast_row)
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:st:toast:show".into()), "显示")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("st.toast.show", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.feedback.toast.show("正在打开歌单…");
                            this.say("ToastState::show");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:st:toast:hide".into()), "提前关闭")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("st.toast.hide", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.feedback.toast.dismiss();
                            this.say("ToastState::dismiss · 仍走退场弹簧");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                ),
        );

        ui::row(16.0)
            .items_start()
            .child(
                ui::column(16.0)
                    .w(px(660.0))
                    .flex_none()
                    .child(bars)
                    .child(skeleton),
            )
            .child(
                ui::column(16.0)
                    .flex_1()
                    .child(toast_section)
                    .child(empty),
            )
            .into_any_element()
    }
}
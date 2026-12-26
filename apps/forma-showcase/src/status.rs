//! Status page: non-interactive progress, static loading placeholders, empty
//! states with a way out, and a host-driven status line.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, EmptyState, MotionClock, ProgressBar, ProgressState,
    Skeleton, Toast, ToastState,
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

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Showcase>) {
        let reduced = reduced || cx.reduce_motion();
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
            "进度条",
            "深色段表示已播放，浅色段表示已缓冲。",
        )
        .child(ui::field(
            palette,
            metrics,
            "已播放 42% · 已缓冲 71%",
            ProgressBar::new(ElementId::Name("showcase:st:bar".into()), 0.42)
                .buffer(0.71)
                .height(6.0)
                .label("播放进度")
                .into_element(palette, metrics),
        ))
        .child(ui::field(
            palette,
            metrics,
            format!("当前进度 · {}", percent(spring)),
            ProgressBar::new(ElementId::Name("showcase:st:spring".into()), spring)
                .height(6.0)
                .label("当前进度")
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
                            this.say(format!("目标进度 · {}", percent(target)));
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:st:more".into()), "+10%")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.bank.get("st.more", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let target = (this.feedback.progress.value() + 0.1).clamp(0.0, 1.0);
                            this.feedback.progress.set_target(target);
                            this.say(format!("目标进度 · {}", percent(target)));
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:st:reset".into()), "归零")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("st.reset", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.feedback.progress.jump_to(0.0);
                            this.say("进度已归零");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                ),
        )
        .child(ui::field(
            palette,
            metrics,
            "总量未知",
            ProgressBar::new(ElementId::Name("showcase:st:unknown".into()), 0.0)
                .indeterminate(true)
                .height(6.0)
                .label("总量未知")
                .into_element(palette, metrics),
        ))
        .child(ui::readout(
            palette,
            metrics,
            "还在计算总量时，进度条不显示百分比。",
        ));

        let skeleton = ui::section(
            palette,
            metrics,
            "内容加载中",
            "封面和标题会出现在下方的预留位置。",
        )
        .child(
            ui::row(16.0)
                .items_start()
                .child(Skeleton::block(72.0, 72.0).into_element(palette))
                .child(
                    ui::column(8.0)
                        .flex_1()
                        .child(Skeleton::lines(3, 8.0, palette)),
                ),
        );

        let toast_row = div()
            .h(px(44.0))
            .flex()
            .items_center()
            .child(if toast_visible {
                Toast::new(ElementId::Name("showcase:st:toast".into()), toast_message)
                    .progress(toast_progress)
                    .into_element(palette, metrics)
                    .into_any_element()
            } else {
                ui::meta(palette, metrics, "暂无提示").into_any_element()
            });

        let empty = ui::section(
            palette,
            metrics,
            "空白状态",
            "点按下方按钮，预览添加音乐时的提示。",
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
                        this.feedback.toast.show("请选择存放音乐的文件夹");
                        this.say("已显示添加文件夹的提示");
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
            )
            .into_element(palette, metrics),
        );

        let toast_section = ui::section(
            palette,
            metrics,
            "短时提示",
            "提示会自动消失，也可以提前关闭。",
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
                            this.say("已显示歌单提示");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:st:toast:hide".into()), "提前关闭")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("st.toast.hide", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.feedback.toast.dismiss();
                            this.say("提示已关闭");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                ),
        );

        let stacked = self.bench_width(window) < 891.;
        ui::row(16.0)
            .items_start().w_full()
            .when(stacked, |r| r.flex_col())
            .child(
                ui::column(16.0)
                    .w(px(540.0))
                    .flex_none().when(stacked, |c| c.w_full())
                    .child(bars)
                    .child(skeleton),
            )
            .child(ui::column(16.0).flex_1().when(stacked, |c| c.flex_none().w_full()).child(toast_section).child(empty))
            .into_any_element()
    }
}

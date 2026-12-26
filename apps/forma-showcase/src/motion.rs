//! Motion page: a caller-held `Spring` advanced by `MotionClock`, with the
//! measured position/velocity shown next to the controls that produced them.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, MotionClock, MotionPreset, RadioGroup, Spring,
};
use gpui::{AnyElement, Context, ElementId, Window, div, prelude::*, px, rgb};

use crate::{Showcase, ui};

const TRACK_W: f32 = 620.0;
const BLOCK: f32 = 32.0;
const TRAIL: usize = 120;

const PRESETS: [MotionPreset; 5] = [
    MotionPreset::Precision,
    MotionPreset::Natural,
    MotionPreset::Orbital,
    MotionPreset::Focus,
    MotionPreset::Release,
];
const PRESET_LABELS: [&str; 5] = ["精准", "自然", "环绕", "聚焦", "释放"];

pub struct MotionPage {
    pub preset: usize,
    pub spring: Spring,
    pub clock: MotionClock,
    pub trail: Vec<f32>,
}

impl MotionPage {
    pub fn new(_cx: &mut Context<Showcase>) -> Self {
        Self {
            preset: 1,
            spring: MotionPreset::Natural.spring_from(0.0),
            clock: MotionClock::new(),
            trail: vec![0.0; TRAIL],
        }
    }

    fn retarget(&mut self, target: f32, reduced: bool) {
        if reduced {
            self.spring.position = target;
            self.spring.target = target;
            self.spring.velocity = 0.0;
        } else {
            // Retarget keeps the current velocity: no reset to zero.
            self.spring.retarget(target);
        }
    }

    fn apply_preset(&mut self, index: usize) {
        let (k, c, m) = PRESETS[index].spring();
        self.spring.stiffness = k;
        self.spring.damping = c;
        self.spring.mass = m;
        self.preset = index;
    }
}

impl Showcase {
    pub fn render_motion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let reduced = self.reduced || cx.reduce_motion();
        if reduced {
            let target = self.motion.spring.target;
            self.motion.retarget(target, true);
        }
        let active = self
            .motion
            .clock
            .tick(&mut self.motion.spring, window, |spring, dt| {
                spring.step(dt);
                !spring.is_settled(0.0005, 0.005)
            });
        self.motion.trail.push(self.motion.spring.position);
        if self.motion.trail.len() > TRAIL {
            self.motion.trail.remove(0);
        }

        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let spring = self.motion.spring;
        let preset = self.motion.preset;
        let trail = self.motion.trail.clone();

        let track = div()
            .relative()
            .w(px(TRACK_W))
            .h(px(64.0))

            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .top(px(30.0))
                    .h(px(4.0))
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                forma_ui::paint_control_well(bounds, 2., palette, window);
                            },
                        )
                        .size_full(),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(
                        16.0 + spring.position.clamp(0.0, 1.0) * (TRACK_W - 32.0 - BLOCK)
                    ))
                    .top(px(16.0))
                    .w(px(BLOCK))
                    .h(px(BLOCK))
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                forma_ui::paint_keycap(bounds, 8., palette, 0., window);
                            },
                        )
                        .size_full(),
                    ),
            );

        let curve = ui::row(1.0)
            .h(px(64.0))
            .items_end()
            .children(trail.iter().map(|value| {
                div()
                    .w(px(4.0))
                    .h(px((4.0 + value.clamp(0.0, 1.0) * 56.0).max(2.0)))
                    .bg(rgb(palette.text_muted))
                    .into_any_element()
            }));

        let stage = ui::section(
            palette,
            metrics,
            "弹簧运动",
            "切换左右端点，观察滑块如何减速、转向和停靠。",
        )
        .child(track)
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:mo:left".into()), "移到左端")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("mo.left", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let reduced = this.reduced || cx.reduce_motion();
                            this.motion.retarget(0.0, reduced);
                            this.say("目标 · 左端");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:mo:right".into()), "移到右端")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.bank.get("mo.right", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let reduced = this.reduced || cx.reduce_motion();
                            this.motion.retarget(1.0, reduced);
                            this.say("目标 · 右端");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:mo:impulse".into()), "向右轻推")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("mo.impulse", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.reduced || cx.reduce_motion() {
                                this.say("已开启减少动效，滑块保持在目标位置");
                            } else {
                                this.motion.spring.velocity += 6.0;
                                this.say("已向右轻推");
                            }
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:mo:critical".into()), "减少回弹")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("mo.critical", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let spring = &mut this.motion.spring;
                            spring.damping = 2.0 * (spring.stiffness * spring.mass).sqrt();
                            let damping = spring.damping;
                            this.say(format!("已调整阻尼 · {damping:.1}"));
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                ),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "位置 {:.3} · 速度 {:+.3} · 目标 {:.1} · 阻尼比 {:.2} · {}",
                spring.position,
                spring.velocity,
                spring.target,
                spring.damping_ratio(),
                if active { "移动中" } else { "已停靠" },
            ),
        ));

        let presets = ui::section(
            palette,
            metrics,
            "运动风格",
            "选择一种风格，再移动滑块，对比速度和回弹幅度。",
        )
        .child(
            RadioGroup::<Self>::new(
                ElementId::Name("showcase:mo:preset".into()),
                PRESET_LABELS.iter().map(|s| s.to_string()).collect(),
                preset,
                &self.bank.get("mo.preset", cx),
            )
            .horizontal(true)
            .reduced_motion(self.reduced)
            .on_select(|this, index, _, cx| {
                this.motion.apply_preset(index);
                let (k, c, m) = PRESETS[index].spring();
                this.say(format!(
                    "{} · 刚度 {k:.0} · 阻尼 {c:.0} · 质量 {m:.2}",
                    PRESET_LABELS[index]
                ));
                cx.notify();
            })
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "刚度 {:.0} · 阻尼 {:.1} · 质量 {:.2} · 减少动效{}",
                spring.stiffness,
                spring.damping,
                spring.mass,
                if reduced { "开" } else { "关" },
            ),
        ));

        let measured = ui::section(
            palette,
            metrics,
            "最近 120 帧的位置",
            "柱子越高，滑块越靠右。最右一列是当前位置。",
        )
        .child(curve);

        ui::column(16.0)
            .w(px(TRACK_W + 2. * metrics.card_padding))
            .child(stage)
            .child(presets)
            .child(measured)
            .into_any_element()
    }
}

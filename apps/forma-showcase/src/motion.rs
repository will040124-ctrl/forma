//! Motion page: a caller-held `Spring` advanced by `MotionClock`, with the
//! measured position/velocity shown next to the controls that produced them.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, MotionClock, MotionPreset, RadioGroup,
    Spring,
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
const PRESET_LABELS: [&str; 5] = ["Precision", "Natural", "Orbital", "Focus", "Release"];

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
        let active = self.motion.clock.tick(
            &mut self.motion.spring,
            window,
            |spring, dt| {
                spring.step(dt);
                !spring.is_settled(0.0005, 0.005)
            },
        );
        self.motion.trail.push(self.motion.spring.position);
        if self.motion.trail.len() > TRAIL {
            self.motion.trail.remove(0);
        }

        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let spring = self.motion.spring;
        let preset = self.motion.preset;
        let reduced = self.reduced;
        let trail = self.motion.trail.clone();

        let track = div()
            .relative()
            .w(px(TRACK_W))
            .h(px(64.0))
            .rounded(px(metrics.control_radius))
            .bg(rgb(palette.surface))
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .top(px(31.0))
                    .h(px(2.0))
                    .bg(rgb(palette.border)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(16.0 + spring.position.clamp(0.0, 1.0) * (TRACK_W - 32.0 - BLOCK)))
                    .top(px(16.0))
                    .w(px(BLOCK))
                    .h(px(BLOCK))
                    .rounded(px(metrics.control_radius))
                    .bg(rgb(palette.accent)),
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
            "MotionClock 推进调用方弹簧",
            "render 每帧 step(dt)，未收敛时请求下一帧；漏掉时钟就会“只改目标、画面不动”",
        )
        .child(track)
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:mo:left".into()), "回到左端")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("mo.left", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let reduced = this.reduced;
                            this.motion.retarget(0.0, reduced);
                            this.say("Spring::retarget(0.0) · 保留当前速度");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:mo:right".into()), "去到右端")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.bank.get("mo.right", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let reduced = this.reduced;
                            this.motion.retarget(1.0, reduced);
                            this.say("Spring::retarget(1.0) · 保留当前速度");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:mo:impulse".into()), "施加冲量")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("mo.impulse", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.motion.spring.velocity += 6.0;
                            this.say("初速度冲量 +6.0 · 观察过冲与回落");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:mo:critical".into()), "临界阻尼")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("mo.critical", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let spring = &mut this.motion.spring;
                            spring.damping = 2.0 * (spring.stiffness * spring.mass).sqrt();
                            let damping = spring.damping;
                            this.say(format!("c = 2√(k·m) = {damping:.1}"));
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                ),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "position {:.3} · velocity {:+.3} · target {:.1} · 阻尼比 {:.2} · {}",
                spring.position,
                spring.velocity,
                spring.target,
                spring.damping_ratio(),
                if active { "解算中" } else { "已收敛" },
            ),
        ));

        let presets = ui::section(
            palette,
            metrics,
            "MotionPreset",
            "刚度 / 阻尼 / 质量决定运动语义，不用缓动曲线伪装物理",
        )
        .child(
            RadioGroup::<Self>::new(
                ElementId::Name("showcase:mo:preset".into()),
                PRESET_LABELS.iter().map(|s| s.to_string()).collect(),
                preset,
                &self.bank.get("mo.preset", cx),
            )
            .horizontal(true)
            .on_select(|this, index, _, cx| {
                this.motion.apply_preset(index);
                let (k, c, m) = PRESETS[index].spring();
                this.say(format!(
                    "{} · k {k:.0} / c {c:.0} / m {m:.2}",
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
                "k {:.0} · c {:.1} · m {:.2} · 减少动效 {}",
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
            "每帧记录一次真实 position，不是预设曲线",
        )
        .child(curve);

        ui::column(16.0)
            .w(px(TRACK_W + 32.0))
            .child(stage)
            .child(presets)
            .child(measured)
            .into_any_element()
    }
}
//! The controls operate on a static test signal in dB. There is no audio clock.
use super::*;
use forma_ui::{
    Button, ButtonVariant, NumberStepper, RangeSlider, RotaryKnob, StereoMeter, control_panel,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sound {
    pub values: [f32; 4],
    pub mode: usize,
    pub muted: bool,
    pub range: [f32; 2],
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            values: [0., 0., -12., -8.],
            mode: 0,
            muted: false,
            range: [24., 142.],
        }
    }
}

impl Sound {
    pub(super) fn meter(self) -> [f32; 2] {
        if self.muted {
            return [-60.; 2];
        }
        let [gain, pan, l, r] = self.values;
        let (l, r) = match self.mode {
            1 => {
                let average = 20. * ((10f32.powf(l / 20.) + 10f32.powf(r / 20.)) / 2.).log10();
                (average, average)
            }
            2 => (r, l),
            _ => (l, r),
        };
        let out = |input: f32, away: f32| {
            let amp = 1. - away.clamp(0., 1.);
            if amp == 0. {
                -60.
            } else {
                (input + gain + 20. * amp.log10()).max(-60.)
            }
        };
        [out(l, pan), out(r, -pan)]
    }
}

pub(super) fn time(seconds: f32) -> String {
    let s = seconds.round() as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn balance_label(value: f32) -> String {
    let pan = (value * 100.).round() as i32;
    match pan.cmp(&0) {
        std::cmp::Ordering::Equal => "居中".to_owned(),
        std::cmp::Ordering::Less => format!("左  {}%", -pan),
        std::cmp::Ordering::Greater => format!("右  {pan}%"),
    }
}

impl Showcase {
    fn dial(&self, i: usize, compact: bool, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let value = self.bench.sound.values[i];
        let (id, name, min, max, step) = [
            ("bench:gain", "输出增益", -24., 12., 0.5),
            ("bench:balance", "声道平衡", -1., 1., 0.01),
            ("bench:left", "左输入", -60., 0., 0.5),
            ("bench:right", "右输入", -60., 0., 0.5),
        ][i];
        let knob = RotaryKnob::<Self>::new(
            id.into(),
            value,
            min,
            max,
            &self.bank.get(id, cx),
            self.bench.drag[i].clone(),
            move |this, v, _, cx| {
                this.bench.sound.values[i] = v;
                cx.notify();
            },
        )
        .label(name)
        .diameter(if compact { 124. } else { 156. })
        .step(step)
        .wheel_step(step)
        .reset_value(Sound::default().values[i])
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let reading = if i == 0 {
            NumberStepper::<Self>::new(
                "bench:gain-step".into(),
                value,
                min,
                max,
                &self.bank.get("bench.step", cx),
                |this, v, _, cx| {
                    this.bench.sound.values[0] = v;
                    cx.notify();
                },
            )
            .label("输出增益微调")
            .step(step)
            .unit("dB")
            .readout_width(if compact { 68. } else { 86. })
            .reduced_motion(self.reduced)
            .into_element(p, m, cx)
            .into_any_element()
        } else {
            let text = if i == 1 {
                balance_label(value)
            } else {
                format!("{value:.1} dB")
            };
            ui::body(p, m, text).into_any_element()
        };
        let dial = ui::column(8.)
            .items_center()
            .flex_1()
            .min_w_0()
            .child(ui::body(p, m, name).font_weight(FontWeight::MEDIUM))
            .child(knob)
            .child(ui::row(0.).justify_center().h(px(40.)).child(reading));
        #[cfg(all(test, windows))]
        let dial = self.bench.hits.store(dial, &[(1, i), (2, i + 4)]);
        dial
    }

    pub(super) fn sound_panel(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let signal = self.bench.sound;
        let reset = Button::new("bench:reset".into(), "复位")
            .variant(ButtonVariant::Ghost)
            .leading_icon(IconSource::builtin(IconKind::Refresh), 15.)
            .focus(&self.bank.get("bench.reset", cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.bench.sound = Sound::default();
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced)
            .aria_label("复位音响面板");
        let mode = Tabs::new(
            "bench:routing".into(),
            vec!["立体声".into(), "单声道".into(), "左右交换".into()],
            signal.mode,
            &self.bank.get("bench.routing", cx),
            |this: &mut Self, mode, _, cx| {
                this.bench.sound.mode = mode;
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .key_size(if compact { 83. } else { 96. }, 38.)
        .reduced_motion(self.reduced)
        .into_element(p, m, cx)
        .aria_label("声道模式");
        let mute = Toggle::<Self>::new(
            "bench:mute".into(),
            signal.muted,
            &self.bank.get("bench.mute", cx),
        )
        .label("静音")
        .on_toggle(|this, muted, _, cx| {
            this.bench.sound.muted = muted;
            cx.notify();
        })
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let top = ui::row(14.)
            .w_full()
            .child(mode)
            .child(div().flex_1())
            .child(ui::body(p, m, "静音"))
            .child(mute)
            .child(div().w(px(8.)))
            .child(reset);
        #[cfg(all(test, windows))]
        let top = self.bench.hits.store(top, &[(0, 8), (3, 9), (5, 10)]);
        let overload = signal.meter().iter().any(|&value| value >= 0.);
        let meter_title = ui::row(10.)
            .justify_between()
            .child(ui::body(p, m, "输出电平").font_weight(FontWeight::MEDIUM))
            .child(
                ui::meta(p, m, if overload { "削波    0 dBFS" } else { "dBFS" })
                    .when(overload, |d| d.text_color(rgb(p.error))),
            );
        let meter = ui::column(12.).child(meter_title).child(
            StereoMeter::new("bench:meter".into(), signal.meter())
                .label("模拟输出")
                .reduced_motion(self.reduced)
                .into_element(p, m),
        );
        let dials = ui::row(0.)
            .w_full()
            .children((0..4).map(|i| self.dial(i, compact, cx)));
        let [start, end] = signal.range;
        let track = RangeSlider::<Self>::new(
            "bench:loop".into(),
            signal.range,
            0.,
            180.,
            [
                &self.bank.get("bench.start", cx),
                &self.bank.get("bench.end", cx),
            ],
            |this, values, _, cx| {
                this.bench.sound.range = values;
                cx.notify();
            },
        )
        .labels("循环起点（秒）", "循环终点（秒）")
        .step(1.)
        .minimum_gap(1.)
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let ab = ui::column(8.)
            .child(
                ui::row(18.)
                    .w_full()
                    .child(ui::body(p, m, "循环区间").font_weight(FontWeight::MEDIUM))
                    .child(ui::meta(p, m, format!("时长  {}", time(end - start))))
                    .child(div().flex_1())
                    .child(ui::body(
                        p,
                        m,
                        format!("A   {}       B   {}", time(start), time(end)),
                    )),
            )
            .child(track);
        #[cfg(all(test, windows))]
        let ab = self.bench.hits.store(ab, &[(1, 11)]);
        let panel = ui::column(if compact { 18. } else { 36. })
            .relative()
            .w_full()
            .flex_none()
            .px(px(if compact { 28. } else { 44. }))
            .py(px(if compact { 18. } else { 36. }))
            .child(control_panel(p, 22.))
            .child(top)
            .child(meter)
            .child(dials)
            .child(ab);
        ui::column(if compact { 12. } else { 20. })
            .w_full()
            .child(panel)
            .child(
                ui::row(14.)
                    .px(px(6.))
                    .justify_between()
                    .child(ui::meta(p, m, "上下拖动旋钮，按住 Shift 微调，双击复位。"))
                    .child(ui::meta(p, m, "模拟电平，不连接音频设备")),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_gain_pan_and_routing_drive_both_meters() {
        let mut sound = Sound::default();
        assert_eq!(sound.meter(), [-12., -8.]);
        sound.values[0] = 2.;
        sound.mode = 2;
        assert_eq!(sound.meter(), [-6., -10.]);
        sound.values[1] = -1.;
        assert_eq!(sound.meter(), [-6., -60.]);
        sound.values[1] = 0.;
        sound.mode = 1;
        let [l, r] = sound.meter();
        assert_eq!(l, r);
        assert!((l + 7.772).abs() < 0.01);
        sound.muted = true;
        assert_eq!(sound.meter(), [-60.; 2]);
    }

    #[test]
    fn readouts_do_not_show_negative_zero_or_bad_minutes() {
        assert_eq!(balance_label(-0.00001), "居中");
        assert_eq!(balance_label(0.29), "右  29%");
        assert_eq!(time(59.98), "01:00");
        assert_eq!(time(180.), "03:00");
    }
}

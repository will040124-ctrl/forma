//! A silent transport. Changes are scoped to this page; no player backend is loaded.
use super::*;
use forma_ui::{
    Button, ButtonVariant, Chip, ChipGroup, ChipSelection, FeatureTile, KeyMatrix, MediaScrubber,
    MotionPreset, MotionValue, ScrubInspector, StepperPreviewRow, TactileSlider, Timeline, Tooltip,
    TooltipState, control_panel,
};
use gpui::{KeyDownEvent, Toggled};
use std::time::Instant;

const TRACKS: [(&str, f32); 3] = [("浮影", 180.), ("静水", 216.), ("松间", 150.)];
const PRESETS: [&str; 6] = ["原声", "人声", "现场", "弦乐", "低频", "夜间"];
const DETAILS: [&str; 3] = ["曲序", "总时长", "剩余时间"];
const RATES: [f32; 5] = [0.5, 0.75, 1., 1.25, 1.5];

pub(super) struct Transport {
    pub playing: bool,
    pub song: usize,
    pub seconds: f32,
    last: Option<Instant>,
    preset: usize,
    details: [bool; 3],
    favourites: [bool; 3],
    repeat: bool,
    pub rate: usize,
    preview: Rc<Cell<Option<f32>>>,
    drag: Rc<Cell<bool>>,
    tip: TooltipState,
    tip_hover: bool,
    tip_time: Option<Instant>,
    inspector: ScrubInspector,
    pub(super) volume: f32,
    audible_level: f32,
    level_drag: Rc<Cell<bool>>,
    mute: MotionValue,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            playing: false,
            song: 0,
            seconds: 42.,
            last: None,
            preset: 2,
            details: [true, true, false],
            favourites: [false; 3],
            repeat: false,
            rate: 2,
            preview: Rc::default(),
            drag: Rc::default(),
            tip: TooltipState::new(),
            tip_hover: false,
            tip_time: None,
            inspector: ScrubInspector::default(),
            volume: 0.68,
            audible_level: 0.68,
            level_drag: Rc::default(),
            mute: MotionValue::new(0., MotionPreset::Snappy).with_bounded_spring(),
        }
    }
}

impl Transport {
    pub fn leave(&mut self) {
        self.playing = false;
        self.last = None;
        self.tip_time = None;
        self.tip_hover = false;
        self.tip = TooltipState::new();
        self.preview.set(None);
        self.drag.set(false);
        self.level_drag.set(false);
        self.mute.jump_to(if self.volume > 0. { 0. } else { 1. });
        self.inspector.clear();
    }

    fn set_volume(&mut self, level: f32) {
        self.volume = level.clamp(0., 1.);
        if self.volume > 0. {
            self.audible_level = self.volume;
        }
    }

    fn skip(&mut self, step: isize) {
        self.song = forma_ui::step_index(self.song, TRACKS.len(), step);
        self.seconds = 0.;
        self.preview.set(None);
        self.last = None;
        self.inspector.clear();
    }

    fn tick(&mut self, now: Instant) {
        if !self.playing || self.drag.get() || self.preview.get().is_some() {
            self.last = None;
            return;
        }
        if let Some(last) = self.last.replace(now) {
            let duration = TRACKS[self.song].1;
            self.seconds += now.saturating_duration_since(last).as_secs_f32() * RATES[self.rate];
            if self.seconds >= duration {
                if self.repeat {
                    self.seconds %= duration;
                } else {
                    self.playing = false;
                    self.seconds = duration;
                    self.last = None;
                }
            }
        }
    }

    fn choose(&mut self, step: isize) {
        self.rate = forma_ui::step_index(self.rate, RATES.len(), step);
    }
}

impl Showcase {
    fn transport_keys(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let model = &self.bench.transport;
        let mut keys = ui::row(14.).justify_center();
        for (i, (label, icon)) in [
            ("上一首", IconKind::Prev),
            if model.playing {
                ("暂停", IconKind::Pause)
            } else {
                ("播放", IconKind::Play)
            },
            ("下一首", IconKind::Next),
        ]
        .into_iter()
        .enumerate()
        {
            let button = Button::new(ElementId::named_usize("bench:playback", i), label)
                .variant(if i == 1 {
                    ButtonVariant::Elevated
                } else {
                    ButtonVariant::Ghost
                })
                .with_icon(IconSource::builtin(icon), if i == 1 { 21. } else { 18. })
                .square(true)
                .focus(&self.bank.get(format!("bench.play.{i}"), cx))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let t = &mut s.bench.transport;
                    if i == 1 {
                        if t.seconds >= TRACKS[t.song].1 {
                            t.seconds = 0.;
                        }
                        t.playing = !t.playing;
                        t.last = None;
                    } else {
                        t.skip(i as isize - 1);
                    }
                    cx.notify();
                }));
            let button = if i == 1 {
                button.ceramic_size(48., 48.)
            } else {
                button
            };
            let button = button.into_animated_element(p, m, self.reduced);
            if i == 1 {
                let trigger = button.on_hover(cx.listener(|s, hover: &bool, _, cx| {
                    s.bench.transport.tip_hover = *hover;
                    cx.notify();
                }));
                keys = keys.child(
                    Tooltip::keycap("Space", label, "仅在此页模拟时间")
                        .offset(53.)
                        .progress(model.tip.progress())
                        .into_element(trigger, p, m),
                );
            } else {
                keys = keys.child(button);
            }
        }
        keys
    }

    fn volume_controls(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let t = &self.bench.transport;
        let silent = t.volume <= 0.;
        let speaker = Button::new(
            "bench:speaker".into(),
            if silent { "取消静音" } else { "静音" },
        )
        .variant(ButtonVariant::Ghost)
        .selected(silent)
        .square(true)
        .with_icon(
            IconSource::Volume {
                level: t.audible_level,
                mute: t.mute.value(),
            },
            18.,
        )
        .focus(&self.bank.get("bench.speaker", cx))
        .on_click(cx.listener(|s, _, _, cx| {
            let t = &mut s.bench.transport;
            t.set_volume(if t.volume <= 0. { t.audible_level } else { 0. });
            cx.notify();
        }))
        .into_animated_element(p, m, self.reduced);
        let fader = TactileSlider::<Self>::new(
            "bench:level".into(),
            t.volume,
            0.,
            1.,
            &self.bank.get("bench.level", cx),
            t.level_drag.clone(),
            |s, value, _, cx| {
                s.bench.transport.set_volume(value);
                cx.notify();
            },
        )
        .step(0.01)
        .wheel_step(0.02)
        .volume_fader()
        .label("试听音量")
        .fill(true)
        .trailing_value(format!("{:.0}%", t.volume * 100.))
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        ui::row(8.)
            .w_full()
            .child(speaker)
            .child(div().flex_1().min_w_0().child(fader))
    }

    fn transport_preset(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let active = self.bench.transport.preset;
        let mut keys = KeyMatrix::new(3, 39.).reduced_motion(self.reduced);
        for (i, name) in PRESETS.into_iter().enumerate() {
            let hit = div()
                .id(ElementId::named_usize("bench:preset", i))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if active == i {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .track_focus(
                    &self
                        .bank
                        .get(format!("bench.preset.{i}"), cx)
                        .tab_stop(active == i),
                )
                .tab_index(if active == i { 0 } else { -1 })
                .on_click(cx.listener(move |this, _, w, cx| this.preset_click(i, w, cx)))
                .on_key_down(cx.listener(move |this, e: &KeyDownEvent, w, cx| {
                    let k = &e.keystroke;
                    if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
                        return;
                    }
                    let to = match k.key.as_str() {
                        "left" => forma_ui::step_index(i, PRESETS.len(), -1),
                        "right" => forma_ui::step_index(i, PRESETS.len(), 1),
                        "up" | "down" => (i + 3) % PRESETS.len(),
                        "home" => 0,
                        "end" => PRESETS.len() - 1,
                        _ => return,
                    };
                    this.preset_click(to, w, cx);
                    cx.stop_propagation();
                }));
            keys = keys.key(hit, active == i, name);
        }
        ui::column(16.)
            .flex_1()
            .min_w_0()
            .child(ui::body(p, ControlMetrics::DEFAULT, "预设选择").font_weight(FontWeight::MEDIUM))
            .child(
                div()
                    .id("bench:presets")
                    .role(Role::RadioGroup)
                    .aria_label("预设选择")
                    .child(keys.into_element(p)),
            )
            .child(self.volume_controls(cx))
    }

    fn preset_click(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.bench.transport.preset = i;
        self.bank.get(format!("bench.preset.{i}"), cx).focus(w, cx);
        cx.notify();
    }

    pub(super) fn transport_panel(
        &mut self,
        w: &mut Window,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let now = Instant::now();
        let t = &mut self.bench.transport;
        t.tick(now);
        t.tip.set_reduced_motion(self.reduced || cx.reduce_motion());
        let show = t.tip_hover
            || (self.bank.get("bench.play.1", cx).is_focused(w) && w.last_input_was_keyboard());
        t.tip.request(show);
        let dt = t.tip_time.map_or(1. / 60., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        t.mute.set_reduced(self.reduced || cx.reduce_motion());
        t.mute.retarget(if t.volume > 0. { 0. } else { 1. });
        let animating = t.tip.tick(dt) | t.mute.step(dt);
        t.tip_time = animating.then_some(now);
        if animating || (t.playing && t.last.is_some()) {
            w.request_animation_frame();
        }
        let (name, duration) = TRACKS[t.song];
        let seconds = t.preview.get().unwrap_or(t.seconds);
        let mut info = Vec::new();
        if t.details[0] {
            info.push(format!("{:02} / {:02}", t.song + 1, TRACKS.len()));
        }
        if t.details[1] {
            info.push(audio::time(duration));
        }
        if t.details[2] {
            info.push(format!("剩余 {}", audio::time(duration - seconds)));
        }
        let identity = ui::column(4.)
            .w(px(if compact { 182. } else { 240. }))
            .child(ui::heading(p, name).font_weight(FontWeight::MEDIUM))
            .child(ui::meta(p, m, info.join("     ")).h(px(18.)));
        let mut features = ui::row(6.).w(px(if compact { 162. } else { 226. }));
        for (i, (text, active, kind)) in [
            (
                "收藏",
                t.favourites[t.song],
                if t.favourites[t.song] {
                    IconKind::HeartFilled
                } else {
                    IconKind::Heart
                },
            ),
            ("单曲循环", t.repeat, IconKind::RepeatOne),
        ]
        .into_iter()
        .enumerate()
        {
            features = features.child(
                FeatureTile::new(
                    ElementId::named_usize("bench:feature", i),
                    text,
                    IconSource::builtin(kind),
                )
                .active(active)
                .on_click(cx.listener(move |s, _, _, cx| {
                    let t = &mut s.bench.transport;
                    if i == 0 {
                        t.favourites[t.song] ^= true;
                    } else {
                        t.repeat ^= true;
                    }
                    cx.notify();
                }))
                .into_animated_element(p, m, self.reduced),
            );
        }

        let scrub = MediaScrubber::<Self>::new(
            "bench:seek".into(),
            duration,
            t.seconds,
            &self.bank.get("bench.seek", cx),
            t.preview.clone(),
            |s, at, _, cx| {
                s.bench.transport.seconds = at;
                cx.notify();
            },
        )
        .inspect(t.inspector.clone(), None)
        .tactile(self.reduced)
        .into_element(p, cx);
        let ruler = Timeline::<Self>::new(
            "bench:ruler".into(),
            duration,
            seconds,
            &self.bank.get("bench.ruler", cx),
            t.drag.clone(),
            |s, at, _, cx| {
                s.bench.transport.seconds = at;
                cx.notify();
            },
        )
        .width(if compact { 420. } else { 540. })
        .marks(31)
        .step(1.)
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let rate = StepperPreviewRow::new(
            "bench:rate".into(),
            "播放速度",
            format!("{} ×", RATES[t.rate]),
        )
        .steps(
            cx.listener(|s, _, _, cx| {
                s.bench.transport.choose(-1);
                cx.notify();
            }),
            cx.listener(|s, _, _, cx| {
                s.bench.transport.choose(1);
                cx.notify();
            }),
        )
        .reduced_motion(self.reduced)
        .into_element(p, m);
        let options = DETAILS
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                Chip::new(
                    name,
                    t.details[i],
                    cx.listener(move |s, _, _, cx| {
                        s.bench.transport.details[i] ^= true;
                        cx.notify();
                    }),
                )
            })
            .collect();
        let chips = ChipGroup::new("bench:options".into(), "曲目信息", options)
            .selection(ChipSelection::Multiple)
            .into_animated_element(p, m, self.reduced);
        let options = ui::column(18.)
            .flex_1()
            .min_w_0()
            .child(ui::body(p, m, "曲目信息").font_weight(FontWeight::MEDIUM))
            .child(chips)
            .child(rate);
        let top = ui::row(12.)
            .w_full()
            .justify_between()
            .child(identity)
            .child(self.transport_keys(cx))
            .child(features);
        let progress = ui::row(16.)
            .w_full()
            .child(
                ui::body(p, m, audio::time(seconds))
                    .w(px(46.))
                    .font_family("Consolas"),
            )
            .child(div().flex_1().min_w_0().child(scrub))
            .child(ui::body(p, m, audio::time(duration)).font_family("Consolas"));
        let transport = ui::column(20.)
            .relative()
            .w_full()
            .px(px(if compact { 24. } else { 40. }))
            .pt(px(58.))
            .pb(px(28.))
            .child(control_panel(p, 22.))
            .child(top)
            .child(progress)
            .child(
                ui::row(20.)
                    .justify_between()
                    .child(
                        ui::column(4.)
                            .child(ui::body(p, m, "时间标尺"))
                            .child(ui::meta(p, m, "方向键每次移动一秒")),
                    )
                    .child(ruler),
            );
        let selection = ui::row(if compact { 24. } else { 54. })
            .relative()
            .items_start()
            .px(px(if compact { 24. } else { 40. }))
            .py(px(32.))
            .child(control_panel(p, 22.))
            .child(self.transport_preset(cx))
            .child(options);
        ui::column(24.)
            .w_full()
            .child(transport)
            .child(selection)
            .child(
                ui::meta(
                    p,
                    m,
                    "本页静音演示，音量只在本页生效。拖动进度条时向上移出轨道可微调，松开后确认。",
                )
                .px(px(6.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn stepping_previewing_and_leaving_do_not_create_a_second_clock() {
        let mut t = Transport {
            playing: true,
            ..Default::default()
        };
        let now = Instant::now();
        t.tick(now);
        t.choose(1);
        t.tick(now + Duration::from_secs(2));
        assert_eq!(t.seconds, 44.5);
        t.preview.set(Some(33.));
        t.tick(now + Duration::from_secs(60));
        t.preview.set(None);
        t.tick(now + Duration::from_secs(75));
        assert_eq!(t.seconds, 44.5);
        t.skip(-1);
        assert_eq!((t.song, t.seconds), (2, 0.));
        t.leave();
        assert!(!t.playing && t.last.is_none());
    }
}

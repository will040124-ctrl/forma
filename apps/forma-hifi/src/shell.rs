//! Shell: elastic top navigation, persistent mini transport, status line.

use forma_ui::{Button, ButtonVariant, ElasticBar, ElasticBarItem, Image, Slider};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, AnyElement, Context,
    ElementId, Window,
};

use crate::state::{AppState, Page};
use crate::visual::{clock, cover_image};

impl AppState {
    /// Slow drifting pastel sheen over the pure-white base. Static when reduced
    /// motion is on; absent in the dark theme.
    pub fn render_flow(&self) -> AnyElement {
        if !self.theme_light {
            return div().into_any_element();
        }
        let t = self.flow_t;
        let a1 = 20.0 + 18.0 * (t * 0.11).sin();
        let a2 = 140.0 + 24.0 * (t * 0.07 + 2.0).sin();
        let a3 = 260.0 + 16.0 * (t * 0.05 + 4.0).sin();
        div()
            .absolute()
            .inset_0()
            .child(
                div().absolute().inset_0().bg(linear_gradient(
                    a1,
                    linear_color_stop(rgba(0x6f8cff18), 0.0),
                    linear_color_stop(rgba(0x6f8cff00), 0.65),
                )),
            )
            .child(
                div().absolute().inset_0().bg(linear_gradient(
                    a2,
                    linear_color_stop(rgba(0xb06fff14), 0.1),
                    linear_color_stop(rgba(0xb06fff00), 0.75),
                )),
            )
            .child(
                div().absolute().inset_0().bg(linear_gradient(
                    a3,
                    linear_color_stop(rgba(0xff8a5c12), 0.2),
                    linear_color_stop(rgba(0xff8a5c00), 0.85),
                )),
            )
            .into_any_element()
    }

    pub fn current_track(&self) -> Option<&forma_library::Track> {
        self.selected.and_then(|i| self.tracks.get(i))
    }

    pub fn render_top(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let nav_focus = self.focus.get("hifi.nav", cx);
        let active = match self.page {
            Page::Home => 0,
            Page::Library => 1,
            Page::Stage => 2,
        };
        let nav = ElasticBar::<Self>::new(
            ElementId::Name("hifi:nav".into()),
            vec![
                ElasticBarItem::new("首页", 64.0, 120.0, 1.0),
                ElasticBarItem::new("音乐库", 76.0, 132.0, 1.0),
                ElasticBarItem::new("正在播放", 88.0, 148.0, 1.0),
            ],
            Some(active),
            320.0,
            &nav_focus,
        )
        .on_press(|this, idx, _window, cx| {
            if let Some(i) = idx {
                let p = match i {
                    0 => Page::Home,
                    1 => Page::Library,
                    _ => Page::Stage,
                };
                this.go(p, cx);
            }
        })
        .morph(self.nav_morph.clone())
        .into_element(palette, metrics, cx);

        let out_focus = self.focus.get("hifi.out", cx);
        let mode_label = match self.snap.mode {
            forma_audio::OutputMode::Exclusive => "WASAPI 独占",
            forma_audio::OutputMode::Shared => "WASAPI 共享",
        };
        let out_btn = Button::new(
            ElementId::Name("hifi:out".into()),
            format!("{} · {} kHz", mode_label, self.snap.spec.sample_rate / 1000),
        )
        .variant(ButtonVariant::Ghost)
        .focus(&out_focus)
        .on_click(cx.listener(|this, _, _, cx| {
            let trigger = this.focus.get("hifi.out", cx);
            this.overlay.update(cx, |o, cx| o.open(&trigger, cx));
            cx.notify();
        }))
        .into_element(palette, metrics);

        let theme_btn = Button::new(
            ElementId::Name("hifi:theme".into()),
            if self.theme_light { "深色" } else { "浅色" },
        )
        .variant(ButtonVariant::Ghost)
        .on_click(cx.listener(|this, _, _, cx| {
            this.theme_light = !this.theme_light;
            let p = this.palette();
            this.search_input.update(cx, |i, cx| i.set_palette(p, cx));
            this.hero_title.update(cx, |t, cx| t.set_palette(p, cx));
            cx.notify();
        }))
        .into_element(palette, metrics);

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .h(px(56.0))
            .px(px(24.0))
            .border_b_1()
            .border_color(rgb(palette.border))
            .child(
                div()
                    .text_size(px(metrics.title_size))
                    .text_color(rgb(palette.text))
                    .child("FORMA HiFi"),
            )
            .child(nav)
            .child(div().flex_1())
            .child(self.search_input.clone())
            .child(out_btn)
            .child(
                Button::new(
                    ElementId::Name("hifi:mat".into()),
                    format!("材质 · {}", self.material.name_zh()),
                )
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|this, _, _, cx| this.cycle_material(cx)))
                .into_element(palette, metrics),
            )
            .child(theme_btn)
            .into_any_element()
    }

    pub fn render_mini(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let track = self.current_track();
        let title = track.map(|t| t.title.clone()).unwrap_or_else(|| "未选择曲目".into());
        let artist = track
            .map(|t| format!("{} · {}", t.artist, t.album))
            .unwrap_or_else(|| "从音乐库选一首开始".into());
        let cover = track.and_then(|t| t.cover.as_ref()).map(cover_image);
        let duration = self.snap.duration.max(1.0);
        let position = self.snap.position.min(duration);
        let playing = self.snap.playing;
        let volume = self.snap.volume;

        let play_focus = self.focus.get("hifi.mini.play", cx);
        let prev_focus = self.focus.get("hifi.mini.prev", cx);
        let next_focus = self.focus.get("hifi.mini.next", cx);
        let seek_focus = self.focus.get("hifi.mini.seek", cx);
        let vol_focus = self.focus.get("hifi.mini.vol", cx);

        let step_track = |this: &mut Self, delta: i64, cx: &mut Context<Self>| {
            let len = this.tracks.len();
            if len == 0 {
                return;
            }
            let cur = this.selected.unwrap_or(0) as i64;
            let next = (cur + delta).rem_euclid(len as i64) as usize;
            this.play_index(next, cx);
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .h(px(76.0))
            .px(px(24.0))
            .border_t_1()
            .border_color(rgb(palette.border))
            .bg(rgba(0xfafafacc))
            .child(match cover {
                Some(img) => div()
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(metrics.control_radius))
                    .overflow_hidden()
                    .child(Image::new(img, 48.0, 48.0).into_element())
                    .into_any_element(),
                None => div()
                    .w(px(48.0))
                    .h(px(48.0))
                    .rounded(px(metrics.control_radius))
                    .bg(rgb(palette.surface_pressed))
                    .into_any_element(),
            })
            .child(
                div()
                    .w(px(220.0))
                    .flex_none()
                    .child(div().text_size(px(metrics.body_size)).text_color(rgb(palette.text)).child(title))
                    .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(artist)),
            )
            .child(
                Button::new(ElementId::Name("hifi:mini.prev".into()), "⏮")
                    .variant(ButtonVariant::Secondary)
                    .focus(&prev_focus)
                    .on_click(cx.listener(move |this, _, _, cx| step_track(this, -1, cx)))
                    .into_element(palette, metrics),
            )
            .child(
                Button::new(
                    ElementId::Name("hifi:mini.play".into()),
                    if playing { "暂停" } else { "播放" },
                )
                .variant(ButtonVariant::Primary)
                .focus(&play_focus)
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.snap.playing {
                        this.engine.command(forma_audio::Command::Pause);
                    } else if this.selected.is_some() {
                        this.engine.command(forma_audio::Command::Resume);
                    } else if !this.tracks.is_empty() {
                        this.play_index(0, cx);
                    }
                    cx.notify();
                }))
                .into_element(palette, metrics),
            )
            .child(
                Button::new(ElementId::Name("hifi:mini.next".into()), "⏭")
                    .variant(ButtonVariant::Secondary)
                    .focus(&next_focus)
                    .on_click(cx.listener(move |this, _, _, cx| step_track(this, 1, cx)))
                    .into_element(palette, metrics),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(clock(position)))
                    .child(
                        Slider::<Self>::new(
                            ElementId::Name("hifi:mini.seek".into()),
                            position as f32,
                            0.0,
                            duration as f32,
                            &seek_focus,
                            self.progress_drag.clone(),
                            |this, value, _window, cx| {
                                this.playhead.jump_to(value);
                                this.engine.command(forma_audio::Command::Seek(value as f64));
                                cx.notify();
                            },
                        )
                        .step(1.0)
                        .into_element(palette, metrics, cx),
                    )
                    .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(clock(duration))),
            )
            .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child("音量"))
            .child(
                Slider::<Self>::new(
                    ElementId::Name("hifi:mini.vol".into()),
                    volume,
                    0.0,
                    1.0,
                    &vol_focus,
                    self.volume_drag.clone(),
                    |this, value, _window, cx| {
                        this.engine.command(forma_audio::Command::Volume(value));
                        cx.notify();
                    },
                )
                .width(110.0)
                .step(0.05)
                .into_element(palette, metrics, cx),
            )
            .child(
                Button::new(ElementId::Name("hifi:mini.open".into()), "展开")
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.go(Page::Stage, cx);
                    }))
                    .into_element(palette, metrics),
            )
            .into_any_element()
    }

    pub fn render_status(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        div()
            .flex()
            .flex_row()
            .gap(px(16.0))
            .h(px(28.0))
            .items_center()
            .px(px(24.0))
            .border_t_1()
            .border_color(rgb(palette.border))
            .bg(rgb(palette.surface))
            .text_size(px(metrics.meta_size))
            .text_color(rgb(palette.text_muted))
            .child(format!("库 {}", self.library_dir.display()))
            .child(format!("缓冲 {:.2} s", self.snap.buffered))
            .child(format!("欠载 {}", self.snap.underruns))
            .child(div().flex_1())
            .child(format!("{} 首 · 频谱 {} 段", self.tracks.len(), crate::visual::BANDS))
            .into_any_element()
    }
}
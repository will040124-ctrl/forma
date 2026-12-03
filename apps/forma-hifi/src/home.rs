//! Home: continue-playing hero, library overview, embedded album spatial canvas.

use forma_ui::{Button, ButtonVariant, Image};
use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, Context, ElementId, Window};

use crate::state::{AppState, Page};
use crate::visual::{clock, cover_image};

impl AppState {
    pub fn render_home(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let track = self.current_track();
        let title = track.map(|t| t.title.clone()).unwrap_or_else(|| "还没有播放记录".into());
        let artist = track
            .map(|t| format!("{} · {}", t.artist, t.album))
            .unwrap_or_else(|| "扫描完成后从专辑空间或音乐库开始".into());
        let cover = track.and_then(|t| t.cover.as_ref()).map(cover_image);
        let play_focus = self.focus.get("hifi.home.play", cx);
        let restart_focus = self.focus.get("hifi.home.restart", cx);
        let lib_focus = self.focus.get("hifi.home.lib", cx);

        let lossless = self.tracks.iter().filter(|t| t.lossless).count();
        let hires = self.tracks.iter().filter(|t| t.spec.bit_depth >= 24).count();
        let albums = crate::spatial_page::album_groups(&self.tracks).len();
        let total: f64 = self.tracks.iter().map(|t| t.duration).sum();
        let max_spec = self
            .tracks
            .iter()
            .map(|t| (t.spec.sample_rate, t.spec.bit_depth))
            .max()
            .unwrap_or((0, 0));

        let hero = div()
            .flex()
            .flex_row()
            .gap(px(20.0))
            .p(px(20.0))
            .items_center()
            .rounded(px(metrics.card_radius))
            .bg(rgba(0xffffffd9))
            .border_1()
            .border_color(rgb(palette.border))
            .child(match cover {
                Some(img) => div()
                    .w(px(168.0))
                    .h(px(168.0))
                    .flex_none()
                    .rounded(px(metrics.card_radius))
                    .overflow_hidden()
                    .child(Image::new(img, 168.0, 168.0).into_element())
                    .into_any_element(),
                None => div()
                    .w(px(168.0))
                    .h(px(168.0))
                    .flex_none()
                    .rounded(px(metrics.card_radius))
                    .bg(rgb(palette.surface_pressed))
                    .into_any_element(),
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(metrics.meta_size))
                            .text_color(rgb(palette.text_muted))
                            .child(format!(
                                "继续播放 · 上次听到 {} / {}",
                                clock(self.snap.position),
                                clock(self.snap.duration)
                            )),
                    )
                    .child(
                        div()
                            .text_size(px(30.0))
                            .text_color(rgb(palette.text))
                            .child(self.hero_title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(metrics.title_size))
                            .text_color(rgb(palette.text_muted))
                            .child(artist),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .mt(px(12.0))
                            .child(
                                Button::new(
                                    ElementId::Name("hifi:home.play".into()),
                                    if self.snap.playing { "暂停" } else { "继续播放" },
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
                                Button::new(ElementId::Name("hifi:home.restart".into()), "从头开始")
                                    .variant(ButtonVariant::Secondary)
                                    .focus(&restart_focus)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.engine.command(forma_audio::Command::Seek(0.0));
                                        cx.notify();
                                    }))
                                    .into_element(palette, metrics),
                            )
                            .child(
                                Button::new(ElementId::Name("hifi:home.lib".into()), "浏览音乐库")
                                    .variant(ButtonVariant::Ghost)
                                    .focus(&lib_focus)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.go(Page::Library, cx);
                                    }))
                                    .into_element(palette, metrics),
                            ),
                    ),
            );

        let stat_row = |k: &str, v: String| {
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .child(div().w(px(64.0)).text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(k.to_string()))
                .child(div().text_size(px(metrics.body_size)).text_color(rgb(palette.text)).child(v))
                .into_any_element()
        };
        let stats = div()
            .w(px(280.0))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(16.0))
            .rounded(px(metrics.card_radius))
            .bg(rgba(0xffffffd9))
            .border_1()
            .border_color(rgb(palette.border))
            .child(div().text_size(px(metrics.title_size)).text_color(rgb(palette.text)).child("音乐库概览"))
            .child(stat_row("曲目", self.tracks.len().to_string()))
            .child(stat_row("专辑", albums.to_string()))
            .child(stat_row("无损", format!("{} / {}", lossless, self.tracks.len())))
            .child(stat_row("24 bit", hires.to_string()))
            .child(stat_row("最高规格", format!("{} kHz / {} bit", max_spec.0 / 1000, max_spec.1)))
            .child(stat_row("总时长", clock(total)));

        let space: AnyElement = match &self.space {
            Some(stage) => div().flex_1().min_h(px(240.0)).child(stage.clone()).into_any_element(),
            None => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .rounded(px(metrics.card_radius))
                .bg(rgb(palette.surface))
                .child(div().text_size(px(metrics.body_size)).text_color(rgb(palette.text_muted)).child("正在扫描音乐库…"))
                .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(format!("目录 {}", self.library_dir.display())))
                .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .p(px(20.0))
            .flex_1()
            .min_h_0()
            .child(div().flex().flex_row().gap(px(16.0)).child(hero).child(stats))
            .child(space)
            .into_any_element()
    }
}
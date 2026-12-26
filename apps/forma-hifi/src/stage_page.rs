//! Now-playing stage: cover, spec readout, signal chain, spectrum, transport,
//! queue. Lyrics view is added by `lyrics_page` (Task 7).

use forma_audio::Snapshot;
use forma_ui::{Button, ButtonVariant, ControlMetrics, ControlPalette, Image, ListControl, ListItem, Slider};
use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, Context, ElementId, Window};

use crate::state::AppState;
use crate::visual::{clock, cover_image, Spectrum};

pub fn chain_text(snap: &Snapshot) -> String {
    if snap.bit_perfect {
        format!(
            "符合直通条件 · {} 解码 → 环形缓冲 {:.2} s → WASAPI 独占 {} kHz / {} bit",
            snap.spec.codec,
            snap.buffered,
            snap.output_rate / 1000,
            snap.output_bits
        )
    } else if snap.mode == forma_audio::OutputMode::Exclusive {
        let why = if snap.volume < 0.999 {
            "数字音量"
        } else if snap.output_bits < snap.spec.bit_depth {
            "位深受限"
        } else {
            "未直通"
        };
        format!(
            "WASAPI 独占（{}）· {} → {} kHz / {} bit",
            why,
            snap.spec.codec,
            snap.output_rate / 1000,
            snap.output_bits
        )
    } else {
        let how = if snap.resampled { "应用重采样" } else { "系统混音" };
        format!(
            "WASAPI 共享（{}，非 bit-perfect）· {} → {} kHz",
            how,
            snap.spec.sample_rate / 1000,
            snap.output_rate / 1000
        )
    }
}

impl AppState {
    pub fn render_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let track = self.current_track();
        let title = track.map(|t| t.title.clone()).unwrap_or_else(|| "未选择曲目".into());
        let artist = track
            .map(|t| format!("{} · {}", t.artist, t.album))
            .unwrap_or_else(|| "从音乐库选一首开始".into());
        let cover = track.and_then(|t| t.cover.as_ref()).map(cover_image);
        let snap = self.snap.clone();
        let duration = snap.duration.max(1.0);
        let position = snap.position.min(duration);

        let spec_cell = |k: &str, v: String| {
            div()
                .flex_1()
                .px(px(12.0))
                .py(px(8.0))
                .border_r_1()
                .border_color(rgb(palette.border))
                .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(k.to_string()))
                .child(div().text_size(px(metrics.title_size)).text_color(rgb(palette.text)).child(v))
                .into_any_element()
        };
        let bitrate = if snap.duration > 0.0 {
            format!("{}k", (snap.spec.sample_rate as u64 * snap.spec.bit_depth as u64 * snap.spec.channels as u64 / 1000))
        } else {
            "—".into()
        };
        let specs = div()
            .flex()
            .flex_row()
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgb(palette.border))
            .overflow_hidden()
            .child(spec_cell("格式", snap.spec.codec.clone()))
            .child(spec_cell("采样率", format!("{} kHz", snap.spec.sample_rate / 1000)))
            .child(spec_cell("位深", format!("{} bit", snap.spec.bit_depth)))
            .child(spec_cell("声道", snap.spec.channels.to_string()))
            .child(spec_cell("码率", bitrate));

        let play_focus = self.focus.get("hifi.stage.play", cx);
        let prev_focus = self.focus.get("hifi.stage.prev", cx);
        let next_focus = self.focus.get("hifi.stage.next", cx);
        let seek_focus = self.focus.get("hifi.stage.seek", cx);
        let vol_focus = self.focus.get("hifi.stage.vol", cx);
        let queue_focus = self.focus.get("hifi.stage.queue", cx);

        let spectrum = Spectrum::new((self.vw - 420.0).max(320.0), 120.0)
            .colors(
                palette.text_muted << 8 | 0xff,
                palette.text << 8 | 0xff,
                palette.border << 8 | 0xff,
            )
            .data(self.bands.clone(), self.peaks.values().to_vec(), snap.playing);

        let queue_items: Vec<ListItem> = self
            .tracks
            .iter()
            .map(|t| ListItem::new(t.title.clone()).secondary(t.artist.clone()).trailing(clock(t.duration)))
            .collect();
        let viewport = (self.vh - 200.0).max(200.0);
        let rows = forma_ui::VirtualList::new(queue_items.len(), 40., 4.);
        let model = window.use_keyed_state("hifi:stage.queue.scroll", cx, |_, _| {
            forma_ui::ScrollModel::new(viewport, rows.total_extent())
        });
        let scroll = model.update(cx, |s, _| {
            s.set_viewport(viewport);
            s.set_content(rows.total_extent());
            *s
        });
        let wheel = model.clone();
        let keys = model.clone();
        let queue = ListControl::<Self>::new(
            ElementId::Name("hifi:stage.queue".into()),
            queue_items,
            scroll,
            &queue_focus,
            move |_, delta, _, cx| wheel.update(cx, |s, cx| {
                let before = s.offset;
                s.scroll_by(delta);
                if s.offset != before { cx.notify(); }
            }),
            |this, row, _window, cx| this.play_index(row, cx),
            move |_, event, _, cx| keys.update(cx, |s, cx| {
                let before = s.offset;
                match event.keystroke.key.as_str() {
                    "up" => s.scroll_by(-rows.offset_for(1)),
                    "down" => s.scroll_by(rows.offset_for(1)),
                    "home" => s.scroll_to(0.),
                    "end" => s.scroll_to(s.max_offset()),
                    _ => return,
                }
                if s.offset != before { cx.notify(); }
            }),
            move |_, ratio, _, cx| model.update(cx, |s, cx| {
                let before = s.offset;
                s.scroll_to(ratio * s.max_offset());
                if s.offset != before { cx.notify(); }
            }),
        )
        .selected(self.selected)
        .reduced_motion(self.reduced)
        .size(300.0, viewport)
        .row_height(rows.item_extent, rows.gap)
        .into_element(palette, metrics, cx);

        div()
            .flex()
            .flex_row()
            .gap(px(24.0))
            .p(px(24.0))
            .flex_1()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .flex_1()
                    .child(self.render_view_toggle(cx))
                    .child(if self.lyrics_view {
                        self.render_lyrics(window, palette, metrics, &snap)
                    } else {
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(24.0))
                            .child(match cover {
                                Some(img) => div()
                                    .w(px(280.0))
                                    .h(px(280.0))
                                    .flex_none()
                                    .rounded(px(metrics.card_radius))
                                    .overflow_hidden()
                                    .child(Image::new(img, 280.0, 280.0).into_element())
                                    .into_any_element(),
                                None => div()
                                    .w(px(280.0))
                                    .h(px(280.0))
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
                                    .gap(px(12.0))
                                    .child(div().text_size(px(44.0)).text_color(rgb(palette.text)).child(title))
                                    .child(div().text_size(px(20.0)).text_color(rgb(palette.text_muted)).child(artist))
                                    .child(specs)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(8.0))
                                            .items_center()
                                            .text_size(px(metrics.meta_size))
                                            .text_color(rgb(palette.text_muted))
                                            .child(chain_text(&snap)),
                                    ),
                            )
                            .into_any_element()
                    })
                    .child(spectrum)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(clock(position)))
                            .child(
                                Slider::<Self>::new(
                                    ElementId::Name("hifi:stage.seek".into()),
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
                                .reduced_motion(self.reduced)
                                .into_element(palette, metrics, cx),
                            )
                            .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child(clock(duration))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Button::new(ElementId::Name("hifi:stage.prev".into()), "⏮")
                                    .variant(ButtonVariant::Secondary)
                                    .focus(&prev_focus)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let len = this.tracks.len();
                                        if len > 0 {
                                            let cur = this.selected.unwrap_or(0) as i64;
                                            this.play_index((cur - 1).rem_euclid(len as i64) as usize, cx);
                                        }
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                Button::new(
                                    ElementId::Name("hifi:stage.play".into()),
                                    if snap.playing { "暂停" } else { "播放" },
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
                                .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                Button::new(ElementId::Name("hifi:stage.next".into()), "⏭")
                                    .variant(ButtonVariant::Secondary)
                                    .focus(&next_focus)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let len = this.tracks.len();
                                        if len > 0 {
                                            let cur = this.selected.unwrap_or(0) as i64;
                                            this.play_index((cur + 1).rem_euclid(len as i64) as usize, cx);
                                        }
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(div().flex_1())
                            .child(div().text_size(px(metrics.meta_size)).text_color(rgb(palette.text_muted)).child("音量"))
                            .child(
                                Slider::<Self>::new(
                                    ElementId::Name("hifi:stage.vol".into()),
                                    snap.volume,
                                    0.0,
                                    1.0,
                                    &vol_focus,
                                    self.volume_drag.clone(),
                                    |this, value, _window, cx| {
                                        this.engine.command(forma_audio::Command::Volume(value));
                                        cx.notify();
                                    },
                                )
                                .width(140.0)
                                .step(0.05)
                                .reduced_motion(self.reduced)
                                .into_element(palette, metrics, cx),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(320.0))
                    .flex_none()
                    .relative()
                    .rounded(px(metrics.card_radius))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(palette.border))
                    .child(match &self.queue_state {
                        Some(st) => st.layer(metrics.card_radius),
                        None => div()
                            .absolute()
                            .inset_0()
                            .bg(rgba(0xffffffcc))
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .p(px(12.0))
                            .child(div().text_size(px(metrics.title_size)).text_color(rgb(palette.text)).child("播放队列"))
                            .child(queue),
                    )
                    .on_mouse_move(cx.listener(|this, _, _, cx| {
                        if let Some(st) = &this.queue_state {
                            st.animate(forma_ui::MaterialSurfaceState::Hover, cx);
                        }
                    }))
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if let Some(st) = &this.queue_state {
                            st.animate(forma_ui::MaterialSurfaceState::Press, cx);
                        }
                    }))
                    .on_mouse_up(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if let Some(st) = &this.queue_state {
                            st.animate(forma_ui::MaterialSurfaceState::Hover, cx);
                        }
                    })),
            )
            .into_any_element()
    }

    fn render_view_toggle(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let cover_focus = self.focus.get("hifi.stage.viewcover", cx);
        let lyrics_focus = self.focus.get("hifi.stage.viewlyrics", cx);
        div()
            .flex()
            .flex_row()
            .gap(px(4.0))
            .items_center()
            .child(
                Button::new(ElementId::Name("hifi:stage.viewcover".into()), "封面")
                    .variant(if self.lyrics_view { ButtonVariant::Ghost } else { ButtonVariant::Secondary })
                    .focus(&cover_focus)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lyrics_view = false;
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
            )
            .child(
                Button::new(ElementId::Name("hifi:stage.viewlyrics".into()), "歌词")
                    .variant(if self.lyrics_view { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
                    .focus(&lyrics_focus)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lyrics_view = true;
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(metrics.meta_size))
                    .text_color(rgb(palette.text_muted))
                    .child("类 folia 行聚焦 + 逐字点亮 · 本库弹簧驱动"),
            )
            .into_any_element()
    }

    fn render_lyrics(
        &mut self,
        window: &mut Window,
        palette: ControlPalette,
        metrics: ControlMetrics,
        snap: &Snapshot,
    ) -> AnyElement {
        match &self.lyric {
            Some(stage) => stage.render(window, palette, metrics, (self.vh - 460.0).max(160.0), snap.position),
            None => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(metrics.body_size))
                        .text_color(rgb(palette.text_muted))
                        .child("该曲目没有内嵌或同目录 .lrc 歌词"),
                )
                .child(
                    div()
                        .text_size(px(metrics.meta_size))
                        .text_color(rgb(palette.text_muted))
                        .child("把同名 .lrc 放到音频同目录即可逐字同步"),
                )
                .into_any_element(),
        }
    }
}

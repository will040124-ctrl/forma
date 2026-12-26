//! The header and virtual rows share one width budget. At narrow sizes the
//! artist and album move below the title and the codec below the duration.
use super::*;

impl Columns {
    pub(super) fn header(self, p: ControlPalette) -> gpui::Div {
        let label =
            |width, text: &'static str| div().w(px(width)).flex_none().truncate().child(text);
        div()
            .flex()
            .items_center()
            .h(px(21.))
            .gap(px(self.gap))
            .px(px(8.))
            .flex_none()
            .text_size(px(11.5))
            .text_color(rgb(p.glass_text_muted()))
            .border_b_1()
            .border_color(rgba(p.elevation().hairline))
            .child(label(self.number, "#"))
            .child(label(self.cover, ""))
            .child(div().min_w_0().flex_1().child(phrase("歌曲", "Title")))
            .when(self.artist > 0., |r| r.child(label(self.artist, phrase("艺术家", "Artist"))))
            .child(label(self.album, phrase("专辑", "Album")))
            .child(label(self.quality, phrase("音质 / 来源", "Quality / source")))
            .child(label(self.duration, phrase("时长", "Time")))
            .child(label(self.actions, ""))
    }
}

impl AppState {
    pub(super) fn song_line(
        &self,
        item: Song,
        idx: usize,
        c: Columns,
        now: Option<&netease::OnlineSong>,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let p = self.palette();
        let (title, artist, album, duration, quality, short, liked, available, current) = match item
        {
            Song::File(i) => {
                let t = self.tracks.get(i)?;
                (
                    &t.title,
                    &t.artist,
                    &t.album,
                    t.duration,
                    track_spec_tag(t),
                    t.spec.codec.as_str(),
                    self.is_local_track_favorite(i),
                    true,
                    self.selected == Some(i) && now.is_none(),
                )
            }
            Song::Stream(i) => {
                let t = self.saved_online().get(i)?;
                let available = self.sources.selection.added.contains(&t.provider)
                    || self.linked_download(t).is_some();
                let source = if available {
                    crate::catalog::short(&t.provider)
                } else {
                    phrase("未添加", "Missing")
                };
                (
                    &t.title,
                    &t.artist,
                    &t.album,
                    t.duration,
                    source.to_string(),
                    source,
                    true,
                    available,
                    now.is_some_and(|song| song.id == t.id && song.provider == t.provider),
                )
            }
        };
        let primary = if current {
            p.accent
        } else if available {
            p.text
        } else {
            p.text_muted
        };
        let time = if duration > 0. {
            clock(duration)
        } else {
            "—".into()
        };
        let row_key = match item {
            Song::File(i) => song_control_key(i, None),
            Song::Stream(i) => song_control_key(i, self.saved_online().get(i)),
        };
        let mut line = div()
            .id(ElementId::NamedInteger("songs:item".into(), row_key))
            .role(gpui::Role::Button)
            .aria_label(crate::ui_format!(
                "播放 {title}，{artist}，{album}，{quality}，{time}", "Play {title}, {artist}, {album}, {quality}, {time}"
            ))
            .tab_index(0)
            .flex()
            .items_center()
            .w_full()
            .h(px(c.row_height()))
            .gap(px(c.gap))
            .px(px(8.))
            .rounded(px(10.))
            .text_size(px(12.5))
            .text_color(rgb(p.glass_text_muted()))
            .cursor_pointer()
            .aria_selected(current)
            .feedback_radius(p.accent, current, self.reduced, 10.)
            .focus_visible(move |r| r.bg(rgb(p.focus_ring).opacity(0.15)))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                if available {
                    s.play_songs(idx, cx);
                } else {
                    s.show_toast(phrase("请先添加这首歌的音乐源", "Add this song’s music source first"), s.palette().text_muted, cx);
                }
            }))
            .child(
                div()
                    .w(px(c.number))
                    .flex_none()
                    .font_family("Consolas")
                    .text_size(px(11.5))
                    .child(if current {
                        PlayingBars::new(14.)
                            .color((p.accent << 8) | 0xff)
                            .levels(
                                self.playing_bar_levels(),
                                self.snap.playing && !self.reduced,
                            )
                            .into_any_element()
                    } else {
                        div().child(format!("{:02}", idx + 1)).into_any_element()
                    }),
            );
        if c.cover > 0. {
            let image = match item {
                Song::File(i) => self.cover_of(i),
                Song::Stream(i) => self.song_thumbnail(self.saved_online().get(i)?, false),
            };
            // A small two-tone sleeve for uncached covers. No per-row tessellation.
            let cover = if let Some(art) = image {
                Self::collection_artwork(Some(art), c.cover, p)
            } else {
                let colors =
                    super::super::sleeve::sleeve_inks(if album.is_empty() { title } else { album });
                let [a, b, c, d] = colors;
                let (from, to) = if p.is_dark() { (a, b) } else { (b, d) };
                div()
                    .size_full()
                    .rounded(px(8.))
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(from), 0.),
                        linear_color_stop(rgb(to), 1.),
                    ))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(19.))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(c).opacity(0.75)),
                    )
                    .into_any_element()
            };
            line = line.child(div().size(px(c.cover)).flex_none().child(cover));
        }
        line = line.child(
            labels::SongText {
                title: title.clone(),
                artist: artist.clone(),
                album: album.clone(),
                quality: if c.quality > 0. {
                    quality
                } else {
                    short.to_string()
                },
                time,
                primary,
                secondary: p.glass_text_muted(),
                current,
            }
            .element(c),
        );
        let motion = ReliefMotion::default();
        let heart = Icon::builtin(
            if liked { IconKind::HeartFilled } else { IconKind::Heart },
            15.,
            if liked { 0xe35e63 } else { p.text_muted },
        )
        .relief(motion.clone(), p);
        let like = div()
            .id(ElementId::NamedInteger("songs:heart".into(), row_key))
            .relative()
            .block_mouse_except_scroll()
            .role(gpui::Role::Button)
            .tab_index(0)
            .aria_label(if liked { phrase("取消收藏", "Remove from favorites") } else { phrase("收藏", "Favorite") })
            .aria_toggled(if liked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .size(px(29.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .rounded(px(8.))
            .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
            .relief_feedback(p, liked, self.reduced, ReliefKind::Inscription, motion.clone())
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                match item {
                    Song::File(i) => s.toggle_local_favorite(i, cx),
                    Song::Stream(i) => {
                        if let Some(t) = s.saved_online().get(i).cloned() {
                            s.toggle_saved_song(t, cx);
                        }
                    }
                }
            }))
            .child(motion.wrap(heart.into_element()));
        let actions = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_none()
            .w(px(c.actions))
            .child(like)
            .child(self.queue_actions(
                format!("songs:queue:{row_key}"),
                move |s, place, cx| {
                    if let Some(track) = s.song_track(item) {
                        s.queue_track(track, place, cx);
                    }
                },
                cx,
            ));
        Some(line.child(actions))
    }
}

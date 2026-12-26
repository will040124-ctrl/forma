use super::*;

impl AppState {
    pub(in crate::hub) fn split_button(
        &self,
        id: ElementId,
        track: QueueTrack,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let split = self.is_split_version(&track);
        Button::new(id, if split { t("撤销拆分", "Undo split") } else { t("拆分", "Split") })
            .variant(ButtonVariant::Ghost)
            .selected(split)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                if s.is_split_version(&track) == split {
                    s.toggle_recording_split(&track, cx);
                }
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .block_mouse_except_scroll()
            .flex_none()
            .h(px(26.))
            .px(px(7.))
            .py(px(0.))
            .text_size(px(11.))
            .into_any_element()
    }

    pub(super) fn studio_heart(
        &self,
        id: String,
        item: &Pick,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &item.track {
            QueueTrack::Online(song) => self.save_song_button(id, song, cx),
            QueueTrack::Local(..) => match item.local {
                Some(i) => self.local_heart(id, i, cx),
                None => div().into_any_element(),
            },
        }
    }

    pub(in crate::hub) fn local_heart(
        &self,
        id: String,
        i: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(track) = self.tracks.get(i) else {
            return div().into_any_element();
        };
        let (path, cue) = (track.path.clone(), track.cue_start);
        let liked = self.is_local_track_favorite(i);
        Button::new(
            ElementId::Name(id.into()),
            if liked {
                t("移出本机收藏", "Remove from favorites")
            } else {
                t("加入本机收藏", "Add to favorites")
            },
        )
        .with_icon(
            IconSource::builtin(if liked {
                IconKind::HeartFilled
            } else {
                IconKind::Heart
            }),
            14.,
        )
        .variant(if liked {
            ButtonVariant::Tinted
        } else {
            ButtonVariant::Ghost
        })
        .square(true)
        .selected(liked)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            if let Some(i) = s.find_local_track(&path, cue) {
                s.toggle_local_favorite(i, cx);
            }
        }))
        .into_animated_element(self.palette(), self.metrics(), self.reduced)
        .block_mouse_except_scroll()
        .size(px(29.))
        .flex_none()
        .into_any_element()
    }

    pub(super) fn saved_recording_panel(
        &self,
        index: usize,
        versions: &[Pick],
        selection: &Arc<Selection>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette();
        let m = self.metrics();
        let main = &selection.saved[index];
        let mut panel = div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(3.))
            .rounded(px(15.))
            .p(px(6.))
            .mb(px(6.))
            .bg(rgba((p.text << 8) | 8));
        for (n, pick) in versions.iter().enumerate() {
            let page = selection.clone();
            let track = pick.track.clone();
            let prefer = self.is_preferred_version(&track);
            let available = pick.available;
            let selected = match (&main.track, &track) {
                (QueueTrack::Local(..), QueueTrack::Local(..)) => main.local == pick.local,
                (QueueTrack::Online(a), QueueTrack::Online(b)) => {
                    a.provider == b.provider && a.id == b.id
                }
                _ => false,
            };
            let key = |kind: &str| ElementId::Name(format!("studio:{kind}:{index}:{n}").into());
            let (source, info) = match &track {
                QueueTrack::Local(path, cue) => {
                    let file = path.file_name().unwrap_or_default().to_string_lossy();
                    let info = match cue {
                        Some(start) => format!("{file}  ·  CUE {}", clock(*start)),
                        None => file.into_owned(),
                    };
                    let source = div()
                        .flex_none()
                        .w(px(55.))
                        .h(px(23.))
                        .rounded(px(7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.5))
                        .bg(rgba((p.accent << 8) | 25))
                        .text_color(rgb(p.text))
                        .child(t("本地", "Local"));
                    (source, info)
                }
                QueueTrack::Online(song) => {
                    let info = if !available {
                        t("未添加此音源", "Source unavailable").to_owned()
                    } else if song.album.trim().is_empty() {
                        song.title.clone()
                    } else {
                        format!("{}  /  {}", song.title, song.album)
                    };
                    (search_catalog::badge(&song.provider, p), info)
                }
            };
            let play = Button::new(key("play-one"), crate::ui_format!("播放此版本 · {}", "Play this version · {}", pick.title))
                .with_icon(IconSource::builtin(IconKind::Play), 12.)
                .square(true)
                .variant(ButtonVariant::Ghost)
                .disabled(!available)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.play_history_queue(page.queue_from_version(index, n), cx);
                }))
                .into_animated_element(p, m, self.reduced)
                .size(px(29.))
                .flex_none();
            let preference = Button::new(
                key("preferred"),
                if prefer {
                    t("取消首选", "Clear preference")
                } else {
                    t("设为首选", "Set as preferred")
                },
            )
            .variant(if prefer {
                ButtonVariant::Tinted
            } else {
                ButtonVariant::Ghost
            })
            .selected(prefer)
            .disabled(!available && !prefer)
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.toggle_preferred_version(track.clone(), cx);
            }))
            .into_animated_element(p, m, self.reduced)
            .flex_none()
            .h(px(27.))
            .px(px(9.))
            .py(px(0.))
            .text_size(px(11.));
            let save = self.studio_heart(format!("studio:love:{index}:{n}"), pick, cx);
            panel = panel.child(
                div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(if width < 445. { 4. } else { 9. }))
                    .h(px(39.))
                    .px(px(5.))
                    .rounded(px(10.))
                    .when(selected, |d| d.bg(rgba((p.accent << 8) | 19)))
                    .child(play)
                    .child(source)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(if selected { p.text } else { p.text_muted }))
                            .child(info),
                    )
                    .when(selected && !prefer && available && width > 490., |d| {
                        d.child(subtitle(t("默认", "Default"), p))
                    })
                    .when(width > 395., |d| d.child(subtitle(clock(pick.duration), p)))
                    .child(preference)
                    .child(self.split_button(key("split"), pick.track.clone(), cx))
                    .child(save),
            );
        }
        panel
    }
}

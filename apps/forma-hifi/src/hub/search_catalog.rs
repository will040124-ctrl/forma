//! Search and compare without switching the signed-in account.
use super::*;
use crate::{catalog, music_sources, netease::OnlineSong, state::SearchSelection};

fn id(key: String) -> ElementId {
    ElementId::Name(key.into())
}
pub(super) fn badge(provider: &str, p: ControlPalette) -> gpui::Div {
    let source = music_sources::find(provider);
    let color = source.map_or(p.accent, |s| s.color);
    div()
        .flex_none()
        .rounded(px(7.))
        .h(px(23.))
        .w(px(55.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .bg(rgba((color << 8) | 25))
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(p.text))
        .child(div().size(px(5.)).rounded_full().bg(rgb(color)))
        .child(catalog::short(provider))
}

impl AppState {
    pub(super) fn catalog_filter(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let mut row = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(5.))
            .flex_wrap();
        let short = width < 440.;
        for platform in
            std::iter::once(None).chain(self.sources.selection.providers().into_iter().map(Some))
        {
            let selected = platform == self.results.single;
            let name = platform.as_deref().and_then(music_sources::find);
            let label = name.map_or("聚合", |a| if short { a.mark } else { a.short });
            let failed = platform
                .as_deref()
                .is_some_and(|id| self.results.failure(id).is_some());
            let ink = if failed {
                p.error
            } else {
                name.map_or(p.accent, |s| s.color)
            };
            let label = if failed {
                format!("{label} !")
            } else {
                label.to_owned()
            };
            let key = format!("catalog:filter:{}", platform.as_deref().unwrap_or("all"));
            row = row.child(
                div()
                    .id(id(key))
                    .flex_none()
                    .px(px(if short { 7. } else { 11. }))
                    .h(px(25.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .rounded_full()
                    .text_size(px(11.5))
                    .text_color(rgb(if selected { p.text } else { p.text_muted }))
                    .when(selected, |a| {
                        a.bg(rgba((ink << 8) | 35))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |a| a.bg(rgb(p.surface_hover)))
                    .when(name.is_some(), |a| {
                        a.child(div().size(px(6.)).rounded_full().bg(rgb(ink)))
                    })
                    .child(label)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if failed || s.results.single != platform {
                            s.results.single = platform.clone();
                            s.search_changed(cx);
                        }
                        s.search_input.read(cx).focus_handle(cx).focus(w, cx);
                    })),
            );
        }
        row.when(width > 605., |r| {
            r.child(div().flex_1()).child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(p.text_muted))
                    .child(format!(
                        "首选音质  ·  {}",
                        catalog::quality_name(self.online_quality)
                    )),
            )
        })
        .into_any_element()
    }

    pub(super) fn save_song_button(
        &self,
        key: String,
        song: &OnlineSong,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let liked = self.saved_song(Some(&song.provider), &song.id);
        let save = song.clone();
        Button::new(
            id(key),
            if liked {
                "移出本机收藏"
            } else {
                "加入本机收藏"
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
        .pill()
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            s.toggle_saved_song(save.clone(), cx);
        }))
        .into_element(p, self.metrics())
        .size(px(29.))
        .flex_none()
        .into_any_element()
    }
    pub(super) fn search_online_row(
        &self,
        index: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> (AnyElement, f32) {
        let song = &self.search_online[index];
        let generation = self.search_generation;
        let group = self.results.groups.get(index);
        let expanded = self.results.expanded == Some(index) && group.is_some();
        let count = group.map_or(1, |g| g.versions.len());
        let p = self.palette();
        let m = self.metrics();
        let selection = SearchSelection::Online(index);
        let selected = self.search_selected == Some(selection);
        let identity = catalog::identity(song);
        let valid = move |s: &AppState| {
            s.search_generation == generation
                && s.search_online
                    .get(index)
                    .is_some_and(|song| catalog::identity(song) == identity)
        };
        let play = valid.clone();
        let toggle = valid.clone();
        let row = div()
            .id(id(format!("hub:search:result:online:{index}")))
            .flex_none()
            .w_full()
            .h(px(52.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(12.))
            .when(selected && !expanded, |r| r.bg(rgb(p.surface_hover)))
            .cursor_pointer()
            .hover(move |r| r.bg(rgb(p.surface_hover)))
            .on_mouse_move(cx.listener(move |s, _, _, _| {
                if s.search_generation == generation {
                    s.results.pinned = true;
                }
            }))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                if play(s) {
                    s.choose_search_result(selection, cx)
                }
            }))
            .when(width >= 535., |r| {
                r.child(self.song_sleeve(song, 36., index < 24))
            })
            .when(width >= 350., |r| r.child(badge(&song.provider, p)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .child(song.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(p.text_muted))
                            .child(
                                [song.artist.as_str(), song.album.as_str()]
                                    .into_iter()
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join("   /   "),
                            ),
                    ),
            )
            .when(width >= 410. && song.duration > 0., |r| {
                r.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(p.text_muted))
                        .child(clock(song.duration)),
                )
            })
            .child(
                Button::new(
                    id(format!("catalog:expand:{index}")),
                    if expanded {
                        "收起".into()
                    } else if count > 1 {
                        format!("{count} 版本")
                    } else {
                        "详情".into()
                    },
                )
                .variant(if expanded || count > 1 {
                    ButtonVariant::Tinted
                } else {
                    ButtonVariant::Recessed
                })
                .pill()
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    if !toggle(s) {
                        return;
                    }
                    s.results.toggle(index);
                    s.version_mix.jump_to(if s.reduced { 1. } else { 0. });
                    s.version_mix.retarget(1.);
                    s.search_selected = Some(selection);
                    cx.notify();
                }))
                .into_element(p, m)
                .flex_none()
                .h(px(27.))
                .px(px(10.)),
            )
            .child(self.save_song_button(format!("catalog:save:{index}"), song, cx))
            .when(width >= 545., |r| {
                r.child(self.queue_actions(
                    format!("hub:search:enqueue:online:{index}"),
                    move |s, place, cx| {
                        if valid(s) {
                            s.queue_search_result(selection, place, cx)
                        }
                    },
                    cx,
                ))
            });
        let mut shell = div()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(13.))
            .overflow_hidden()
            .when(expanded, |r| r.bg(rgba((p.accent << 8) | 16)))
            .child(row);
        let mut height = 52.;
        if expanded && let Some(group) = group {
            let mut sub = div()
                .flex_none()
                .flex()
                .flex_col()
                .px(px(10.))
                .w_full()
                .gap(px(3.));
            for (version, song) in group.versions.iter().enumerate() {
                let active = group.picked == version;
                let text = [song.title.as_str(), song.album.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("   /   ");
                let levels = self
                    .results
                    .levels
                    .get(&song.provider)
                    .map(|v| {
                        v.iter()
                            .copied()
                            .map(catalog::quality_name)
                            .collect::<Vec<_>>()
                            .join("  ")
                    })
                    .unwrap_or_default();
                sub = sub.child(
                    div()
                        .id(id(format!("catalog:{index}:version:{version}")))
                        .h(px(35.))
                        .flex_none()
                        .w_full()
                        .rounded(px(9.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .text_color(rgb(p.text_muted))
                        .text_size(px(11.))
                        .when(active, |r| {
                            r.bg(rgb(p.surface_hover))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.text))
                        })
                        .hover(move |r| r.bg(rgb(p.surface_pressed)))
                        .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(rgb(if active {
                            p.accent
                        } else {
                            p.surface_pressed
                        })))
                        .child(badge(&song.provider, p))
                        .child(div().flex_1().min_w_0().truncate().child(text))
                        .when(width >= 545., |r| {
                            r.child(
                                div()
                                    .max_w(px(180.))
                                    .truncate()
                                    .text_size(px(10.))
                                    .child(levels),
                            )
                        })
                        .child(clock(song.duration))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            if s.search_generation == generation
                                && let Some(song) = s.results.select(index, version)
                            {
                                s.search_online[index] = song;
                                s.search_selected = Some(selection);
                                cx.notify();
                            }
                        })),
                );
            }
            let (tools, extra) = self.version_tools(index, width, song, cx);
            let progress = self.version_mix.value().clamp(0., 1.);
            height += (38. * group.versions.len() as f32 + extra) * progress;
            shell = shell.child(sub.opacity(progress).child(tools));
        }
        (shell.h(px(height)).into_any_element(), height)
    }
    fn version_tools(
        &self,
        index: usize,
        width: f32,
        song: &OnlineSong,
        cx: &mut Context<Self>,
    ) -> (gpui::Div, f32) {
        let generation = self.search_generation;
        let p = self.palette();
        let m = self.metrics();
        let expected = self.results.levels.get(&song.provider);
        let quality = ONLINE_QUALITIES
            .into_iter()
            .filter(|(q, _)| expected.is_none_or(|l| l.is_empty() || l.contains(q)))
            .map(|(q, label)| {
                Chip::new(
                    label,
                    self.online_quality == q,
                    cx.listener(move |s: &mut Self, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        s.online_quality = q;
                        s.save_settings();
                        cx.notify();
                    }),
                )
            })
            .collect::<Vec<_>>();
        let mut area = div().w_full().flex_none().flex().flex_col().gap(px(4.));
        let mut h = 8.;
        if !quality.is_empty() {
            area = area.child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(p.text_muted))
                    .when(width >= 500., |r| r.child("首选音质"))
                    .child(
                        ChipGroup::new(id(format!("catalog:quality:{index}")), "首选音质", quality)
                            .selection(ChipSelection::Single)
                            .compact(true)
                            .into_element(p, m),
                    ),
            );
            h += if width < 385. { 68. } else { 36. };
        }
        let download = song.clone();
        let online = song.clone();
        let provider = song.provider.clone();
        let active = self.sources.active() == provider;
        let liked = self.current_platform_like(Some(&provider), &song.id);
        let buttons = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(5.))
            .child(
                Button::new(id(format!("catalog:play:{index}")), "播放")
                    .variant(ButtonVariant::Tinted)
                    .pill()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if generation == s.search_generation {
                            s.choose_search_result(SearchSelection::Online(index), cx)
                        }
                    }))
                    .into_element(p, m),
            )
            .child(
                Button::new(id(format!("search:download-track:{index}")), "下载单曲")
                    .variant(ButtonVariant::Secondary)
                    .pill()
                    .disabled(self.album_downloading)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if s.search_generation == generation {
                            s.download_online_track(download.clone(), cx)
                        }
                    }))
                    .into_element(p, m),
            )
            .when_some(
                song.album_id.clone().filter(|v| !v.is_empty()),
                |r, album| {
                    r.child(
                        Button::new(id(format!("search:download-album:{index}")), "下载专辑")
                            .variant(ButtonVariant::Secondary)
                            .pill()
                            .disabled(self.album_downloading)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                if s.search_generation == generation {
                                    s.download_online_album(provider.clone(), album.clone(), cx)
                                }
                            }))
                            .into_element(p, m),
                    )
                },
            )
            .when(active, |r| {
                r.child(
                    Button::new(
                        id(format!("catalog:cloud:{index}")),
                        format!(
                            "{}{}",
                            if liked {
                                "取消喜欢 · "
                            } else {
                                "喜欢到 "
                            },
                            catalog::short(&song.provider)
                        ),
                    )
                    .variant(ButtonVariant::Ghost)
                    .pill()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if s.search_generation == generation {
                            if !s.login_confirmed {
                                s.close_search(cx);
                            }
                            s.toggle_platform_song(&online, cx);
                        }
                    }))
                    .into_element(p, m),
                )
            })
            .when(width < 545., |r| {
                r.child(self.queue_actions(
                    format!("catalog:queue:{index}"),
                    move |s, place, cx| {
                        if s.search_generation == generation {
                            s.queue_search_result(SearchSelection::Online(index), place, cx)
                        }
                    },
                    cx,
                ))
            });
        h += if width < 355. {
            124.
        } else if width < 545. {
            84.
        } else {
            43.
        };
        (area.child(buttons), h)
    }
}

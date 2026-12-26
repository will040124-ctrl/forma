//! Search and compare without switching the signed-in account.
use super::*;
use forma_ui::ControlFeedback;
use crate::{catalog, music_sources, netease::OnlineSong, state::SearchSelection};

fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let query = query.trim();
    if query.is_empty() { return Vec::new(); }
    // ASCII case folding preserves UTF-8 byte ranges (including dotted I
    // and combining sequences). Only highlight literal hits, never guesses
    // based on phonetic or lyric matches.
    let lower = text.to_ascii_lowercase();
    let key = query.to_ascii_lowercase();
    lower.match_indices(&key).take(6).map(|(start, hit)| start..start + hit.len()).collect()
}

pub(super) fn title(text: String, query: &str, p: ControlPalette) -> gpui::StyledText {
    let ranges = matches(&text,query);
    gpui::StyledText::new(text).with_highlights(ranges.into_iter().map(|range| (
        range, gpui::HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            color: Some(rgb(p.accent).into()),
            background_color: Some(rgb(p.accent).opacity(0.11).into()),
            ..Default::default()
        }
    )))
}

pub(super) fn result_weight(selected: bool) -> FontWeight {
    if selected {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::MEDIUM
    }
}

#[test]
fn literal_result_highlights_stay_inside_multibyte_characters() {
    let t = "İ · 海岸公路 / Coast · 海岸公路";
    let hits = |q| matches(t,q).into_iter().map(|r| &t[r]).collect::<Vec<_>>();
    assert_eq!(hits(" COAST "), ["Coast"]);
    assert_eq!(hits("海岸"), ["海岸", "海岸"]);
    assert!(hits("haian").is_empty() && hits(" ").is_empty());
}

#[cfg(all(test, windows))]
#[gpui::test]
fn search_arrow_keys_cross_sections_without_leaving_the_editor(cx: &mut gpui::TestAppContext) {
    use SearchSelection::{Clip, Local, Online};

    struct Results(gpui::Entity<AppState>);
    impl gpui::Render for Results {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0
                .update(cx, |s, cx| div().size_full().child(s.render_search(cx)))
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, temp.path().to_owned()));
    let field = state.update(cx, |s, cx| {
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
        s.vw = 820.;
        s.vh = 660.;
        s.open_search(cx);
        s.commit_search(cx); // settle the empty request before injecting local fixtures
        s.search = "海岸".into();
        s.result_query.clone_from(&s.search);
        s.search_input
            .update(cx, |input, cx| input.set_query("海岸", cx));
        s.search_clips.push((0, "海岸".into(), "片段".into()));
        s.tracks = vec![crate::hub::native_preview::demo_track()];
        s.search_local = vec![0];
        s.search_online = vec![catalog::fixture("qq", "11", "海岸", "Forma", 90.)];
        s.search_mix.jump_to(1.);
        s.result_mix.jump_to(1.);
        s.local_result_mix.jump_to(1.);
        s.online_result_mix.jump_to(1.);
        s.search_input.clone()
    });
    let win = cx.open_window(gpui::size(px(820.), px(660.)), |_, _| {
        Results(state.clone())
    });
    cx.run_until_parked();
    win.update(cx, |_, w, cx| field.read(cx).focus_handle(cx).focus(w, cx))
        .unwrap();
    cx.run_until_parked();
    // The three first rows all have index zero. Selection must follow the
    // complete identity, including when the keyboard cursor wraps around.
    for (key, expected) in [
        ("down", Clip(0)),
        ("down", Local(0)),
        ("down", Online(0)),
        ("down", Clip(0)),
        ("up", Online(0)),
    ] {
        cx.simulate_keystrokes(win.into(), key);
        win.update(cx, |_, w, cx| {
            assert!(state.read(cx).search_selected == Some(expected));
            assert!(field.read(cx).focus_handle(cx).is_focused(w));
            assert_eq!(field.read(cx).value(), "海岸");
            w.refresh();
        })
        .unwrap();
        cx.run_until_parked();
    }
}

// Job state is independent of the display language.
fn download_status(label: &'static str) -> &'static str {
    match label {
        "已下载" => phrase(label, "Downloaded"),
        "已暂停" => phrase(label, "Paused"),
        "下载中" => phrase(label, "Downloading"),
        "已排队" => phrase(label, "Queued"),
        _ => label,
    }
}

fn id(key: String) -> ElementId {
    ElementId::Name(key.into())
}
pub(super) fn badge(provider: &str, p: ControlPalette) -> gpui::Div {
    let source = music_sources::find(provider);
    let color = source.map_or(p.accent, |s| s.color);
    div()
        .flex_none()
        .h(px(23.))
        .w(px(if crate::i18n::wide() { 65. } else { 55. }))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(p.text))
        .child(div().w(px(2.)).h(px(10.)).rounded(px(1.)).bg(rgb(color)))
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
            std::iter::once(None).chain(self.sources.selection.ranked().into_iter().map(Some))
        {
            let selected = platform == self.results.single;
            let name = platform.as_deref().and_then(music_sources::find);
            let label = name.map_or(phrase("聚合", "All"), |a| {
                if !short {
                    a.display_short()
                } else if crate::i18n::wide() {
                    match a.id {
                        "netease" => "N",
                        "bodian" => "B",
                        "qishui" => "QS",
                        _ => a.mark,
                    }
                } else {
                    a.mark
                }
            });
            let failed = platform
                .as_deref()
                .is_some_and(|id| self.results.failure(id).is_some());
            let label = if failed {
                format!("{label} !")
            } else {
                label.to_owned()
            };
            let key = format!("catalog:filter:{}", platform.as_deref().unwrap_or("all"));
            let motion = ReliefMotion::default();
            let ink = if failed { p.error } else if selected { p.text } else { p.glass_text_muted() };
            row = row.child(
                div()
                    .id(id(key))
                    .relative()
                    .role(gpui::Role::Button)
                    .aria_label(platform.as_deref().map_or(phrase("聚合", "All sources"), music_sources::name))
                    .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                    .tab_index(0)
                    .flex_none()
                    .px(px(if short { 7. } else { 11. }))
                    .h(px(25.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .rounded(px(8.))
                    .text_size(px(11.5))
                    .text_color(rgb(ink))
                    .when(selected, |a| a.font_weight(FontWeight::SEMIBOLD))
                    .border_1()
                    .border_color(gpui::rgba(0))
                    .focus_visible(move |a| a.border_color(rgb(p.focus_ring)))
                    .relief_feedback(p, selected, self.reduced, ReliefKind::Inscription, motion.clone())
                    .child(motion.wrap(motion.lettering(label, ink, p)))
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
                    .child(crate::ui_format!(
                        "首选音质  ·  {}", "Preferred quality · {}",
                        online_quality_label(self.online_quality)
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
                phrase("移出本机收藏", "Remove from saved music")
            } else {
                phrase("加入本机收藏", "Save to this device")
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
            s.toggle_saved_song(save.clone(), cx);
        }))
        .into_animated_element(p, self.metrics(), self.reduced)
        .block_mouse_except_scroll()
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
        let badge_text = self.download_badge(song).map(download_status);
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
            .id(id(format!("hub:search:result:online:{generation}:{}:{}", song.provider, song.id)))
            .relative().role(gpui::Role::Button)
            .aria_label(crate::ui_format!("{}，{}，{} 个版本", "{}, {}, {} versions",song.title,song.artist,count))
            .aria_selected(selected)
            .flex_none()
            .w_full()
            .h(px(52.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(RadiusScale::CONTROL))
            .cursor_pointer()
            .key_feedback(p, selected, self.reduced, RadiusScale::CONTROL)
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
            .when(width >= 615., |r| r.child(badge(&song.provider, p)))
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
                            .font_weight(result_weight(selected))
                            .text_color(rgb(p.text))
                            .child(title(song.title.clone(), &self.result_query, p)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(p.text_muted))
                            .child(
                                [if width < 615. { catalog::short(&song.provider) } else { "" },
                                    badge_text.unwrap_or_default(), song.artist.as_str(), song.album.as_str()]
                                    .into_iter()
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join("  ·  "),
                            ),
                    ),
            )
            .when(width >= 410. && song.duration > 0., |r| {
                r.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(p.text_muted))
                        .font_family("Consolas").flex_none().child(clock(song.duration)),
                )
            })
            .child(
                Button::new(
                    id(format!("catalog:expand:{index}")),
                    if expanded {
                        phrase("收起", "Collapse").into()
                    } else if count > 1 {
                        crate::ui_format!("{count} 版本", "{count} versions")
                    } else {
                        phrase("详情", "Details").into()
                    },
                )
                .variant(if expanded || count > 1 {
                    ButtonVariant::Tinted
                } else {
                    ButtonVariant::Recessed
                })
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
                .into_animated_element(p, m, self.reduced)
                .aria_expanded(expanded)
                .block_mouse_except_scroll()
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
                let track = QueueTrack::Online(song.clone());
                let preferred = self.is_preferred_version(&track);
                let expected = catalog::identity(song);
                let current = move |s: &AppState| {
                    s.search_generation == generation
                        && s.results.expanded == Some(index)
                        && s.results
                            .groups
                            .get(index)
                            .and_then(|g| g.versions.get(version))
                            .is_some_and(|v| v.provider == expected.0 && v.id == expected.1)
                };
                let prefer = current.clone();
                let text = [self.download_badge(song).map(download_status).unwrap_or_default(), song.title.as_str(), song.album.as_str()]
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
                            .map(online_quality_label)
                            .collect::<Vec<_>>()
                            .join("  ")
                    })
                    .unwrap_or_default();
                sub = sub.child(
                    div()
                        .id(id(format!("catalog:{index}:version:{}:{}", song.provider, song.id)))
                        .relative()
                        .role(gpui::Role::Button)
                        .aria_label(format!("{} · {text}", music_sources::name(&song.provider)))
                        .aria_selected(active)
                        .tab_index(0)
                        .h(px(35.))
                        .flex_none()
                        .w_full()
                        .rounded(px(9.))
                        .px(px(if width < 335. { 5. } else { 8. }))
                        .flex()
                        .items_center()
                        .gap(px(if width < 335. { 5. } else { 8. }))
                        .cursor_pointer()
                        .text_color(rgb(p.text_muted))
                        .text_size(px(11.))
                        .when(active, |r| {
                            r.font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text))
                        })
                        .border_1()
                        .border_color(rgba(0))
                        .focus_visible(move |r| r.border_color(rgb(p.focus_ring)))
                        .key_feedback(p, active, self.reduced, 9.)
                        .child(div().size(px(13.)).flex_none().when(active, |d| {
                            d.child(Icon::builtin(IconKind::Check, 13., p.accent).into_element())
                        }))
                        .child(badge(&song.provider, p))
                        .child(div().flex_1().min_w_0().truncate().child(text))
                        .when(width >= 610., |r| {
                            r.child(
                                div()
                                    .max_w(px(180.))
                                    .truncate()
                                    .text_size(px(10.))
                                    .child(levels),
                            )
                        })
                        .when(width >= 335. && song.duration > 0., |r| {
                            r.child(clock(song.duration))
                        })
                        .child(
                            Button::new(
                                id(format!("catalog:{index}:prefer:{version}")),
                                if preferred {
                                    phrase("取消首选", "Clear default")
                                } else {
                                    phrase("设为首选", "Set as default")
                                },
                            )
                            .variant(if preferred {
                                ButtonVariant::Tinted
                            } else {
                                ButtonVariant::Ghost
                            })
                            .selected(preferred)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                if prefer(s) {
                                    s.toggle_preferred_version(track.clone(), cx);
                                }
                            }))
                            .into_animated_element(p, m, self.reduced)
                            .block_mouse_except_scroll()
                            .flex_none()
                            .h(px(25.))
                            .px(px(8.))
                            .py(px(0.))
                            .text_size(px(11.)),
                        )
                        .when(group.versions.len() > 1 || self.is_split_version(&QueueTrack::Online(song.clone())), |r| {
                            r.child(self.split_button(
                                id(format!("catalog:{index}:split:{version}")),
                                QueueTrack::Online(song.clone()),
                                cx,
                            ))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            if current(s)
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
        let quality = online_qualities()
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
            let (label_width, wrap_width) = if crate::i18n::wide() { (570., 435.) } else { (500., 385.) };
            area = area.child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(p.text_muted))
                    .when(width >= label_width, |r| r.child(phrase("首选音质", "Preferred quality")))
                    .child(
                        ChipGroup::new(id(format!("catalog:quality:{index}")), phrase("首选音质", "Preferred quality"), quality)
                            .selection(ChipSelection::Single)
                            .compact(true)
                            .into_animated_element(p, m, self.reduced),
                    ),
            );
            h += if width < wrap_width { 68. } else { 36. };
        }
        let download = song.clone();
        let download_label = match self.download_badge(song) {
            Some("已下载") => phrase("重新下载", "Download again"),
            Some(_) => phrase("查看任务", "View task"),
            None => phrase("下载单曲", "Download"),
        };
        let album_source = song.clone();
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
                Button::new(id(format!("catalog:play:{index}")), phrase("播放", "Play"))
                    .variant(ButtonVariant::Tinted)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if generation == s.search_generation {
                            s.choose_search_result(SearchSelection::Online(index), cx)
                        }
                    }))
                    .into_animated_element(p, m, self.reduced),
            )
            .child(
                Button::new(id(format!("search:download-track:{index}")), download_label)
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        if s.search_generation == generation {
                            if s.download_badge(&download).is_some_and(|label|label!="已下载") {
                                s.open_download_center(w,cx)
                            } else {
                                s.download_online_track(download.clone(), cx)
                            }
                        }
                    }))
                    .into_animated_element(p, m, self.reduced),
            )
            .when_some(
                song.album_id.clone().filter(|v| !v.is_empty()),
                |r, album| {
                    r.child(
                        Button::new(id(format!("search:download-album:{index}")), phrase("下载专辑", "Download album"))
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                cx.stop_propagation();
                                if s.search_generation == generation {
                                    s.download_online_album(album_source.clone(), album.clone(), cx)
                                }
                            }))
                            .into_animated_element(p, m, self.reduced),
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
                                phrase("取消喜欢 · ", "Unlike on ")
                            } else {
                                phrase("喜欢到 ", "Like on ")
                            },
                            catalog::short(&song.provider)
                        ),
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if s.search_generation == generation {
                            if !s.login_confirmed {
                                s.close_search(cx);
                            }
                            s.toggle_platform_song(&online, cx);
                        }
                    }))
                    .into_animated_element(p, m, self.reduced),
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
        let narrow = if crate::i18n::wide() { 410. } else { 355. };
        h += if width < narrow {
            124.
        } else if width < 545. {
            84.
        } else {
            43.
        };
        (area.child(buttons), h)
    }
}

//! The date is typeset on the same glass as the controls. On expansion
//! the number glides inwards, making room for the station action.
use forma_ui::ControlFeedback as _;
use crate::i18n::text as t;
use super::*;
use crate::netease::discover::Purpose;
use crate::state::studio::{Pick, Report, Section, Selection};
use chrono::Datelike;
use gpui::point;
use std::sync::Arc;

mod recordings;

const SECTIONS: [Section; 5] = [
    Section::Today,
    Section::Saved,
    Section::Related,
    Section::Report,
    Section::Lists,
];
fn subtitle(text: impl Into<String>, p: ControlPalette) -> gpui::Div {
    div()
        .min_w_0()
        .truncate()
        .text_color(rgb(p.text_muted))
        .text_size(px(11.5))
        .child(text.into())
}
fn date_type(day: String, ink: u32, open: f32, travel: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, cx| {
            if !w.content_mask().bounds.intersects(&b) {
                return;
            }
            let width = f32::from(b.size.width);
            let height = f32::from(b.size.height);
            if width < 125. || height < 40. {
                return;
            }
            let progress = smooth_progress(open, 0.06, 0.91);
            let anchor = (height * 1.15 + 78.).min(width * 0.78).max(96.);
            let offset = lerp(width * 0.784, anchor, progress);
            let extent = (height * lerp(0.6, 0.62, progress))
                .min(width * 0.27)
                .min(137.);
            let center = [
                f32::from(b.origin.x) + offset,
                f32::from(b.origin.y) + height * (0.5 + 0.08 * (1. - travel)),
            ];
            letterpress::date(
                w,
                cx,
                &day,
                center,
                extent,
                (ink << 8) | lerp(197., 154., progress) as u32,
            );
        },
    )
    .absolute()
    .inset_0()
}

impl AppState {
    pub(super) fn show_studio(&mut self, section: Section, cx: &mut Context<Self>) {
        self.studio.section = section;
        self.studio.expanded_saved = None;
        self.studio.limit = 50;
        self.hub_playlist = None;
        self.hub_recommendations_scroll
            .set_offset(point(px(0.), px(0.)));
        self.studio_mix.jump_to(if self.reduced { 1. } else { 0. });
        self.studio_mix.retarget(1.);
        if self.page_owner() != Some(RECOMMENDATIONS) || !self.hub_page_open {
            self.open_canvas_page(RECOMMENDATIONS, cx);
        }
        cx.notify();
    }
    pub(super) fn studio_tabs(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let active = SECTIONS
            .iter()
            .position(|section| *section == self.studio.section)
            .unwrap_or(0);
        let wide = if crate::i18n::wide() { 620. } else { 520. };
        let labels = if width < wide {
            [t("今日", "Today"), t("收藏", "Saved"), t("相似", "Similar"), t("报告", "Stats"), t("歌单", "Lists")]
        } else {
            [t("今日推荐", "Daily picks"), t("本机收藏", "Favorites"), t("相似歌曲", "Similar tracks"), t("听歌报告", "Listening report"), t("推荐歌单", "Playlist picks")]
        };
        let filters = Tabs::new(
            "studio:section".into(),
            labels.map(str::to_owned).to_vec(),
            active,
            &self.focus.get("studio.sections", cx),
            move |s: &mut Self, i, _, cx| {
                if let Some(section) = SECTIONS.get(i) {
                    s.show_studio(*section, cx);
                }
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(p, self.metrics(), cx);
        div().w_full().flex_none().child(filters).into_any_element()
    }
    fn studio_cover(
        &self,
        width: f32,
        height: f32,
        open: f32,
        selection: Option<&Selection>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let section = self.studio.section;
        let now = chrono::Local::now();
        let day = now.format("%d").to_string();
        let (title, tag) = match section {
            Section::Saved => (
                t("本机收藏", "Favorites").to_owned(),
                selection.map_or_else(
                    || {
                        crate::ui_format!(
                            "{} 个收藏版本", "Saved versions · {}",
                            self.playlist_store.favorites.len() + self.saved_online().len()
                        )
                    },
                    |s| crate::ui_format!("{} 首 · {} 个版本", "Tracks {} · Versions {}", s.saved.len(), s.saved_version_count()),
                ),
            ),
            Section::Related => (
                selection
                    .and_then(|s| s.seed.as_ref())
                    .map_or(t("相似歌曲", "Similar tracks").into(), |p| p.title.clone()),
                selection
                    .and_then(|s| s.seed.as_ref())
                    .map_or(t("从正在听的歌出发", "Based on what’s playing").into(), |p| {
                        crate::ui_format!("从 {} 出发", "Inspired by {}", p.artist)
                    }),
            ),
            Section::Report => (
                t("听歌报告", "Listening report").into(),
                crate::ui_format!(
                    "最近 {} 天 · 本机记录", "Last {} days · On this device",
                    [7, 30, 365][self.studio.period.min(2)]
                ),
            ),
            _ => (
                t("今日推荐", "Daily picks").into(),
                if self.mixed_fm() {
                    crate::ui_format!("混合漫游 · {}", "Mix · {}", self.fm_caption())
                } else if self.sources.selection.added.is_empty() {
                    t("本地曲库与聆听偏好", "Your library and listening habits").into()
                } else {
                    crate::ui_format!(
                        "本地曲库  /  {} 个在线平台", "Library  /  Sources {}",
                        self.sources.selection.added.len()
                    )
                },
            ),
        };
        let p = self.palette();
        let expanded = open > 0.74;
        let is_day = section == Section::Today;
        let has_date = is_day && width >= 125. && height >= 40.;
        let inner = smooth_progress(open, 0.06, 0.90);
        let inset = lerp((width * 0.04).clamp(3., 21.), 4., inner);
        let font = (height * 0.23).min(width * 0.099).clamp(13., 34.);
        let measure = if has_date {
            (width * 0.57 - inset).min(lerp(width, height * 0.78 + 50., inner))
        } else {
            width - inset * 2.
        };
        let font = if crate::i18n::wide() && is_day {
            font.min((measure / 5.4).max(12.))
        } else {
            font
        };
        let gap = (height * 0.056).clamp(2., 11.);
        let stack = height > 45. && width > 129.;
        let detail = smooth_progress(open, 0.49, 0.97);
        let mut art = div()
            .relative()
            .overflow_hidden()
            .flex_none()
            .h(px(height))
            .w_full()
            .flex()
            .flex_col()
            .justify_center()
            .pl(px(inset))
            .gap(px(gap))
            .text_color(rgb(p.text))
            .when(has_date, |d| {
                d.child(date_type(
                    day,
                    p.text,
                    open,
                    self.studio_mix.value().clamp(0., 1.),
                ))
            })
            .when(stack && is_day, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(gap))
                        .child(
                            div()
                                .text_size(px((font * 0.49).clamp(10., 15.)))
                                .line_height(px((font * 0.57).clamp(13., 20.)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.text_muted))
                                .child(crate::i18n::month_weekday(
                                    now.month(), now.weekday().num_days_from_monday(),
                                )),
                        )
                        .when(width >= 210., |s| {
                            s.child(
                                div()
                                    .h(px(1.))
                                    .w(px((width * 0.078).min(42.)))
                                    .bg(color_alpha(p.text, 79)),
                            )
                        }),
                )
            })
            .child(
                div()
                    .max_w(px(measure.max(10.)))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(font))
                    .line_height(px(font * 1.28))
                    .child(title),
            )
            .when(
                stack && height > 78. && (!is_day || detail > 0.005 || self.mixed_fm()),
                |d| {
                    let alpha = if is_day && !self.mixed_fm() {
                        detail
                    } else {
                        1.
                    };
                    d.child(
                        div()
                            .max_w(px(measure.max(10.)))
                            .truncate()
                            .h(px(alpha * 18.))
                            .opacity(alpha)
                            .text_size(px(if width > 420. { 13. } else { 11. }))
                            .line_height(px(17.))
                            .text_color(rgb(p.text_muted))
                            .child(tag),
                    )
                },
            )
            .when(detail > 0.005, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(1.))
                        .bg(color_alpha(p.text, (34. * detail) as u32)),
                )
            });
        if expanded && width > 765. && section == Section::Today {
            let label = if self.mixed_fm() {
                t("停止补歌", "Stop adding")
            } else if self.studio.pending == Some(Purpose::Start) {
                t("取消加载", "Cancel")
            } else {
                t("混合漫游", "Play mix")
            };
            let motion = ReliefMotion::default();
            let content = div()
                .flex().items_center().gap(px(6.))
                .child(Icon::builtin(IconKind::Shuffle, 13., p.text)
                    .relief(motion.clone(), p).into_element())
                .child(motion.lettering(label, p.text, p));
            art = art.child(
                div()
                    .id("studio:art:roam")
                    .role(gpui::Role::Button)
                    .aria_label(label)
                    .tab_index(0)
                    .absolute()
                    .top(px((height - 31.) * 0.5))
                    .right(px(6.))
                    .cursor_pointer()
                    .rounded_full()
                    .h(px(31.))
                    .px(px(15.))
                    .text_color(rgb(p.text))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .flex()
                    .items_center()
                    .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.16)))
                    .relief_feedback(p, false, self.reduced, ReliefKind::Inscription, motion.clone())
                    .child(motion.wrap(content))
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.toggle_station(cx);
                    })),
            );
        }
        art
    }
    fn toggle_station(&mut self, cx: &mut Context<Self>) {
        if self.mixed_fm() {
            self.stop_personal_fm();
            self.studio.message = t("已停止补歌，当前队列仍会继续播放", "Stopped adding tracks. Your queue will keep playing.").into();
            cx.notify();
        } else if self.studio.pending == Some(Purpose::Start) {
            self.cancel_discovery(cx);
        } else if self.sources.selection.added.is_empty() {
            self.open_login(cx);
        } else {
            self.fetch_discovery(Purpose::Start, cx);
        }
    }
    pub(super) fn render_studio(
        &mut self,
        rect: [f32; 4],
        pad: f32,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let [_, _, w, h] = rect;
        let avail = (w - 2. * pad).max(20.);
        let card = self
            .canvas_frame(RECOMMENDATIONS, rect, cx)
            .flex()
            .flex_col()
            .p(px(pad));
        let content = smooth_progress(progress, 0.43, 0.96);
        let height = lerp(
            (h - 2. * pad).max(26.),
            (h * 0.232).clamp(66., 166.),
            smooth_progress(progress, 0., 0.72),
        );
        if content <= 0.005 {
            return card
                .child(self.studio_cover(avail, height, progress, None, cx))
                .into_any_element();
        }
        let selection = self.studio_selection();
        let mix = self.studio_mix.value().clamp(0., 1.);
        let section = self.studio.section;
        let rows = selection.rows(section);
        let toolbar = self.studio_actions(avail, &selection, rows, cx);
        let hero = self.studio_cover(avail, height, progress, Some(&selection), cx);
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .opacity(mix)
            .relative()
            .top(px(12. * (1. - mix)))
            .child(toolbar);
        if section == Section::Report {
            body = body.child(self.report_view(&selection.report, avail, cx));
        }
        if rows.is_empty() {
            body = body.child(div().py(px(12.)).child(subtitle(
                match section {
                    Section::Saved => t("在搜索结果或播放器点爱心，即可收藏到本机", "Tap the heart in search results or the player to save a favorite"),
                    Section::Related => t("暂时没有合适的曲目，试试查找同歌手作品", "No matches yet. Try more by this artist."),
                    Section::Report => t("开始听歌后，会在这里显示你的常听歌曲", "Your top tracks will appear here as you listen"),
                    _ => t("导入本地音乐，或从已添加的平台获取推荐", "Import music or get picks from your connected sources"),
                },
                self.palette(),
            )));
        } else {
            let cols = if avail > 912. { 2 } else { 1 };
            let limit = self.studio.limit.max(50).min(rows.len());
            let scroll = if progress > 0.99 {
                (-f32::from(self.hub_recommendations_scroll.offset().y)).max(0.)
            } else {
                0.
            };
            // Reports and expanded versions insert variable-height content.
            // Fixed-height sections reserve a full row even when its artwork,
            // labels and controls are far offscreen.
            let fixed_rows = section != Section::Report && self.studio.expanded_saved.is_none();
            #[cfg(test)]
            let fixed_rows = fixed_rows && !self.studio.draw_all_rows;
            let viewport = (h - 2. * pad - 53. * content).max(0.);
            let mut table = div().w_full().flex_none().flex().flex_col().gap(px(2.));
            for chunk in (0..limit).step_by(cols) {
                let mut line = div().flex().w_full().flex_none().gap(px(16.));
                let visible = !fixed_rows || row_might_show(chunk / cols, scroll, height, viewport);
                for i in chunk..chunk + cols {
                    if i < limit
                        && let Some(item) = rows.get(i)
                    {
                        line = line.child(self.studio_row(
                            i,
                            item,
                            selection.clone(),
                            (avail - 16. * (cols - 1) as f32) / cols as f32,
                            visible,
                            cx,
                        ));
                    } else {
                        line = line.child(div().flex_1());
                    }
                }
                table = table.child(line);
                if section == Section::Saved
                    && let Some(i) = self.studio.expanded_saved
                    && (chunk..chunk + cols).contains(&i)
                    && let Some(versions) = selection.saved_versions.get(&i)
                {
                    table =
                        table.child(self.saved_recording_panel(i, versions, &selection, avail, cx));
                }
            }
            body = body.child(table);
            if rows.len() > limit {
                body = body.child(
                    Button::new(
                        "studio:more".into(),
                        crate::ui_format!("显示更多 · 余 {} 首", "More · {} left", rows.len() - limit),
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.studio.limit = s.studio.limit.max(50) + 50;
                        cx.notify();
                    }))
                    .into_animated_element(self.palette(), self.metrics(), self.reduced),
                );
            }
        }
        card.gap(px(12. * content))
            .child(
                div()
                    .opacity(content)
                    .flex_none()
                    .h(px(41. * content))
                    .overflow_hidden()
                    .child(self.studio_tabs(avail, cx)),
            )
            .child(
                div()
                    .id("studio:scroll")
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .when(progress > 0.99, |d| {
                        d.overflow_y_scroll()
                            .track_scroll(&self.hub_recommendations_scroll)
                    })
                    .when(progress <= 0.99, |d| d.overflow_hidden())
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(hero)
                            .child(body.opacity(mix * content)),
                    ),
            )
            .into_any_element()
    }
    fn studio_actions(
        &self,
        width: f32,
        selection: &Arc<Selection>,
        items: &[Pick],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette();
        let m = self.metrics();
        let mut area = div().flex().flex_col().gap(px(7.)).w_full().flex_none();
        let mut actions = div().w_full().flex().items_center().flex_wrap().gap(px(7.));
        let section = self.studio.section;
        let playable = section != Section::Saved || selection.saved_unavailable < items.len();
        if !items.is_empty() && playable {
            let page = selection.clone();
            actions = actions.child(
                Button::new(
                    "studio:play".into(),
                    if section == Section::Report {
                        t("重听常听歌曲", "Replay top tracks")
                    } else {
                        t("播放全部", "Play all")
                    },
                )
                .leading_icon(IconSource::builtin(IconKind::Play), 12.)
                .variant(ButtonVariant::Primary)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.play_history_queue(page.queue(section, 0), cx);
                }))
                .into_animated_element(p, m, self.reduced),
            );
        }
        if section == Section::Report {
            actions = actions.child(
                ChipGroup::new(
                    "studio:report:range".into(),
                    t("统计周期", "Period"),
                    [t("7 天", "7 days"), t("30 天", "30 days"), t("365 天", "365 days")]
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| {
                            Chip::new(
                                name,
                                self.studio.period == i,
                                cx.listener(move |s: &mut Self, _: &ClickEvent, _, cx| {
                                    s.studio.period = i;
                                    s.show_studio(Section::Report, cx);
                                }),
                            )
                        })
                        .collect(),
                )
                .selection(ChipSelection::Single)
                .compact(true)
                .into_animated_element(p, m, self.reduced),
            );
        } else if section == Section::Saved {
            if playable {
                let page = selection.clone();
                actions = actions.child(
                    Button::new("studio:save-list".into(), t("存为歌单", "Save playlist"))
                        .variant(ButtonVariant::Tinted)
                        .disabled(!self.can_save_collection(cx))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.save_collection_playlist(page.queue(Section::Saved, 0), cx);
                        }))
                        .into_animated_element(p, m, self.reduced),
                );
            }
            actions = actions
                .child(
                    Button::new("studio:search".into(), t("搜索歌曲", "Search"))
                        .variant(ButtonVariant::Tinted)
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.open_search(cx);
                        }))
                        .into_animated_element(p, m, self.reduced),
                )
                .child(subtitle(
                    if selection.saved_unavailable > 0 {
                        crate::ui_format!(
                            "{} 首未添加音源，播放和存为歌单时会跳过", "Missing sources · {} skipped during playback and saving",
                            selection.saved_unavailable
                        )
                    } else if selection.saved_versions.is_empty() {
                        t("收藏仅保存在本机", "Favorites are stored on this device").into()
                    } else {
                        t("同一录音只播一次，展开版本可设置首选", "Each recording plays once. Expand versions to choose a preferred one.").into()
                    },
                    p,
                ));
        } else {
            let related = section == Section::Related;
            let artist = selection
                .seed
                .as_ref()
                .map_or(String::new(), |song| song.artist.trim().to_owned());
            let loading = self.studio.pending.is_some();
            let ready = !self.sources.selection.added.is_empty();
            let action = if loading {
                t("取消请求", "Cancel")
            } else if !ready {
                t("添加音乐源", "Add source")
            } else if related {
                t("查找同歌手作品", "More by artist")
            } else {
                t("获取平台推荐", "Get picks")
            };
            actions = actions.child(
                Button::new("studio:request".into(), action)
                    .variant(ButtonVariant::Tinted)
                    .disabled(!loading && related && artist.is_empty())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if loading {
                            s.cancel_discovery(cx);
                        } else if !ready {
                            s.open_login(cx);
                        } else {
                            s.fetch_discovery(
                                if related {
                                    Purpose::Related(artist.clone())
                                } else {
                                    Purpose::Update
                                },
                                cx,
                            );
                        }
                    }))
                    .into_animated_element(p, m, self.reduced),
            );
            if width <= 765. && !related {
                actions = actions.child(
                    Button::new(
                        "studio:roam".into(),
                        if self.mixed_fm() {
                            t("停止补歌", "Stop adding")
                        } else {
                            t("混合漫游", "Play mix")
                        },
                    )
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.toggle_station(cx)
                    }))
                    .into_animated_element(p, m, self.reduced),
                );
            }
            let msg = if loading {
                t("正在从已添加的平台选歌…", "Finding tracks from connected sources…").to_owned()
            } else if !self.studio.message.is_empty() {
                self.studio.message.clone()
            } else if related {
                t("参考歌手、专辑与本地声音分析", "Based on artist, album and local audio analysis").into()
            } else {
                crate::ui_format!("{} · 根据收藏与聆听记录排序", "{} · Ranked by likes and listening history", crate::i18n::tracks(items.len()))
            };
            actions = actions.child(subtitle(msg, p));
        }
        area = area.child(actions);
        area
    }
    fn studio_row(
        &self,
        index: usize,
        item: &Pick,
        page: Arc<Selection>,
        width: f32,
        visible: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let m = self.metrics();
        let section = self.studio.section;
        let track = item.track.clone();
        let available = item.available;
        let version_count = if section == Section::Saved {
            page.saved_versions.get(&index).map_or(1, Vec::len)
        } else {
            1
        };
        let mut row = div()
            .id(ElementId::Name(format!("studio:pick:{section:?}:{index}").into()))
            .role(gpui::Role::Button)
            .tab_index(0)
            .aria_label(format!(
                "{} {} · {}",
                if available { t("播放", "Play") } else { t("添加音源", "Add source") },
                item.title,
                item.artist
            ))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(9.))
            .rounded(px(13.))
            .h(px(57.))
            .px(px(8.))
            .cursor_pointer()
            .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
            .when(visible, |d| d.feedback_radius(p.accent, false, self.reduced, 13.))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                if available {
                    s.play_history_queue(page.queue(section, index), cx);
                } else {
                    s.open_login(cx);
                }
            }));
        if !visible {
            return row.into_any_element();
        }
        row = row.when(width > 480., |d| {
            d.child(
                div()
                    .w(px(21.))
                    .text_size(px(11.))
                    .font_family("Consolas")
                    .text_color(rgb(p.text_muted))
                    .child(format!("{:02}", index + 1)),
            )
        });
        if let Some(i) = item.local {
            row = row.child(self.shelf_sleeve(self.cover_of(i), Some(i), 39.));
        } else if let QueueTrack::Online(s) = &item.track {
            row = row
                .when(width >= 343., |d| {
                    d.child(self.song_sleeve(s, 39., index < 36))
                })
                .child(search_catalog::badge(&s.provider, p));
        }
        let save = if version_count > 1 {
            let expanded = self.studio.expanded_saved == Some(index);
            Button::new(
                ElementId::named_usize("studio:versions", index),
                if expanded {
                    t("收起版本", "Hide versions").into()
                } else {
                    crate::ui_format!("{version_count} 个版本", "{version_count} versions")
                },
            )
            .variant(if expanded {
                ButtonVariant::Tinted
            } else {
                ButtonVariant::Recessed
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.studio.expanded_saved = (!expanded).then_some(index);
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced)
            .aria_expanded(expanded)
            .block_mouse_except_scroll()
            .flex_none()
            .h(px(28.))
            .px(px(10.))
            .py(px(0.))
            .text_size(px(11.))
            .into_any_element()
        } else {
            self.studio_heart(format!("studio:love:{index}"), item, cx)
        };
        let desc = [
            item.artist.as_str(),
            if item.reason.is_empty() {
                &item.album
            } else {
                &item.reason
            },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   /   ");
        row.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .text_color(rgb(p.text))
                        .child(item.title.clone()),
                )
                .child(subtitle(desc, p)),
        )
        .when(item.duration > 0. && width > 390., |r| {
            r.child(subtitle(clock(item.duration), p))
        })
        .when(
            section == Section::Saved && self.is_split_version(&track),
            |r| {
                r.child(self.split_button(
                    ElementId::named_usize("studio:undo-split", index),
                    track.clone(),
                    cx,
                ))
            },
        )
        .child(save)
        .when(available && width > 440., |r| {
            r.child(self.queue_actions(
                format!("studio:queue:{index}"),
                move |s, place, cx| {
                    s.queue_track(track.clone(), place, cx);
                },
                cx,
            ))
        })
        .into_any_element()
    }
    fn report_view(&self, report: &Report, width: f32, _cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette();
        let mut area = div().w_full().flex_none().flex().flex_col().gap(px(11.));
        let time = if report.seconds < 3600. {
            crate::ui_format!("{:.0} 分钟", "{:.0} min", report.seconds / 60.)
        } else {
            crate::ui_format!("{:.1} 小时", "{:.1} hr", report.seconds / 3600.)
        };
        let mut stats = div().w_full().flex().flex_wrap().gap(px(8.));
        for (label, number) in [
            (t("收听时长", "Time played"), time),
            (t("不同歌曲", "Tracks"), report.unique.to_string()),
            (t("活跃天数", "Active days"), report.dates.to_string()),
            (
                t("完整播放", "Full plays"),
                format!("{} / {}", report.completed, report.count),
            ),
        ] {
            stats = stats.child(
                div()
                    .flex_1()
                    .min_w(px(if width < 530. { 105. } else { 115. }))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .rounded(px(13.))
                    .p(px(12.))
                    .bg(rgba((p.accent << 8) | 17))
                    .child(subtitle(label, p))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .text_size(px(if width < 630. { 18. } else { 24. }))
                            .child(number),
                    ),
            );
        }
        let mut bars = div().flex().w_full().gap(px(4.)).items_end().h(px(69.));
        let peak = report.hours.iter().copied().max().unwrap_or(0).max(1);
        for (hour, n) in report.hours.iter().enumerate() {
            bars = bars.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(3.))
                    .child(
                        div()
                            .w_full()
                            .h(px(3. + 45. * *n as f32 / peak as f32))
                            .rounded(px(4.))
                            .bg(rgba(
                                (p.accent << 8)
                                    | if *n == 0 {
                                        38
                                    } else if *n == peak {
                                        255
                                    } else {
                                        150
                                    },
                            )),
                    )
                    .child(
                        div()
                            .h(px(14.))
                            .text_color(rgb(p.text_muted))
                            .text_size(px(10.))
                            .child(if hour % if width < 550. { 6 } else { 3 } == 0 {
                                format!("{hour:02}")
                            } else {
                                String::new()
                            }),
                    ),
            );
        }
        let mut groups = div().flex().flex_wrap().w_full().gap(px(9.));
        for (title, rank) in [
            (t("常听歌手", "Top artists"), &report.artists),
            (t("音源分布", "Sources"), &report.providers),
            (t("本地曲风", "Local genres"), &report.styles),
        ] {
            if rank.is_empty() {
                continue;
            }
            let mut card = div()
                .flex_1()
                .min_w(px(165.))
                .p(px(13.))
                .rounded(px(13.))
                .bg(rgb(p.surface))
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(subtitle(title, p));
            for (name, n) in rank.iter().take(5) {
                card = card.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(p.text))
                        .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                        .child(subtitle(if *n == 1 { t("1 次", "1 play").to_owned() } else { crate::ui_format!("{n} 次", "{n} plays") }, p)),
                );
            }
            groups = groups.child(card);
        }
        area = area
            .child(stats)
            .child(subtitle(t("一天中的播放次数   /   本地时间", "Plays by hour   /   Local time"), p))
            .child(bars)
            .child(groups);
        let mut note = report
            .earliest
            .as_ref()
            .map_or(t("仅统计保留的本机记录", "Based on saved history on this device").to_string(), |date| {
                crate::ui_format!("本期最早记录 {date} · 仅统计保留的本机记录", "Since {date} · Based on local history")
            });
        if report.unknown > 0 {
            note += &crate::ui_format!(" · {} 条旧记录缺少时长", " · Missing durations in older history ({})", report.unknown);
        }
        area.child(subtitle(note, p))
    }
}

// Height 57, gap 2. The toolbar can wrap, so overscan its full height on
// the leading edge. A partly clipped card must still receive pointer events.
fn row_might_show(line: usize, offset: f32, header: f32, viewport: f32) -> bool {
    let top = header + line as f32 * 59. - offset;
    top < viewport + 59. && top + 57. + 256. > 0.
}

#[cfg(test)]
mod row_tests {
    use super::*;

    #[test]
    fn offscreen_previews_keep_a_row_on_either_side_of_a_scroll() {
        assert!(row_might_show(0, 0., 164., 450.));
        assert!(row_might_show(4, 0., 164., 450.));
        assert!(!row_might_show(8, 0., 164., 450.));
        assert!(!row_might_show(0, 1900., 164., 450.));
        for delta in [0., 37., 89., 186.] {
            for scroll in (0..1500).step_by(19) {
                for row in 0..30 {
                    let top = 164. + delta + row as f32 * 59. - scroll as f32;
                    if top < 450. && top + 57. > 0. {
                        assert!(row_might_show(row, scroll as f32, 164., 450.));
                    }
                }
            }
        }
    }
}

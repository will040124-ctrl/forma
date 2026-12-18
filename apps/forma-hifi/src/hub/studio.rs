//! The date is typeset on the same glass as the controls. On expansion
//! the number glides inwards, making room for the station action.
use super::*;
use crate::netease::discover::Purpose;
use crate::state::studio::{Pick, Report, Section, Selection};
use chrono::Datelike;
use gpui::point;
use std::sync::Arc;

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
        let labels = if width < 520. {
            ["今日", "收藏", "相似", "报告", "歌单"]
        } else {
            ["今日推荐", "本机收藏", "相似歌曲", "听歌报告", "推荐歌单"]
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
        let weekday = ["一", "二", "三", "四", "五", "六", "日"]
            [now.weekday().num_days_from_monday() as usize];
        let (title, tag) = match section {
            Section::Saved => (
                "本机收藏".to_owned(),
                format!(
                    "{} 首 · 仅保存在这台设备",
                    selection.map_or_else(
                        || self.playlist_store.favorites.len() + self.saved_online().len(),
                        |s| s.saved.len()
                    )
                ),
            ),
            Section::Related => (
                selection
                    .and_then(|s| s.seed.as_ref())
                    .map_or("相似歌曲".into(), |p| p.title.clone()),
                selection
                    .and_then(|s| s.seed.as_ref())
                    .map_or("从正在听的歌出发".into(), |p| {
                        format!("从 {} 出发", p.artist)
                    }),
            ),
            Section::Report => (
                "听歌报告".into(),
                format!(
                    "最近 {} 天 · 本机记录",
                    [7, 30, 365][self.studio.period.min(2)]
                ),
            ),
            _ => (
                "今日推荐".into(),
                if self.mixed_fm() {
                    format!("混合漫游 · {}", self.fm_caption())
                } else if self.sources.selection.added.is_empty() {
                    "本地曲库与聆听偏好".into()
                } else {
                    format!(
                        "本地曲库  /  {} 个在线平台",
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
                                .child(format!("{} 月   ·   周{}", now.month(), weekday)),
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
            art = art.child(
                div()
                    .id("studio:art:roam")
                    .absolute()
                    .top(px((height - 31.) * 0.5))
                    .right(px(6.))
                    .cursor_pointer()
                    .rounded_full()
                    .h(px(31.))
                    .px(px(15.))
                    .bg(rgba(p.elevation().cap_bg))
                    .text_color(rgb(p.text))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .hover(move |d| d.bg(rgba(p.elevation().cap_hover)))
                    .child(Icon::builtin(IconKind::Shuffle, 13., p.text).into_element())
                    .child(if self.mixed_fm() {
                        "停止补歌"
                    } else if self.studio.pending == Some(Purpose::Start) {
                        "取消加载"
                    } else {
                        "混合漫游"
                    })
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
            self.studio.message = "已停止补歌，当前队列仍会继续播放".into();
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
                    Section::Saved => "在搜索结果或播放器点爱心，即可收藏到本机",
                    Section::Related => "暂时没有合适的曲目，试试查找同歌手作品",
                    Section::Report => "开始听歌后，会在这里显示你的常听歌曲",
                    _ => "导入本地音乐，或从已添加的平台获取推荐",
                },
                self.palette(),
            )));
        } else {
            let cols = if avail > 912. { 2 } else { 1 };
            let limit = self.studio.limit.max(50).min(rows.len());
            let mut table = div().w_full().flex_none().flex().flex_col().gap(px(2.));
            for chunk in (0..limit).step_by(cols) {
                let mut line = div().flex().w_full().flex_none().gap(px(16.));
                for i in chunk..chunk + cols {
                    if let Some(item) = rows.get(i) {
                        line = line.child(self.studio_row(
                            i,
                            item,
                            selection.clone(),
                            (avail - 16. * (cols - 1) as f32) / cols as f32,
                            cx,
                        ));
                    } else {
                        line = line.child(div().flex_1());
                    }
                }
                table = table.child(line);
            }
            body = body.child(table);
            if rows.len() > limit {
                body = body.child(
                    Button::new(
                        "studio:more".into(),
                        format!("显示更多 · 余 {} 首", rows.len() - limit),
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.studio.limit = s.studio.limit.max(50) + 50;
                        cx.notify();
                    }))
                    .into_element(self.palette(), self.metrics()),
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
        if !items.is_empty() {
            let page = selection.clone();
            actions = actions.child(
                Button::new(
                    "studio:play".into(),
                    if section == Section::Report {
                        "重听常听歌曲"
                    } else {
                        "播放全部"
                    },
                )
                .leading_icon(IconSource::builtin(IconKind::Play), 12.)
                .variant(ButtonVariant::Primary)
                .pill()
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.play_history_queue(page.queue(section, 0), cx);
                }))
                .into_element(p, m),
            );
        }
        if section == Section::Report {
            actions = actions.child(
                ChipGroup::new(
                    "studio:report:range".into(),
                    "统计周期",
                    ["7 天", "30 天", "365 天"]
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
                .into_element(p, m),
            );
        } else if section == Section::Saved {
            actions = actions
                .child(
                    Button::new("studio:search".into(), "搜索歌曲")
                        .variant(ButtonVariant::Tinted)
                        .pill()
                        .on_click(cx.listener(|s, _, _, cx| {
                            cx.stop_propagation();
                            s.open_search(cx);
                        }))
                        .into_element(p, m),
                )
                .child(subtitle("爱心保存在本机，平台喜欢在搜索详情中单独设置", p));
        } else {
            let related = section == Section::Related;
            let artist = selection
                .seed
                .as_ref()
                .map_or(String::new(), |song| song.artist.trim().to_owned());
            let loading = self.studio.pending.is_some();
            let ready = !self.sources.selection.added.is_empty();
            let action = if loading {
                "取消请求"
            } else if !ready {
                "添加音乐源"
            } else if related {
                "查找同歌手作品"
            } else {
                "获取平台推荐"
            };
            actions = actions.child(
                Button::new("studio:request".into(), action)
                    .variant(ButtonVariant::Tinted)
                    .pill()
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
                    .into_element(p, m),
            );
            if width <= 765. && !related {
                actions = actions.child(
                    Button::new(
                        "studio:roam".into(),
                        if self.mixed_fm() {
                            "停止补歌"
                        } else {
                            "混合漫游"
                        },
                    )
                    .variant(ButtonVariant::Secondary)
                    .pill()
                    .on_click(cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.toggle_station(cx)
                    }))
                    .into_element(p, m),
                );
            }
            let msg = if loading {
                "正在从已添加的平台选歌…".to_owned()
            } else if !self.studio.message.is_empty() {
                self.studio.message.clone()
            } else if related {
                "参考歌手、专辑与本地声音分析".into()
            } else {
                format!("{} 首 · 根据收藏与聆听记录排序", items.len())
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
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let m = self.metrics();
        let section = self.studio.section;
        let track = item.track.clone();
        let mut row = div()
            .id(ElementId::named_usize("studio:pick", index))
            .role(gpui::Role::Button)
            .tab_index(0)
            .aria_label(format!("播放 {} · {}", item.title, item.artist))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(9.))
            .rounded(px(13.))
            .h(px(57.))
            .px(px(8.))
            .cursor_pointer()
            .hover(move |d| d.bg(rgb(p.surface_hover)))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.play_history_queue(page.queue(section, index), cx);
            }))
            .when(width > 480., |d| {
                d.child(
                    div()
                        .w(px(21.))
                        .text_size(px(11.))
                        .font_family("Consolas")
                        .text_color(rgb(p.text_muted))
                        .child(format!("{:02}", index + 1)),
                )
            });
        let save = if let Some(i) = item.local {
            let saved = self.is_local_track_favorite(i);
            row = row.child(self.shelf_sleeve(self.cover_of(i), Some(i), 39.));
            Button::new(
                ElementId::named_usize("studio:love", index),
                if saved {
                    "移出本机收藏"
                } else {
                    "加入本机收藏"
                },
            )
            .with_icon(
                IconSource::builtin(if saved {
                    IconKind::HeartFilled
                } else {
                    IconKind::Heart
                }),
                14.,
            )
            .variant(if saved {
                ButtonVariant::Tinted
            } else {
                ButtonVariant::Ghost
            })
            .square(true)
            .pill()
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                s.toggle_local_favorite(i, cx);
            }))
            .into_element(p, m)
            .size(px(29.))
            .flex_none()
            .into_any_element()
        } else if let QueueTrack::Online(s) = &item.track {
            row = row
                .when(width >= 343., |d| {
                    d.child(self.song_sleeve(s, 39., index < 36))
                })
                .child(search_catalog::badge(&s.provider, p));
            self.save_song_button(format!("studio:love:{index}"), s, cx)
        } else {
            div().into_any_element()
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
        .child(save)
        .when(width > 440., |r| {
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
            format!("{:.0} 分钟", report.seconds / 60.)
        } else {
            format!("{:.1} 小时", report.seconds / 3600.)
        };
        let mut stats = div().w_full().flex().flex_wrap().gap(px(8.));
        for (label, number) in [
            ("收听时长", time),
            ("不同歌曲", report.unique.to_string()),
            ("活跃天数", report.dates.to_string()),
            (
                "完整播放",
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
            ("常听歌手", &report.artists),
            ("音源分布", &report.providers),
            ("本地曲风", &report.styles),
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
                        .child(subtitle(format!("{n} 次"), p)),
                );
            }
            groups = groups.child(card);
        }
        area = area
            .child(stats)
            .child(subtitle("一天中的播放次数   /   本地时间", p))
            .child(bars)
            .child(groups);
        let mut note = report
            .earliest
            .as_ref()
            .map_or("仅统计保留的本机记录".to_string(), |date| {
                format!("本期最早记录 {date} · 仅统计保留的本机记录")
            });
        if report.unknown > 0 {
            note += &format!(" · {} 条旧记录缺少时长", report.unknown);
        }
        area.child(subtitle(note, p))
    }
}

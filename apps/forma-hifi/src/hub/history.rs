//! The queue and the history share one scroll surface. Keep the row snapshot
//! until a new playback starts instead of cloning titles on every animation frame.
use forma_ui::ControlFeedback as _;
use super::*;
use crate::state::HistoryRow;
use std::time::{Duration, Instant};

#[derive(Default)]
struct HistoryView {
    visible: bool,
    rows: Rc<Vec<(HistoryRow, String)>>,
    source: Vec<(HistoryRow, String)>,
    source_revision: Option<u64>,
    input: Option<gpui::Entity<forma_ui::SearchInput>>,
    query: String,
    revision: Option<u64>,
    days: Vec<String>,
    selected: Option<String>,
    seconds: f64,
    completed: usize,
    unknown: usize,
    confirm_until: Option<Instant>,
}
impl gpui::Global for HistoryView {}

fn local_time(seconds: u64) -> String {
    chrono::DateTime::from_timestamp(seconds as i64, 0)
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "0000-00-00 00:00".to_owned())
}

impl HistoryView {
    fn refresh(&mut self, state: &AppState) {
        if self.source_revision != Some(state.listening_revision()) {
            self.source = state
                .history_rows()
                .into_iter()
                .map(|row| {
                    let time = local_time(row.played_at);
                    (row, time)
                })
                .collect();
            self.source_revision = Some(state.listening_revision());
        }
        let mut rows: Vec<_> = self
            .source
            .iter()
            .filter(|(row, time)| {
                self.query.is_empty()
                    || row.artist.to_lowercase().contains(&self.query)
                    || row.title.to_lowercase().contains(&self.query)
                    || time.contains(&self.query)
            })
            .cloned()
            .collect();
        self.days = rows
            .iter()
            .map(|(_, time)| time[..10].to_string())
            .collect();
        self.days.sort_unstable_by(|a, b| b.cmp(a));
        self.days.dedup();
        if let Some(day) = &self.selected {
            if self.days.contains(day) {
                rows.retain(|(_, time)| time.starts_with(day));
            } else {
                self.selected = None;
            }
        }
        self.seconds = rows.iter().filter_map(|(r, _)| r.heard).sum();
        self.completed = rows.iter().filter(|(r, _)| r.complete).count();
        self.unknown = rows.iter().filter(|(r, _)| r.heard.is_none()).count();
        self.rows = Rc::new(rows);
        self.revision = Some(state.listening_revision());
        self.confirm_until = None;
    }
}

impl AppState {
    pub(super) fn show_history(&mut self, visible: bool, cx: &mut Context<Self>) {
        let owner = cx.entity().downgrade();
        let palette = self.palette();
        let input = visible.then(|| {
            cx.new(|cx| {
                let mut input = forma_ui::SearchInput::new(
                    "history:search".into(),
                    phrase("搜歌手、歌名或时间", "Artist, song or time"),
                    palette,
                    cx,
                );
                input.set_on_change(move |text, _, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        let view = cx.global_mut::<HistoryView>();
                        view.query = text.trim().to_lowercase();
                        view.selected = None;
                        view.revision = None;
                        this.hub_queue_scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(gpui::point(px(0.), px(0.)));
                        cx.notify();
                    });
                });
                input
            })
        });
        cx.set_global(HistoryView {
            input,
            visible,
            ..Default::default()
        });
        self.hub_queue_scroll
            .0
            .borrow()
            .base_handle
            .set_offset(gpui::point(px(0.), px(0.)));
        cx.notify();
    }

    pub(super) fn history_visible(&self, cx: &gpui::App) -> bool {
        cx.try_global::<HistoryView>().is_some_and(|v| v.visible)
    }

    pub(crate) fn history_search_input<'a>(
        &self,
        cx: &'a gpui::App,
    ) -> Option<&'a gpui::Entity<forma_ui::SearchInput>> {
        if self.page_owner() != Some(0) || self.search_open {
            return None;
        }
        cx.try_global::<HistoryView>()?.input.as_ref()
    }

    pub(super) fn render_history(
        &mut self,
        rect: [f32; 4],
        pad: f32,
        title_size: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let metrics = self.metrics();
        let reduced = self.reduced;
        if cx.global::<HistoryView>().revision != Some(self.listening_revision()) {
            cx.global_mut::<HistoryView>().refresh(self);
        }
        let view = cx.global::<HistoryView>();
        let rows = view.rows.clone();
        let confirm = view.confirm_until.is_some_and(|end| end > Instant::now());
        let count = rows.len();
        let selected = view.selected.clone();
        let searching = !view.query.is_empty();
        let live = self.history_live();
        let extra = live
            .and_then(|(id, seconds)| {
                rows.iter()
                    .find(|(row, _)| row.id == id)
                    .map(|(row, _)| seconds - row.heard.unwrap_or_default())
            })
            .unwrap_or_default();
        let mut summary = crate::ui_format!(
            "{} 次 · 完整 {} · 试听 {} · {}", "{} plays · {} full · {} partial · {}",
            count,
            view.completed,
            count - view.completed - view.unknown,
            clock(view.seconds + extra)
        );
        if view.unknown > 0 {
            summary.push_str(&crate::ui_format!(" · 旧记录 {} 次时长未知", " · {} older plays with unknown duration", view.unknown));
        }
        let mut dates = div()
            .id("history:dates")
            .flex()
            .items_center()
            .gap(px(5.))
            .overflow_x_scroll()
            .min_w_0()
            .flex_1();
        // Show adjacent days around the selection without creating thousands of elements.
        let offset = view
            .days
            .iter()
            .position(|day| Some(day) == selected.as_ref())
            .unwrap_or_default()
            .saturating_sub(3);
        for day in
            std::iter::once(None).chain(view.days.iter().skip(offset).take(10).cloned().map(Some))
        {
            let label = day.as_deref().unwrap_or(phrase("全部", "All"));
            dates = dates.child(
                collection_filter_chip(
                    format!("history:day:{label}"),
                    label,
                    selected == day,
                    true,
                    p,
                    reduced,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let view = cx.global_mut::<HistoryView>();
                    view.selected = day.clone();
                    view.revision = None;
                    this.hub_queue_scroll
                        .0
                        .borrow()
                        .base_handle
                        .set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                })),
            );
        }
        let input = view.input.clone().unwrap();
        input.update(cx, |input, cx| {
            input.set_palette(p, cx);
            input.set_surface(self.surfaces.get(SurfaceTarget::Queue), reduced, cx);
            input.set_placeholder(phrase("搜歌手、歌名或时间", "Artist, song or time"), cx);
            input.set_width((rect[2] * 0.35).clamp(160., 300.), cx);
        });
        let replay = rows.clone();
        let paused = self.history_paused();
        let header = div()
            .flex()
            .items_center()
            .w_full()
            .gap(px(8.))
            .when(rect[2] >= 520., |d| {
                d.child(Icon::builtin(IconKind::Playlist, title_size * 0.86, p.text).into_element())
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .text_size(px(title_size))
                    .text_color(rgb(p.text))
                    .child(phrase("最近播放", "Recently played")),
            )
            .child(
                Button::new("history:queue".into(), phrase("回到队列", "Queue"))
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.show_history(false, cx)
                    }))
                    .into_animated_element(p, metrics, reduced),
            )
            .child(
                Button::new(
                    "history:pause".into(),
                    if paused {
                        phrase("恢复记录", "Resume history")
                    } else {
                        phrase("暂停记录", "Pause history")
                    },
                )
                .variant(ButtonVariant::Secondary)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_history(cx);
                }))
                .into_animated_element(p, metrics, reduced),
            )
            .when(count > 0, |bar| {
                bar.child(
                    Button::new(
                        "history:clear".into(),
                        if confirm {
                            phrase("确认全清", "Confirm clear")
                        } else {
                            phrase("清空全部", "Clear all")
                        },
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if cx
                            .global::<HistoryView>()
                            .confirm_until
                            .is_some_and(|end| end > Instant::now())
                        {
                            this.clear_history(cx);
                            cx.global_mut::<HistoryView>().confirm_until = None;
                        } else {
                            cx.global_mut::<HistoryView>().confirm_until =
                                Some(Instant::now() + Duration::from_secs(4));
                            cx.spawn(async move |view, cx| {
                                cx.background_executor().timer(Duration::from_secs(4)).await;
                                let _ = view.update(cx, |_, cx| cx.notify());
                            })
                            .detach();
                        }
                        cx.notify();
                    }))
                    .into_animated_element(p, metrics, reduced),
                )
            });
        let list = uniform_list(
            "history:list",
            count,
            cx.processor(move |_, visible: Range<usize>, _, cx| {
                visible
                    .filter_map(|i| {
                        let (row, time) = rows.get(i)?;
                        let seconds = live
                            .filter(|(id, _)| *id == row.id)
                            .map(|(_, v)| v)
                            .or(row.heard);
                        let status = match seconds {
                            None => phrase("旧记录", "Older play").into(),
                            Some(v) => format!(
                                "{} · {}",
                                if row.complete { phrase("完整", "Full") } else { phrase("试听", "Partial") },
                                clock(v)
                            ),
                        };
                        let id = row.id;
                        Some(
                            div()
                                .id(ElementId::Name(format!("history:{id}").into()))
                                .role(gpui::Role::Button)
                                .aria_label(crate::ui_format!("重新播放 {}", "Play {} again", row.title))
                                .tab_index(0)
                                .cursor_pointer()
                                .h(px(49.))
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .px(px(10.))
                                .rounded(px(RadiusScale::CONTROL))
                                .focus_visible(move |s| s.bg(rgb(p.focus_ring).opacity(0.15)))
                                .feedback_radius(p.accent, false, reduced, RadiusScale::CONTROL)
                                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    s.replay_history(id, cx);
                                }))
                                .child(
                                    Icon::builtin(IconKind::Play, 13., p.text_muted).into_element(),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(13.5))
                                                .text_color(rgb(p.text))
                                                .child(row.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.5))
                                                .text_color(rgb(p.text_muted))
                                                .child(row.artist.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(p.text_muted))
                                        .flex()
                                        .flex_col()
                                        .child(status)
                                        .child(time.clone()),
                                )
                                .child(
                                    Button::new(
                                        ElementId::Name(format!("history:delete:{id}").into()),
                                        phrase("删除", "Delete"),
                                    )
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.delete_history(id, cx);
                                    }))
                                    .into_animated_element(p, metrics, reduced)
                                    .block_mouse_except_scroll(),
                                )
                                .into_any_element(),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.hub_queue_scroll)
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .flex_1()
        .min_h_0()
        .w_full();
        self.canvas_frame(0, rect, cx)
            .child(
                div()
                    .size_full()
                    .p(px(pad))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(header)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(input)
                            .child(dates),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(rgb(p.text_muted))
                                    .text_size(px(12.))
                                    .child(summary),
                            )
                            .when(count > 0 && selected.is_some(), |bar| {
                                bar.child(
                                    Button::new("history:day-replay".into(), phrase("替换队列并重播", "Replace queue and replay"))
                                        .variant(ButtonVariant::Secondary)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.replay_history_set(
                                                &replay
                                                    .iter()
                                                    .map(|(r, _)| r.id)
                                                    .collect::<Vec<_>>(),
                                                cx,
                                            );
                                        }))
                                        .into_animated_element(p, metrics, reduced).occlude(),
                                )
                            }),
                    )
                    .when(count == 0, |parent| {
                        parent.child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(12.))
                                .text_size(px(13.))
                                .text_color(rgb(p.text_muted))
                                .child(
                                    Icon::builtin(IconKind::Playlist, 30., p.text_muted)
                                        .into_element(),
                                )
                                .child(if paused {
                                    phrase("记录已暂停", "History paused")
                                } else if selected.is_some() || searching {
                                    phrase("没有匹配的播放记录", "No matching plays")
                                } else {
                                    phrase("播放过的曲目会出现在这里", "Your listening history will appear here")
                                }),
                        )
                    })
                    .when(count > 0, |parent| parent.child(list)),
            )
            .into_any_element()
    }
}

#[test]
fn history_day_matches_local_clock() {
    assert_eq!(local_time(1_700_000_000).len(), 16);
}

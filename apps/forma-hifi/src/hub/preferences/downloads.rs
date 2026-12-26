//! Offline music and task controls share the settings card's scroll and palette.
use super::*;
use crate::catalog::short;
use crate::downloads::{
    Action, Active, Batch, Filter, Folder, Naming, Options, Phase, Progress, Status, Target, Task,
    View, checkpoint::Saved,
};
use crate::library_mgr::format_bytes;
use crate::netease::transfer_message;
use crate::offline::Item;

mod filters;

fn title(p: ControlPalette, text: impl Into<String>) -> gpui::Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.text))
        .truncate()
        .child(text.into())
}

fn attention(task: &Task) -> bool {
    match &task.phase {
        Phase::Paused | Phase::Failed(_) => true,
        Phase::Done(done) => done.partial(),
        _ => false,
    }
}
fn estimate(seconds: u64) -> String {
    match seconds {
        0..=59 => crate::ui_format!("{seconds} 秒", "{seconds}s"),
        60..=3599 => crate::ui_format!("{} 分 {:02} 秒", "{}m {:02}s", seconds / 60, seconds % 60),
        3600..=86399 => crate::ui_format!(
            "{} 小时 {} 分",
            "{}h {}m",
            seconds / 3600,
            seconds / 60 % 60
        ),
        _ => tr("一天以上", "Over a day").to_owned(),
    }
}

fn fraction(bytes: u64, total: u64) -> (u64, f32) {
    let total = total.max(1);
    let bytes = bytes.min(total);
    let percent = ((bytes as u128 * 100) / total as u128) as u64;
    (percent, bytes as f32 / total as f32)
}

fn transfer_status(pg: &Progress, width: f32) -> (String, Option<f32>) {
    let mut fields = vec![if pg.label.is_empty() {
        tr("正在准备", "Preparing").to_owned()
    } else {
        transfer_message(&pg.label).to_owned()
    }];
    if pg.parts > 1 {
        fields.push(format!("{}/{}", pg.part, pg.parts));
    }
    let total = pg.total.filter(|n| *n > 0);
    let bar = total.map(|n| {
        let (shown, value) = fraction(pg.received, n);
        fields.push(format!("{shown}%"));
        value
    });
    if let Some(n) = total.filter(|_| width >= 570.) {
        fields.push(format!(
            "{} / {}",
            format_bytes(pg.received),
            format_bytes(n)
        ));
    } else if pg.received > 0 && (total.is_none() || pg.rate.is_none() || width >= 485.) {
        fields.push(format_bytes(pg.received));
    }
    if let Some(speed) = pg.rate.filter(|_| total.is_none_or(|n| n > pg.received)) {
        if speed == 0 {
            fields.push(tr("等待数据", "Waiting for data").to_owned());
        } else {
            fields.push(format!("{}/s", format_bytes(speed)));
            if let Some(n) = total.filter(|_| width >= 690.) {
                let hint = if pg.parts > 1 {
                    tr("本首约", "Track ETA")
                } else {
                    tr("剩余约", "ETA")
                };
                fields.push(format!(
                    "{hint} {}",
                    estimate((n - pg.received).div_ceil(speed))
                ));
            }
        }
    }
    if width >= 735. && pg.parts > 1 && !pg.track.is_empty() {
        fields.push(pg.track.clone());
    }
    (fields.join(" · "), bar)
}

fn saved_status(status: &str, saved: &Saved, width: f32) -> (String, f32) {
    let (percent, bar) = fraction(saved.bytes, saved.total);
    let mut fields = vec![status.to_owned()];
    if saved.parts > 1 {
        fields.push(format!("{}/{}", saved.part, saved.parts));
    }
    fields.push(format!("{percent}%"));
    if width >= 530. {
        fields.push(crate::ui_format!(
            "已保留 {} / {}",
            "Saved {} / {}",
            format_bytes(saved.bytes),
            format_bytes(saved.total)
        ));
    } else {
        fields.push(format_bytes(saved.bytes));
    }
    (fields.join(" · "), bar)
}

fn row(p: ControlPalette) -> gpui::Div {
    div()
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(11.))
        .border_b_1()
        .border_color(rgba(p.elevation().hairline))
}

fn track_mark(provider: &str, p: ControlPalette) -> gpui::Div {
    let color = crate::music_sources::find(provider).map_or(p.text_muted, |entry| entry.color);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
        .child(note(p, short(provider)))
}

impl AppState {
    pub(super) fn download_preferences(
        &mut self,
        width: f32,
        p: ControlPalette,
        m: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.offline.items.len();
        let queued = self
            .downloads
            .tasks
            .iter()
            .filter(|t| matches!(t.phase, Phase::Queued))
            .count();
        let pending = self.downloads.tasks.iter().filter(|t| attention(t)).count();
        let running = self.downloads.active.len();
        let totals = crate::ui_format!(
            "{count} 首离线 · {}",
            "{count} offline · {}",
            format_bytes(self.offline.bytes)
        );
        let idle = running == 0 && queued == 0 && pending == 0;
        let mut state = if running > 0 {
            crate::ui_format!(
                "{running} 项下载中 · {} 项等待",
                "{running} active · {} queued",
                queued.saturating_sub(running)
            )
        } else if queued > 0 {
            crate::ui_format!("{queued} 项等待下载", "{queued} queued")
        } else if pending > 0 {
            crate::ui_format!("{pending} 项需处理", "{pending} need attention")
        } else {
            totals.clone()
        };
        let rate = self
            .downloads
            .active
            .iter()
            .filter(|a| a.stopping.is_none())
            .filter_map(|a| a.progress.rate)
            .fold(0u64, u64::saturating_add);
        if rate > 0 {
            state.push_str(&format!(" · {}/s", format_bytes(rate)));
        }
        let switch = PillSwitch::new(
            "downloads:local-first".into(),
            self.downloads.prefer_local,
            &self.focus.get("downloads.prefer", cx),
        )
        .label(tr("优先播放离线版本", "Prefer offline copies"))
        .reduced_motion(self.reduced)
        .on_toggle(|s: &mut Self, on, _, cx| s.set_prefer_downloaded(on, cx))
        .into_element(p, m, cx);
        let destination = self.library_dir.clone();
        let directory = Button::new(
            "downloads:directory".into(),
            tr("定位下载曲库", "Open downloads folder"),
        )
        .variant(ButtonVariant::Tinted)
        .with_icon(IconSource::builtin(IconKind::Folder), 18.)
        .square(true)
        .on_click(cx.listener(move |s, _, _, cx| {
            if destination.is_dir() {
                cx.reveal_path(&destination);
            } else {
                s.show_toast(
                    tr("请先添加可用的曲库目录", "Add a library folder first"),
                    s.palette().error,
                    cx,
                );
            }
        }))
        .into_animated_element(p, m, self.reduced)
        .aria_description(self.library_dir.display().to_string())
        .flex_none();
        let overview = column()
            .gap(px(2.))
            .child(title(p, state).font_weight(FontWeight::MEDIUM))
            .when(!idle || width >= 480., |d| {
                let path = self.library_dir.display();
                let detail = if idle {
                    path.to_string()
                } else if width < 660. {
                    totals
                } else {
                    format!("{totals}  ·  {path}")
                };
                d.child(note(p, detail).truncate().text_ellipsis_middle())
            });
        let stack = width < if crate::i18n::wide() { 490. } else { 360. };
        let low = self.vh < 520.;
        let short = low && width >= if crate::i18n::wide() { 508. } else { 424. };
        let toggle = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .child(note(
                p,
                if width < 470. || (short && width < 590.) {
                    tr("本地优先", "Prefer local")
                } else {
                    tr("优先播放离线版本", "Prefer offline copies")
                },
            ))
            .child(switch)
            .when(stack, |d| d.justify_between());
        let mut page = column()
            .w_full()
            .gap(px(if low || width < 480. { 6. } else { 14. }));
        let mut toggle = Some(toggle);
        let mut toolbar = actions();
        if short {
            // The compact header drops the summary, never the folder action.
            toolbar = toolbar.child(directory);
        } else {
            page = page.child(self.pref_row("summary", cx).child(
                div()
                    .flex()
                    .gap(px(10.))
                    .w_full()
                    .when(stack, |d| d.flex_col().gap(px(5.)))
                    .when(!stack, |d| d.items_center().justify_between())
                    .child(
                        div().min_w_0().flex().gap(px(11.)).items_center()
                            .child(directory)
                            .child(overview),
                    )
                    .children(toggle.take()),
            ));
        }
        if let Some(error) = &self.downloads.error {
            page = page.child(note(p, transfer_message(error)).text_color(rgb(p.error)));
        }
        let view = self.downloads.view;
        let tabs = Tabs::new(
            "downloads:view".into(),
            vec![
                tr("下载任务", "Queue").into(),
                if pending == 0 {
                    tr("需处理", "Review").into()
                } else {
                    crate::ui_format!("需处理 {pending}", "Review · {pending}")
                },
                tr("离线音乐", "Offline").into(),
            ],
            match view {
                View::Tasks => 0,
                View::Attention => 1,
                View::Local => 2,
            },
            &self.focus.get("downloads.view", cx),
            |s: &mut Self, i, _, cx| {
                s.downloads.view = [View::Tasks, View::Attention, View::Local][i];
                s.downloads.scope.status = Status::All;
                s.downloads.limit = 50;
                s.settings_scroll().set_offset(Default::default());
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let search = self.download_search(width, p, cx);
        let local = if view == View::Local {
            self.matching_offline()
        } else {
            Vec::new()
        };
        let mut counts = [0usize; Status::VALUES.len()];
        let mut tasks: Vec<_> = self
            .downloads
            .tasks
            .iter()
            .filter(|t| self.downloads.matches_search(t))
            .filter(|t| {
                let status = self.downloads.status(t);
                counts[Status::All as usize] += 1;
                counts[status as usize] += 1;
                self.downloads.scope.status == Status::All || self.downloads.scope.status == status
            })
            .collect();
        let active = self
            .downloads
            .active
            .iter()
            .find(|a| tasks.iter().any(|t| t.id == a.id));
        let filtered = if view == View::Local {
            self.downloads.filter != Filter::All || !self.downloads.scope.query.is_empty()
        } else {
            self.downloads.scope.filtered() || view == View::Attention
        };
        let action_count = |action| {
            tasks
                .iter()
                .filter(|task| self.downloads.actionable(action, task))
                .count()
        };
        if view == View::Local {
            toolbar = toolbar
                .child(
                    Button::new(
                        "downloads:play-all".into(),
                        if filtered {
                            tr("播放结果", "Play matches")
                        } else {
                            tr("播放全部", "Play all")
                        },
                    )
                    .variant(ButtonVariant::Elevated)
                    .leading_icon(IconSource::builtin(IconKind::Play), 13.)
                    .disabled(local.is_empty())
                    .on_click(cx.listener(|s, _, _, cx| s.play_offline_from(None, cx)))
                    .into_animated_element(p, m, self.reduced),
                )
                .child(
                    Button::new(
                        "downloads:rescan".into(),
                        if self.scan_rx.is_some() {
                            tr("扫描中", "Scanning")
                        } else {
                            tr("重新扫描", "Rescan")
                        },
                    )
                    .leading_icon(IconSource::builtin(IconKind::Refresh), 13.)
                    .disabled(self.scan_rx.is_some())
                    .on_click(cx.listener(|s, _, _, cx| s.rescan_library(cx)))
                    .into_animated_element(p, m, self.reduced),
                );
        } else {
            if !filtered {
                toolbar = toolbar.child(
                    Button::new("downloads:saved".into(), tr("下载收藏", "Save favorites"))
                        .leading_icon(IconSource::builtin(IconKind::Heart), 13.)
                        .variant(if tasks.is_empty() { ButtonVariant::Elevated } else { ButtonVariant::Tinted })
                        .on_click(cx.listener(|s, _, _, cx| s.download_saved(cx)))
                        .into_animated_element(p, m, self.reduced),
                );
            }
            for (action, id, label) in [
                (Batch::Pause, "downloads:pause", tr("暂停", "Pause")),
                (Batch::Resume, "downloads:resume", tr("继续", "Resume")),
                (
                    Batch::Retry,
                    "downloads:retry",
                    tr("重试失败", "Retry failed"),
                ),
            ] {
                let n = action_count(action);
                if n == 0 {
                    continue;
                }
                toolbar = toolbar.child(
                    Button::new(id.into(), format!("{label} · {n}"))
                        .on_click(cx.listener(move |s, _, _, cx| s.batch_downloads(action, cx)))
                        .into_animated_element(p, m, self.reduced),
                );
            }
            let clear = action_count(Batch::Clear);
            if clear > 0 {
                toolbar = toolbar.child(
                    Button::new(
                        "downloads:clear".into(),
                        crate::ui_format!("清理记录 · {clear}", "Clear records · {clear}"),
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|s, _, _, cx| s.clear_download_history(cx)))
                    .into_animated_element(p, m, self.reduced),
                );
            }
        }
        if view == View::Tasks {
            toolbar = toolbar.child(
                Button::new("downloads:settings".into(), tr("下载设置", "Download settings"))
                    .variant(ButtonVariant::Secondary)
                    .trailing_icon(IconSource::builtin(if self.downloads.show_options {
                        IconKind::ChevronUp
                    } else {
                        IconKind::ChevronDown
                    }))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.downloads.show_options = !s.downloads.show_options;
                        cx.notify();
                    }))
                    .into_animated_element(p, m, self.reduced)
                    .aria_expanded(self.downloads.show_options)
                    .px(px(9.))
                    .py(px(5.)),
            );
        }
        let tab_width = if crate::i18n::wide() { 300. } else { 284. };
        let tabs = div().flex_none().w(px(width.min(tab_width))).child(tabs);
        let top_active = short && view == View::Tasks && active.is_some();
        if short {
            page = page.child(self.pref_row("view", cx).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(tabs)
                    .children(toggle),
            ));
            if top_active
                && let Some(task) = self
                    .downloads
                    .tasks
                    .iter()
                    .find(|t| active.is_some_and(|a| a.id == t.id))
            {
                page = page.child(self.pref_row("active", cx)
                    .child(self.download_row(task, active, width, cx)));
            }
            page = page.child(self.pref_row("toolbar", cx).child(toolbar));
        } else {
            page = page.child(self.pref_row("view", cx).child(
                actions()
                    .w_full()
                    .justify_between()
                    .gap(px(10.))
                    .child(tabs)
                    .child(toolbar.flex_none().max_w_full()),
            ));
        }
        if view == View::Tasks {
            let mut settings = actions();
            let albums = action_count(Batch::CheckAlbums);
            if albums > 0 {
                settings = settings.child(
                    Button::new(
                        "downloads:verify".into(),
                        crate::ui_format!("检查并补全专辑 · {albums}", "Check albums · {albums}"),
                    )
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|s, _, _, cx| s.batch_downloads(Batch::CheckAlbums, cx)))
                    .into_animated_element(p, m, self.reduced)
                    .px(px(9.))
                    .py(px(5.)),
                );
            }
            let (mut bytes, mut unknown) = (0u64, 0usize);
            for task in tasks
                .iter()
                .filter(|t| matches!(t.phase, Phase::Queued | Phase::Paused))
            {
                match task.spec.estimate(self.downloads.running(task.id)) {
                    Some(size) => bytes = bytes.saturating_add(size),
                    None => unknown += 1,
                }
            }
            if bytes > 0 || unknown > 0 {
                let mut summary = if bytes > 0 {
                    crate::ui_format!("预计入库约 {}", "Estimated size · {}", format_bytes(bytes))
                } else {
                    String::new()
                };
                if unknown > 0 {
                    if !summary.is_empty() {
                        summary.push_str(" · ");
                    }
                    summary.push_str(&crate::ui_format!(
                        "{unknown} 项大小待定",
                        "Size unknown · {unknown}"
                    ));
                }
                settings = settings.child(note(p, summary));
            }
            if albums > 0 || bytes > 0 || unknown > 0 {
                page = page.child(self.pref_row("verify", cx).child(settings));
            }
            if self.downloads.show_options {
                page = page.child(entrance(
                    "prefs:download-options",
                    self.download_options(width, p, cx),
                    self.reduced,
                ));
            }
        }
        if let Some(input) = search {
            let len = if view == View::Local {
                local.len()
            } else {
                tasks.len()
            };
            page = page.child(self.download_filters(input, p, counts, len, cx));
        }
        let mut rows = column().gap(px(0.)).w_full();
        let total;
        if view == View::Local {
            total = local.len();
            if count > 0 || self.downloads.filter != Filter::All {
                let mut filters = vec![
                    (Filter::All, tr("全部", "All")),
                    (Filter::Favorites, tr("已收藏", "Favorites")),
                ];
                if self.downloads.filter == Filter::Duplicates
                    || self.offline.items.iter().any(|i| self.offline.duplicate(i))
                {
                    filters.push((Filter::Duplicates, tr("重复版本", "Duplicates")));
                }
                for p in crate::music_sources::CATALOG {
                    if self.offline.items.iter().any(|i| i.provider == p.id) {
                        filters.push((Filter::Provider(p.id), p.display_short()));
                    }
                }
                if self.offline.items.iter().any(|item| item.id.is_none())
                    || self.downloads.filter == Filter::Unlinked
                {
                    filters.push((Filter::Unlinked, tr("未关联", "Unlinked")));
                }
                let mut group = actions();
                for (filter, name) in filters {
                    // A rescan can insert the duplicates group ahead of an
                    // existing source. Keep focus and feedback on its ID.
                    let key = match filter {
                        Filter::All => "all",
                        Filter::Favorites => "favorites",
                        Filter::Duplicates => "duplicates",
                        Filter::Unlinked => "unlinked",
                        Filter::Provider(id) => id,
                    };
                    group = group.child(
                        collection_filter_chip(
                            format!("downloads:filter:{key}"),
                            name,
                            filter == self.downloads.filter,
                            true,
                            p,
                            self.reduced,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.downloads.filter = filter;
                            s.downloads.limit = 50;
                            s.settings_scroll().set_offset(Default::default());
                            cx.notify();
                        })),
                    );
                }
                page = page.child(self.pref_row("local-filters", cx).child(group));
            }
            for (index, item) in local.into_iter().take(self.downloads.limit).enumerate() {
                rows = rows.child(self.pref_row(&format!("local-{index}"), cx)
                    .child(self.offline_row(item, width, cx)));
            }
        } else {
            tasks.sort_by_key(|t| {
                if let Some(a) = self.downloads.running(t.id) {
                    (0, a.run)
                } else if matches!(t.phase, Phase::Queued | Phase::Paused) {
                    (1, 0)
                } else if attention(t) {
                    (2, u64::MAX - t.id)
                } else {
                    (3, u64::MAX - t.id)
                }
            });
            total = tasks.len();
            for (index, task) in tasks
                .into_iter()
                .take(self.downloads.limit)
                .skip(usize::from(top_active))
                .enumerate()
            {
                rows = rows.child(self.pref_row(&format!("task-{index}"), cx)
                    .child(self.download_row(task, self.downloads.running(task.id), width, cx)));
            }
        }
        if total == 0 {
            let (icon, heading, body) = match view {
                _ if !self.downloads.scope.query.is_empty()
                    || view != View::Local && self.downloads.scope.filtered() =>
                {
                    (
                        IconKind::Filter,
                        tr("没有匹配的结果", "No matches"),
                        tr(
                            "更换关键词或重置筛选条件。",
                            "Try another search or reset the filters.",
                        ),
                    )
                }
                View::Tasks => (
                    IconKind::Download,
                    tr("还没有下载任务", "No downloads yet"),
                    tr(
                        "在搜索结果中下载单曲或专辑，也可以批量下载收藏中的在线歌曲。",
                        "Download a track or album from search results, or save all online tracks in Favorites.",
                    ),
                ),
                View::Attention => (
                    IconKind::Check,
                    tr("没有待处理任务", "Nothing needs attention"),
                    tr(
                        "暂停、失败和部分下载的专辑会显示在这里。",
                        "Paused tasks, failed downloads and incomplete albums appear here.",
                    ),
                ),
                View::Local if self.downloads.filter != Filter::All => (
                    IconKind::Filter,
                    tr(
                        "这个分类下没有离线音乐",
                        "No offline tracks in this category",
                    ),
                    tr(
                        "切换到「全部」可以查看完整的离线曲库。",
                        "Choose All to see your full offline library.",
                    ),
                ),
                View::Local => (
                    IconKind::Disc,
                    tr("还没有离线音乐", "No offline music yet"),
                    tr(
                        "下载完成的歌曲会自动加入曲库。已有下载文件时，可以重新扫描。",
                        "Completed downloads are added to your library. Rescan to find existing files.",
                    ),
                ),
            };
            rows = rows.child(
                column()
                    .py(px(if low { 12. } else { 36. }))
                    .items_center()
                    .gap(px(if low { 5. } else { 9. }))
                    .child(Icon::builtin(icon, if low { 22. } else { 28. }, p.accent).into_element())
                    .child(title(p, heading).max_w_full())
                    .child(note(p, body).max_w(px(width.min(548.))).text_center()),
            );
        }
        if total > self.downloads.limit {
            rows = rows.child(self.pref_row("more", cx).child(
                div().pt(px(10.)).child(
                    Button::new(
                        "downloads:more".into(),
                        crate::ui_format!(
                            "再显示 {} 项",
                            "Show {} more",
                            (total - self.downloads.limit).min(50)
                        ),
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.downloads.limit += 50;
                        cx.notify();
                    }))
                    .into_animated_element(p, m, self.reduced),
                ),
            ));
        }
        page = page.child(rows);
        if total > 0 {
            page = page.child(note(
                p,
                match view {
                    View::Local if self.downloads.filter == Filter::Duplicates => {
                        tr("这些副本的平台和歌曲编号相同，音质或所属专辑可能不同。不会自动删除。", "These copies share the same service and track ID. Quality and album may differ. Forma keeps all copies.")
                    }
                    View::Local => tr("按平台和歌曲编号关联收藏。来源未确认的文件仍可直接播放。", "Favorites match by service and track ID. Files with an unknown source can still play."),
                    View::Tasks => {
                        tr("拖动等待或暂停的任务可调整顺序。续传前会校验进度，音源不支持时会从头下载。", "Drag queued or paused downloads to reorder them. Forma checks progress before resuming and restarts if the service requires it.")
                    }
                    View::Attention => {
                        tr("重启后任务会暂停。取消或移除任务会清除临时进度，保留已入库的音乐。", "Tasks pause after restart. Canceling or removing a task clears temporary data and keeps music already in your library.")
                    }
                },
            ));
        }
        page.into_any_element()
    }

    fn download_row(
        &self,
        task: &Task,
        active: Option<&Active>,
        width: f32,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let p = self.palette();
        let m = self.metrics();
        let target = &task.spec.target;
        let id = task.id;
        let mut commands = actions().max_w_full().flex_none().gap(px(3.));
        let action = |label: &'static str, cmd: Action, primary: bool| {
            Button::new(
                ElementId::Name(format!("downloads:task:{id}:{cmd:?}").into()),
                label,
            )
            .variant(if primary {
                ButtonVariant::Tinted
            } else {
                ButtonVariant::Ghost
            })
            .on_click(cx.listener(move |s, _, _, cx| s.control_download(id, cmd, cx)))
            .into_animated_element(p, m, self.reduced)
            .px(px(10.))
        };
        let mut quality = task.spec.quality;
        let mut tint = p.glass_text_muted();
        let mut bar = None;
        let status = if let Some(a) = active {
            let pg = &a.progress;
            quality = pg.quality.unwrap_or(quality);
            tint = p.accent;
            if let Some(cmd) = a.stopping {
                if cmd == Action::Cancel {
                    tr("正在取消", "Canceling").into()
                } else {
                    tr("正在暂停", "Pausing").into()
                }
            } else {
                commands = commands
                    .child(action(tr("暂停", "Pause"), Action::Pause, true))
                    .child(action(tr("取消", "Cancel"), Action::Cancel, false));
                let (text, value) = transfer_status(pg, width);
                bar = value;
                text
            }
        } else {
            let blocked = self.download_blocked(&task.spec);
            let status = match &task.phase {
                Phase::Queued => {
                    commands = commands
                        .child(action(tr("暂停", "Pause"), Action::Pause, false))
                        .child(action(tr("取消", "Cancel"), Action::Cancel, false));
                    tr("等待下载 · 可拖动排序", "Queued · Drag to reorder").into()
                }
                Phase::Paused => {
                    commands = commands
                        .child(action(
                            if task.saved.is_some() {
                                tr("续传", "Resume")
                            } else {
                                tr("继续", "Continue")
                            },
                            Action::Resume,
                            true,
                        ))
                        .child(action(tr("取消", "Cancel"), Action::Cancel, false));
                    transfer_message(blocked.unwrap_or(tr("已暂停", "Paused"))).to_owned()
                }
                Phase::Cancelled => {
                    commands = commands
                        .child(action(tr("重新下载", "Redownload"), Action::Resume, false))
                        .child(action(tr("移除", "Remove"), Action::Forget, false));
                    tr("已取消", "Canceled").into()
                }
                Phase::Failed(why) => {
                    commands = commands
                        .child(action(tr("重试", "Retry"), Action::Resume, true))
                        .child(action(tr("移除", "Remove"), Action::Forget, false));
                    tint = p.error;
                    transfer_message(blocked.unwrap_or(why)).to_owned()
                }
                Phase::Done(done) => {
                    quality = done.quality.unwrap_or(quality);
                    let mut text = if target.is_album() {
                        crate::ui_format!("已入库 {} 首", "Added · {}", done.count)
                    } else {
                        tr("已入库", "In library").to_owned()
                    };
                    if done.partial() {
                        if done.failed > 0 {
                            text.push_str(&crate::ui_format!(
                                " · {} 首失败",
                                " · {} failed",
                                done.failed
                            ));
                        }
                        if done.previews > 0 {
                            text.push_str(&crate::ui_format!(
                                " · {} 首仅试听",
                                " · {} previews only",
                                done.previews
                            ));
                        }
                        commands =
                            commands.child(action(tr("补全", "Complete"), Action::Resume, true));
                    } else {
                        text.push_str(&format!(" · {}", format_bytes(done.bytes)));
                        if target.is_album() {
                            commands = commands.child(action(
                                tr("检查补全", "Check album"),
                                Action::Resume,
                                false,
                            ));
                        }
                        if self.library_dirs.contains(&task.spec.root) {
                            let path = match target {
                                Target::Single(song) => self
                                    .linked_download(song)
                                    .and_then(|i| self.tracks.get(i))
                                    .map(|t| t.path.clone()),
                                Target::Album { provider, id, .. } => Some(
                                    netease::download_root(&task.spec.root, provider, "专辑")
                                        .join(id),
                                ),
                            };
                            if let Some(file) = path {
                                commands = commands.child(self.show_download_file(
                                    format!("downloads:task:{id}:locate"),
                                    file,
                                    cx,
                                ));
                            }
                        }
                    }
                    commands = commands.child(action(tr("移除", "Remove"), Action::Forget, false));
                    text
                }
            };
            if let Some(saved) = &task.saved {
                let (text, value) = saved_status(&status, saved, width);
                quality = saved.quality;
                bar = Some(value);
                text
            } else {
                status
            }
        };
        let artwork = Self::glass_cover(
            Sleeve::new("", target.title(), p.is_dark()),
            if width < 460. { 32. } else { 42. },
        );
        let main = column()
            .gap(px(4.))
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(title(p, target.title()))
                    .when(target.is_album(), |d| {
                        d.child(note(p, tr("专辑", "Album")).flex_none())
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(track_mark(target.provider(), p))
                    .child(
                        note(
                            p,
                            format!("{} · {}", online_quality_label(quality), target.artist()),
                        )
                        .truncate(),
                    ),
            )
            .child(note(p, status).text_color(rgb(tint)).when(
                active.is_some() || !matches!(task.phase, Phase::Failed(_)),
                |d| d.truncate(),
            ));
        let mut line = row(p)
            .px(px(6.))
            .when(width < 460., |d| d.gap(px(6.)).py(px(9.)))
            .when(bar.is_some(), |d| d.border_color(rgba(0)));
        let row_threshold = if crate::i18n::wide() { 560. } else { 360. };
        if width < row_threshold {
            line = line
                .flex_col()
                .items_start()
                .gap(px(6.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(artwork)
                        .child(main),
                )
                .child(commands);
        } else {
            line = line.child(artwork).child(main).child(commands);
        }
        if let Some(v) = bar {
            line = div().relative().child(line).child(
                div()
                    .absolute()
                    .left(px(13.))
                    .right(px(13.))
                    .bottom(px(4.))
                    .h(px(3.))
                    .child(
                        forma_ui::ProgressBar::new(
                            ElementId::Name(format!("downloads:progress:{id}").into()),
                            v,
                        )
                        .surface(self.surfaces.get(SurfaceTarget::Settings))
                        .height(3.)
                        .label(crate::ui_format!("{} 下载进度", "Download progress for {}", target.title()))
                        .into_element(p, m)
                        .when(active.is_none(), |bar| bar.opacity(0.56)),
                    ),
            );
        }
        if active.is_none() && matches!(task.phase, Phase::Queued | Phase::Paused) {
            let drag = DragTask(id, target.title().to_owned());
            return div().w_full().flex_none().child(
                line.id(ElementId::Name(format!("downloads:drag:{id}").into()))
                    .cursor_move()
                    .drag_over::<DragTask>(move |style, _, _, _| {
                        style.bg(color_alpha(p.accent, 28))
                    })
                    .on_drag(drag, |value, _, _, cx| cx.new(|_| value.clone()))
                    .on_drop(cx.listener(move |s, value: &DragTask, _, cx| {
                        let result = s.downloads.reorder(value.0, id);
                        s.download_edited(result, cx);
                    })),
            );
        }
        line
    }

    fn show_download_file(
        &self,
        key: String,
        path: PathBuf,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        Button::new(
            ElementId::Name(key.into()),
            tr("定位文件", "Show in folder"),
        )
        .with_icon(IconSource::builtin(IconKind::Folder), 15.)
        .square(true)
        .variant(ButtonVariant::Ghost)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            if path.exists() {
                cx.reveal_path(&path);
            } else {
                s.show_toast(
                    tr(
                        "文件已移动，请重新扫描曲库",
                        "File moved. Rescan your library.",
                    ),
                    s.palette().error,
                    cx,
                );
            }
        }))
        .into_animated_element(self.palette(), self.metrics(), self.reduced)
        .size(px(30.))
    }

    fn play_offline_from(&mut self, from: Option<&std::path::Path>, cx: &mut Context<Self>) {
        let selected = self.matching_offline();
        let order: Vec<_> = selected.iter().map(|item| item.index).collect();
        let start = match from {
            Some(path) => order
                .iter()
                .position(|&i| self.tracks.get(i).is_some_and(|t| t.path == path)),
            None => Some(0),
        };
        let Some(row) = start.filter(|&row| {
            selected.get(row).is_some_and(|item| {
                self.tracks
                    .get(item.index)
                    .is_some_and(|t| item.exists(&t.path))
            })
        }) else {
            self.show_toast(
                tr(
                    "离线文件不可用，请重新扫描曲库",
                    "Offline file unavailable. Rescan your library.",
                ),
                self.palette().error,
                cx,
            );
            return;
        };
        self.play_from_selection(&order, row, cx);
    }

    fn offline_row(&self, item: &Item, width: f32, cx: &Context<Self>) -> gpui::Div {
        let p = self.palette();
        let Some(track) = self.tracks.get(item.index) else {
            return div();
        };
        let id = item.index;
        let file = track.path.clone();
        let play = file.clone();
        let enqueue = file.clone();
        let details = if item.id.is_none() {
            tr("来源未确认", "Unknown source").to_owned()
        } else if let Some(q) = item.quality {
            online_quality_label(q).to_owned()
        } else {
            tr("专辑", "Album").into()
        };
        let details = if self.offline.duplicate(item) {
            crate::ui_format!("{details} · 重复版本", "{details} · Duplicate")
        } else {
            details
        };
        let info = column()
            .gap(px(4.))
            .min_w_0()
            .flex_1()
            .child(title(p, track.title.clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(track_mark(item.provider, p))
                    .child(note(p, format!("{} · {}", track.artist, details)).truncate()),
            )
            .child(
                note(
                    p,
                    format!(
                        "{}  ·  {}  ·  {}",
                        track.spec.codec.to_ascii_uppercase(),
                        clock(track.duration),
                        format_bytes(item.bytes)
                    ),
                )
                .truncate(),
            );
        let commands = actions()
            .flex_none()
            .gap(px(3.))
            .child(
                Button::new(
                    ElementId::named_usize("downloads:play", id),
                    tr("播放", "Play"),
                )
                .variant(ButtonVariant::Tinted)
                .with_icon(IconSource::builtin(IconKind::Play), 13.)
                .square(true)
                .on_click(cx.listener(move |s, _, _, cx| s.play_offline_from(Some(&play), cx)))
                .into_animated_element(p, self.metrics(), self.reduced)
                .size(px(32.)),
            )
            .child(self.local_heart(format!("downloads:heart:{id}"), id, cx))
            .child(self.queue_actions(
                format!("downloads:queue:{id}"),
                move |s, place, cx| {
                    s.queue_track(QueueTrack::Local(enqueue.clone(), None), place, cx)
                },
                cx,
            ))
            .child(self.show_download_file(format!("downloads:file:{id}"), file, cx));
        let art = self.shelf_sleeve(self.cover_of(id), Some(id), 48.);
        if width < 525. {
            row(p)
                .flex_col()
                .items_start()
                .gap(px(6.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(art)
                        .child(info),
                )
                .child(commands)
        } else {
            row(p).child(art).child(info).child(commands)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netease::Quality;
    #[test]
    fn download_row_shows_only_the_current_tracks_transfer_time() {
        let mut pg = Progress {
            part: 3,
            parts: 10,
            label: "续传中".into(),
            track: "松林".into(),
            received: 1024 * 16,
            total: Some(1024 * 80),
            rate: Some(1024),
            ..Default::default()
        };
        let (full, fraction) = transfer_status(&pg, 840.);
        assert_eq!(fraction, Some(0.2));
        assert!(
            full.contains("3/10")
                && full.contains("20%")
                && full.contains("1 KB/s")
                && full.contains("本首约 1 分 04 秒")
                && full.contains("松林"),
            "{full}"
        );
        let (small, _) = transfer_status(&pg, 392.);
        assert!(small.contains("续传中") && small.contains("1 KB/s") && !small.contains("本首"));
        pg.total = None;
        let (unknown, frac) = transfer_status(&pg, 820.);
        assert_eq!(frac, None);
        assert!(unknown.contains("1 KB/s") && !unknown.contains("约"));
        pg.rate = Some(0);
        let (stalled, _) = transfer_status(&pg, 820.);
        assert!(stalled.contains("等待数据") && !stalled.contains("/s"));
        pg.total = Some(pg.received);
        let (end, _) = transfer_status(&pg, 820.);
        assert!(end.contains("100%") && !end.contains("等待数据"));
    }
    #[test]
    fn download_row_preserves_pause_and_error_context_with_verified_counts() {
        let saved = Saved {
            bytes: 98_304,
            total: 304_397,
            quality: Quality::Lossless,
            part: 1,
            parts: 1,
        };
        let (paused, frac) = saved_status("已暂停", &saved, 800.);
        assert!(
            paused.contains("已暂停")
                && paused.contains("32%")
                && paused.contains("96 KB")
                && paused.contains("297 KB"),
            "{paused}"
        );
        assert!((frac - 0.323).abs() < 0.001);
        let (failed, _) = saved_status("连接中断", &saved, 390.);
        assert!(failed.contains("连接中断") && failed.contains("96 KB"));
    }
}

#[derive(Clone)]
struct DragTask(u64, String);

impl gpui::Render for DragTask {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(280.))
            .truncate()
            .rounded(px(12.))
            .px(px(12.))
            .py(px(7.))
            .bg(rgba(0x21252bea))
            .text_color(rgb(0xffffff))
            .text_size(px(13.))
            .child(self.1.clone())
    }
}

impl AppState {
    fn download_options(&self, width: f32, p: ControlPalette, cx: &mut Context<Self>) -> gpui::Div {
        let opts = self.downloads.options.clone();
        let m = self.metrics();
        let chip = |label: &str, selected: bool, next: Options| {
            Chip::new(
                label,
                selected,
                cx.listener(move |s, _, _, cx| {
                    let result = s.downloads.configure(next.clone());
                    s.download_edited(result, cx);
                }),
            )
        };
        // Keep the setting name separate from the wrapping options. On
        // narrow windows even long translations can occupy their own row.
        let stacked = width < if crate::i18n::wide() { 720. } else { 600. };
        let option_row = |id: &'static str, label: &'static str, choices, mode, cx: &mut Context<Self>| {
            let caption = div()
                .flex_none()
                .when(!stacked, |d| d.w(px(if crate::i18n::wide() { 150. } else { 92. })))
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(rgb(p.text))
                .child(label);
            let controls = ChipGroup::new(id.into(), label, choices)
                .selection(mode)
                .segmented(true)
                .compact(true)
                .into_animated_element(p, m, self.reduced)
                .min_w_0()
                .max_w_full();
            self.pref_row(id, cx).child(div().w_full().min_w_0().flex()
                .when(stacked, |d| d.flex_col().items_start().gap(px(4.)))
                .when(!stacked, |d| d.items_center().gap(px(8.)))
                .child(caption)
                .child(controls))
        };
        let mut slots = Vec::new();
        for parallel in 1..=6 {
            slots.push(chip(
                &crate::ui_format!("{parallel} 项", "{parallel}"),
                parallel == opts.parallel,
                Options {
                    parallel,
                    ..opts.clone()
                },
            ));
        }
        let mut rate = Vec::new();
        for (kib, name) in [
            (0, tr("不限", "Unlimited")),
            (128, "128 KB/s"),
            (512, "512 KB/s"),
            (1024, "1 MB/s"),
            (2048, "2 MB/s"),
            (5120, "5 MB/s"),
            (10240, "10 MB/s"),
        ] {
            rate.push(chip(
                name,
                kib == opts.kib,
                Options {
                    kib,
                    ..opts.clone()
                },
            ));
        }
        let mut names = Vec::new();
        for (naming, id, name) in [
            (Naming::Classic, "默认", "Default"),
            (Naming::Title, "歌名", "Title"),
            (Naming::TitleArtist, "歌名 - 歌手", "Title - Artist"),
            (
                Naming::ArtistTitleId,
                "歌手 - 歌名 [编号]",
                "Artist - Title [ID]",
            ),
        ] {
            let mut next = opts.clone();
            next.output.template = None;
            next.output.naming = naming;
            names.push(chip(
                tr(id, name),
                opts.output.template.is_none() && opts.output.naming == naming,
                next,
            ));
        }
        let mut folders = Vec::new();
        for (folder, id, name) in [
            (Folder::Flat, "不分组", "None"),
            (Folder::Artist, "歌手", "Artist"),
            (Folder::ArtistAlbum, "歌手 / 专辑", "Artist / Album"),
        ] {
            let mut next = opts.clone();
            next.output.template = None;
            next.output.folder = folder;
            folders.push(chip(
                tr(id, name),
                opts.output.template.is_none() && opts.output.folder == folder,
                next,
            ));
        }
        let mut extras = Vec::new();
        for (i, (id, name)) in [
            ("保存歌词", "Save lyrics"),
            ("保存封面", "Save cover"),
            ("写入音频标签", "Write tags"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut next = opts.clone();
            let flag = match i {
                0 => &mut next.output.lyrics,
                1 => &mut next.output.cover,
                _ => &mut next.output.tags,
            };
            let enabled = *flag;
            *flag = !enabled;
            extras.push(chip(tr(id, name), enabled, next));
        }
        let mut template = column().gap(px(5.));
        if let Some(input) = self.download_template_input.clone() {
            input.update(cx, |field, cx| {
                field.set_width((width - 52.).clamp(96., 460.), cx);
                field.set_palette(p, cx);
                field.set_surface(self.surfaces.get(SurfaceTarget::Settings), self.reduced, cx);
                field.set_placeholder(tr("文件模板", "File template"), cx);
            });
            template = template
                .child(note(p, tr("可用 {artist} 歌手、{album} 专辑、{title} 歌名、{id} 编号、{source} 平台。用 / 分隔最多两级单曲目录，扩展名自动添加。", "Use {artist}, {album}, {title}, {id} and {source}. Separate up to two folder levels with /. Forma adds the file extension.")))
                .child(self.pref_row("template-name", cx).child(input).on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                    if !matches!(event.keystroke.key.as_str(), "backspace" | "escape" | "enter") {
                        return;
                    }
                    cx.stop_propagation();
                    if !event.is_held {
                        match event.keystroke.key.as_str() {
                            "enter" => s.finish_download_template(true, w, cx),
                            "escape" => s.finish_download_template(false, w, cx),
                            _ => {}
                        }
                    }
                })))
                .child(self.pref_row("template-save", cx).child(actions()
                    .child(Button::new("downloads:save-template".into(), tr("保存模板", "Save template"))
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(|s, _, w, cx| s.finish_download_template(true, w, cx)))
                        .into_animated_element(p, m, self.reduced))
                    .child(Button::new("downloads:cancel-template".into(), tr("取消", "Cancel"))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|s, _, w, cx| s.finish_download_template(false, w, cx)))
                        .into_animated_element(p, m, self.reduced))));
        } else {
            let custom = opts.output.template.clone();
            let edit = Button::new(
                "downloads:template".into(),
                tr("自定义模板", "Custom template"),
            )
            .variant(if custom.is_some() { ButtonVariant::Tinted } else { ButtonVariant::Secondary })
            .focus(&self.focus.get("downloads.template", cx))
            .on_click(cx.listener(move |s, _, w, cx| {
                let text = s
                    .downloads
                    .options
                    .output
                    .template
                    .clone()
                    .unwrap_or_else(|| "{artist}/{album}/{title} - {artist}".into());
                let input = cx.new(|cx| {
                    let mut field = forma_ui::TextInput::new(
                        "downloads:template-input".into(),
                        tr("文件模板", "File template"),
                        p,
                        cx,
                    );
                    field.set_value(&text, cx);
                    field
                });
                input.read(cx).focus_handle().focus(w, cx);
                s.download_template_input = Some(input);
                cx.notify();
            }))
            .into_animated_element(p, m, self.reduced)
            .px(px(9.))
            .py(px(5.));
            template = template.child(self.pref_row("template", cx).child(
                actions().child(edit).child(
                    note(
                        p,
                        custom.unwrap_or_else(|| {
                            tr(
                                "按歌手、专辑、歌名等字段组合",
                                "Combine artist, album, title and other fields",
                            )
                            .into()
                        }),
                    )
                    .truncate(),
                ),
            ));
        }
        column().w_full().flex_none().px(px(12.)).py(px(6.)).gap(px(10.))
            .child(option_row("downloads:option:slots", tr("同时下载", "Concurrent downloads"), slots, ChipSelection::Single, cx))
            .child(option_row("downloads:option:speed", tr("总限速", "Speed limit"), rate, ChipSelection::Single, cx))
            .child(note(p, tr("调低并发数后，已开始的任务会继续。总限速适用于后台音频流，播放优先。", "Lowering the limit keeps active downloads running. The speed cap applies to background audio downloads. Playback takes priority.")))
            .child(option_row("downloads:option:name", tr("文件名", "File name"), names, ChipSelection::Single, cx))
            .child(option_row("downloads:option:folder", tr("单曲子目录", "Track folders"), folders, ChipSelection::Single, cx))
            .child(template)
            .child(option_row("downloads:option:extra", tr("附加内容", "Extras"), extras, ChipSelection::Multiple, cx))
            .child(note(p, tr("文件设置只影响新任务。默认单曲按「歌手 - 歌名」保存，整张专辑按曲序编号。空间估算不含缓存、临时文件和附加内容。", "File settings apply to new downloads. Singles use Artist - Title by default. Albums use track numbers. Size estimates exclude cache, temporary files and extras.")))
    }
}

impl AppState {
    fn finish_download_template(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.download_template_input.as_ref() else {
            return;
        };
        if input.read(cx).is_composing() {
            return;
        }
        if save {
            let mut options = self.downloads.options.clone();
            options.output.template = Some(input.read(cx).value().trim().to_owned());
            if !options.output.valid() {
                self.show_toast(
                    tr(
                        "请检查目录和字段，文件名须含 {title} 或 {id}",
                        "Check the folders and fields. Include {title} or {id} in the file name.",
                    ),
                    self.palette().error,
                    cx,
                );
                return;
            }
            if let Err(e) = self.downloads.configure(options) {
                self.download_edited(Err(e), cx);
                return;
            }
        }
        self.download_template_input = None;
        self.focus.get("downloads.template", cx).focus(w, cx);
        cx.notify();
    }
}

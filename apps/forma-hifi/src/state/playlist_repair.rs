//! A review belongs to one immutable playlist snapshot. Switching the list,
//! editing it or cancelling an in-flight scan discards the proposed changes.
use crate::i18n::text as t;
use super::*;
use crate::catalog::{same_recording, short};
use crate::netease::{
    OnlineSong, Req,
    repair::{Batch, Checked},
};
use forma_ui::{Button, ButtonVariant};
use gpui::{AnyElement, ElementId, px, rgb};
use saved_queues::Playlist;

// The asynchronous check keeps its original status while the user changes
// language. Resolve only the fixed messages, never song or provider names.
fn issue_label(issue: Option<&'static str>) -> &'static str {
    let raw = issue.unwrap_or_default();
    if !crate::i18n::wide() {
        return raw;
    }
    let en = match raw {
        "编号失效" => "Invalid track ID",
        "暂无可用版本" => "No available version",
        "仅可试听" => "Preview only",
        "需要会员" => "Subscription required",
        "需要登录" => "Sign in required",
        "未添加音源" => "Source unavailable",
        "未能验证，请重试" => "Check failed. Try again.",
        _ => return raw,
    };
    crate::i18n::text("", en)
}

#[derive(Default)]
pub(super) struct Review {
    serial: u64,
    original: Option<Arc<Playlist>>,
    pending: HashSet<usize>,
    total: usize,
    rows: Vec<Checked>,
    selected: HashSet<usize>,
}

impl AppState {
    pub(crate) fn import_platform_playlist(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.sources.collection_load, CollectionLoad::Ready)
            || self.online_songs.is_empty()
            || !self.can_save_collection(cx)
        {
            return;
        }
        let name = format!("{} · {}", self.sources.short(), self.online_title);
        let tracks = self
            .online_songs
            .iter()
            .cloned()
            .map(QueueTrack::Online)
            .collect();
        self.import_named_playlist(name, tracks, cx);
    }

    pub(crate) fn cancel_playlist_repair(&mut self) {
        if !self.repair.pending.is_empty()
            && let Some(worker) = &self.netease
        {
            let _ = worker.tx.send(Req::CheckPlaylist(None));
        }
        self.repair = Review {
            serial: self.repair.serial.wrapping_add(1),
            ..Default::default()
        };
    }

    fn review_is_current(&self) -> bool {
        let (lists, index) = self.saved_playlists();
        lists
            .get(index)
            .zip(self.repair.original.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }

    fn start_playlist_repair(&mut self, cx: &mut Context<Self>) {
        self.cancel_playlist_repair();
        let (lists, index) = self.saved_playlists();
        let Some(original) = lists.get(index).filter(|p| p.rules.is_none()).cloned() else {
            return;
        };
        let entries: Vec<_> = original
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(i, track)| match track {
                QueueTrack::Online(song) if self.present_download(song).is_none() => {
                    Some((i, song.clone()))
                }
                _ => None,
            })
            .collect();
        self.repair.original = Some(original);
        self.repair.total = entries.len();
        self.repair.pending = entries.iter().map(|(i, _)| *i).collect();
        if !entries.is_empty() {
            let batch = Batch {
                serial: self.repair.serial,
                entries,
                providers: self.sources.selection.ranked(),
                split: self.preferred_versions.online_ids(true),
                preferred: self.preferred_versions.online_ids(false),
                quality: self.online_quality,
            };
            if !self
                .netease
                .as_ref()
                .is_some_and(|w| w.tx.send(Req::CheckPlaylist(Some(batch))).is_ok())
            {
                self.cancel_playlist_repair();
                self.show_toast(t("音乐源服务暂不可用", "Music service temporarily unavailable"), self.palette().error, cx);
            }
        }
        cx.notify();
    }

    fn replacement_allowed(&self, index: usize, candidate: &OnlineSong) -> bool {
        let Some(QueueTrack::Online(seed)) = self
            .repair
            .original
            .as_ref()
            .and_then(|p| p.tracks.get(index))
        else {
            return false;
        };
        seed.provider != candidate.provider
            && self.sources.selection.added.contains(&candidate.provider)
            && netease::valid_online_id(&candidate.provider, &candidate.id)
            && !self.preferred_versions.split_online(seed)
            && !self.preferred_versions.split_online(candidate)
            && same_recording(seed, candidate)
    }

    pub(super) fn on_playlist_check(&mut self, mut row: Checked, cx: &mut Context<Self>) {
        if self.repair.serial != row.serial || !self.repair.pending.contains(&row.index) {
            return;
        }
        if !self.review_is_current() {
            self.cancel_playlist_repair();
            cx.notify();
            return;
        }
        self.repair.pending.remove(&row.index);
        if row.issue.is_some() {
            row.candidate = row
                .candidate
                .filter(|s| self.replacement_allowed(row.index, s));
            if row.candidate.is_some() {
                self.repair.selected.insert(row.index);
            }
            self.repair.rows.push(row);
        }
        cx.notify();
    }

    fn reviewed_tracks(&self) -> Option<Vec<QueueTrack>> {
        if !self.review_is_current()
            || !self.repair.pending.is_empty()
            || self.repair.selected.is_empty()
        {
            return None;
        }
        let (_, mut tracks) = self.selected_playlist()?;
        for row in &self.repair.rows {
            if self.repair.selected.contains(&row.index) {
                let candidate = row.candidate.as_ref()?;
                if !self.replacement_allowed(row.index, candidate) {
                    return None;
                }
                tracks[row.index] = QueueTrack::Online(candidate.clone());
            }
        }
        Some(tracks)
    }

    fn confirm_playlist_repair(&mut self, serial: u64, cx: &mut Context<Self>) {
        if serial != self.repair.serial {
            return;
        }
        let Some(tracks) = self.reviewed_tracks() else {
            self.cancel_playlist_repair();
            self.show_toast(
                t("歌单或音源已更改，请重新检查", "Playlist or source changed. Check again."),
                self.palette().text_muted,
                cx,
            );
            return;
        };
        if self.commit_playlist_repair(tracks, cx) {
            self.cancel_playlist_repair();
        }
        cx.notify();
    }

    pub(crate) fn playlist_repair_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let m = self.metrics();
        let mut panel = div()
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_color(rgb(p.text))
            .text_size(px(13.));
        let (lists, index) = self.saved_playlists();
        if !lists.get(index).is_some_and(|p| p.rules.is_none()) {
            return panel
                .child(t("请选择普通本机歌单。智能歌单由规则生成。", "Choose a regular playlist. Smart playlists follow their rules."))
                .into_any_element();
        }
        let review = &self.repair;
        let current = self.review_is_current();
        let busy = current && !review.pending.is_empty();
        let serial = review.serial;
        let mut actions = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(8.))
            .flex_none();
        if !busy {
            actions = actions.child(
                Button::new(
                    "playlist:check".into(),
                    if current {
                        t("重新检查", "Check again")
                    } else {
                        t("检查失效歌曲", "Check availability")
                    },
                )
                .variant(ButtonVariant::Secondary)
                .disabled(
                    self.sources.selection.added.is_empty()
                        || self.sources.pending.is_some()
                        || !self.can_save_collection(cx),
                )
                .on_click(cx.listener(|s, _, _, cx| s.start_playlist_repair(cx)))
                .into_animated_element(p, m, self.reduced),
            );
        }
        if current {
            actions = actions.child(
                Button::new(
                    "playlist:cancel-check".into(),
                    if busy { t("停止检查", "Stop check") } else { t("取消", "Cancel") },
                )
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.cancel_playlist_repair();
                    cx.notify();
                }))
                .into_animated_element(p, m, self.reduced),
            );
            if !busy && review.rows.iter().any(|r| r.candidate.is_some()) {
                actions = actions.child(
                    Button::new(
                        "playlist:confirm-repair".into(),
                        crate::ui_format!("确认替换 {} 首", "Replace selected ({})", review.selected.len()),
                    )
                    .variant(ButtonVariant::Primary)
                    .disabled(review.selected.is_empty() || !self.can_save_collection(cx))
                    .on_click(cx.listener(move |s, _, _, cx| s.confirm_playlist_repair(serial, cx)))
                    .into_animated_element(p, m, self.reduced),
                );
            }
        }
        panel = panel.child(actions)
            .child(div().text_color(rgb(p.text_muted)).child(if self.sources.selection.added.is_empty() {
                t("请先添加在线音源。", "Add an online source first.")
            } else {
                t("检查在线歌曲的播放权限，跳过本地文件和已有下载。只替换已确认的曲目，原平台歌单不变。", "Checks online access, skipping local files and downloads. Only confirmed replacements change this copy. The original playlist stays intact.")
            }));
        if !current {
            return panel.into_any_element();
        }
        let status = if review.total == 0 {
            t("没有需要检查的在线歌曲", "No online tracks to check").to_owned()
        } else if busy {
            crate::ui_format!(
                "正在检查  {} / {}", "Checking {} / {}",
                review.total - review.pending.len(),
                review.total
            )
        } else {
            crate::ui_format!(
                "已检查 {} 首  ·  {} 首需要关注  ·  {} 首找到可用的同一录音", "{} checked  ·  {} to review  ·  {} matching recordings",
                review.total,
                review.rows.len(),
                review.rows.iter().filter(|r| r.candidate.is_some()).count()
            )
        };
        let rows = gpui::uniform_list(
            "playlist:repair-list",
            review.rows.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|i| s.repair_row(i, cx)).collect()
            }),
        )
        .with_sizing_behavior(gpui::ListSizingBehavior::Auto)
        .w_full()
        .flex_1()
        .min_h_0();
        panel.child(status).child(rows).into_any_element()
    }

    fn repair_row(&self, row: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette();
        let m = self.metrics();
        let review = &self.repair;
        let serial = review.serial;
        let checked = review.rows.get(row)?;
        let i = checked.index;
        let QueueTrack::Online(song) = review.original.as_ref()?.tracks.get(i)? else {
            return None;
        };
        let selected = review.selected.contains(&i);
        let mut line = div()
            .w_full()
            .h(px(52.))
            .flex()
            .items_center()
            .gap(px(8.))
            .py(px(7.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(format!(
                        "{}. {} · {}",
                        i + 1,
                        song.title,
                        song.artist
                    )))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(rgb(p.text_muted))
                            .child(format!(
                                "{} · {}   →   {}",
                                short(&song.provider),
                                issue_label(checked.issue),
                                checked.candidate.as_ref().map_or_else(
                                    || t("保留原曲", "Keep original").into(),
                                    |s| crate::ui_format!(
                                        "{} · {} · {} · {:.0} 秒", "{} · {} · {} · {:.0} s",
                                        short(&s.provider),
                                        s.title,
                                        s.album,
                                        s.duration
                                    )
                                )
                            )),
                    ),
            );
        if checked.candidate.is_some() {
            line = line.child(
                Button::new(
                    ElementId::Name(format!("playlist:replace:{serial}:{i}").into()),
                    if selected {
                        t("已选替换", "Replace")
                    } else {
                        t("保留原曲", "Keep original")
                    },
                )
                .variant(if selected {
                    ButtonVariant::Tinted
                } else {
                    ButtonVariant::Secondary
                })
                .selected(selected)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if s.repair.serial == serial {
                        if !s.repair.selected.remove(&i) {
                            s.repair.selected.insert(i);
                        }
                        cx.notify();
                    }
                }))
                .into_animated_element(p, m, self.reduced)
                .aria_label(format!("{} · {} · {}", t("替换", "Replace"), song.title, song.artist)),
            );
        }
        Some(line.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;
    use gpui::AppContext;

    #[gpui::test]
    fn platform_import_and_playlist_repair_keep_duplicate_slots_until_confirmation(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, cx| {
            s.scan_rx = None;
            s.preview_queue_store(dir.path());
            assert!(!s.can_save_collection(cx));
        });
        cx.run_until_parked();
        let original = fixture("netease", "1", "春夜", "海", 210.);
        let replacement = fixture("qq", "2", "春夜", "海", 211.);
        app.update(cx, |s, cx| {
            s.online_songs = vec![original.clone(), original.clone(), original.clone()];
            s.online_title = "月光".into();
            s.import_platform_playlist(cx);
        });
        cx.run_until_parked();
        let (tx, requests) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (playback, _plays) = mpsc::channel();
        app.update(cx, |s, cx| {
            let (name, tracks) = s.selected_playlist().unwrap();
            assert_eq!(name, "网易云 · 月光");
            assert_eq!(tracks.len(), 3);
            assert!(tracks.iter().all(|t| matches!(t, QueueTrack::Online(song)
                if AppState::same_song(song, &original) && song.title == original.title)));
            s.sources.selection.select("qq");
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            s.start_playlist_repair(cx);
            let Req::CheckPlaylist(Some(batch)) = requests.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(batch.entries.len(), 3);
            let result = |serial, index, candidate| Checked {
                serial,
                index,
                issue: Some("无法播放"),
                candidate,
            };
            let serial = batch.serial;
            s.on_playlist_check(
                result(serial.wrapping_sub(1), 0, Some(replacement.clone())),
                cx,
            );
            assert_eq!(s.repair.pending.len(), 3);
            s.on_playlist_check(result(serial, 0, Some(replacement.clone())), cx);
            assert!(s.reviewed_tracks().is_none());
            s.on_playlist_check(result(serial, 1, None), cx);
            s.on_playlist_check(result(serial, 2, Some(replacement.clone())), cx);
            s.repair.selected.remove(&2);
            assert!(
                s.selected_playlist()
                    .unwrap()
                    .1
                    .iter()
                    .all(|t| matches!(t, QueueTrack::Online(song)
                if AppState::same_song(song, &original)))
            );
            s.preferred_versions
                .toggle_split(&QueueTrack::Online(replacement.clone()))
                .unwrap();
            assert!(s.reviewed_tracks().is_none());
            s.preferred_versions
                .toggle_split(&QueueTrack::Online(replacement.clone()))
                .unwrap();
            s.confirm_playlist_repair(serial, cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, _| {
            assert!(matches!(s.selected_playlist().unwrap().1.as_slice(),
                [QueueTrack::Online(a), QueueTrack::Online(b), QueueTrack::Online(c)]
                if AppState::same_song(a, &replacement)
                    && AppState::same_song(b, &original)
                    && AppState::same_song(c, &original)));
            assert!(
                s.online_songs
                    .iter()
                    .all(|s| AppState::same_song(s, &original))
            );
        });
    }
}

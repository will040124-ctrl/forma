//! Named in-app playlists for the pending queue. Playback row IDs belong to
//! the session only. Recreate them when a saved list replaces the queue.
use super::itinerary::Itinerary;
use super::{AppState, QueueTrack, QueuedTrack, app_profile_dir};
use forma_ui::{Button, ButtonVariant};
use gpui::{Context, Div, ElementId, div, prelude::*, px, rgb};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::VecDeque,
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
};

const FILE: &str = "saved-queues-v1.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
struct Playlist {
    name: String,
    tracks: Vec<QueueTrack>,
}

type Library = Vec<Arc<Playlist>>;

fn read_lists(path: &Path) -> io::Result<Library> {
    let mut data = Vec::new();
    match std::fs::File::open(path) {
        Ok(file) => {
            file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(err) => return Err(err),
    }
    if data.len() as u64 > MAX_BYTES {
        return Err(io::Error::other("playlist size limit"));
    }
    Ok(serde_json::from_slice(&data)?)
}

fn write_lists(path: &Path, lists: &Library) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing profile directory"))?;
    std::fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut writer = io::BufWriter::new(&mut temp);
        serde_json::to_writer(&mut writer, lists)?;
        writer.flush()?;
    }
    if temp.as_file().metadata()?.len() > MAX_BYTES {
        return Err(io::Error::other("playlist size limit"));
    }
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

struct Undo {
    previous: VecDeque<QueuedTrack>,
    scoped: bool,
    personal_fm: bool,
    multi: bool,
    history: Option<VecDeque<QueueTrack>>,
    // Entries added after a clear or a restore must survive undo.
    replaced: Option<(u64, u64)>,
}

impl Undo {
    fn apply(mut self, current: &mut VecDeque<QueuedTrack>, order: &mut Itinerary) {
        if let Some((first, last)) = self.replaced {
            current.retain(|entry| entry.id.wrapping_sub(first) > last.wrapping_sub(first));
        }
        self.previous.append(current);
        *current = self.previous;
        order.scoped = self.scoped;
        order.personal_fm = self.personal_fm;
        order.multi = self.multi;
        if let Some(history) = self.history {
            order.previous = history;
        }
    }
}

fn replace(
    current: &mut VecDeque<QueuedTrack>,
    order: &mut Itinerary,
    serial: &mut u64,
    saved: Option<&Playlist>,
) -> Undo {
    let mut undo = Undo {
        previous: std::mem::take(current),
        scoped: order.scoped,
        personal_fm: std::mem::take(&mut order.personal_fm),
        multi: std::mem::take(&mut order.multi),
        history: None,
        replaced: None,
    };
    if let Some(list) = saved {
        for track in &list.tracks {
            *serial = serial.wrapping_add(1);
            current.push_back(QueuedTrack {
                id: *serial,
                track: track.clone(),
            });
        }
        order.scoped = true;
        undo.history = Some(std::mem::take(&mut order.previous));
        undo.replaced = current
            .front()
            .zip(current.back())
            .map(|(a, b)| (a.id, b.id));
    }
    undo
}

#[derive(Default)]
pub(super) struct SavedQueues {
    file: Option<std::path::PathBuf>,
    lists: Library,
    requested: Cell<bool>,
    ready: bool,
    writing: bool,
    selected: usize,
    confirming: bool,
    undo: Option<Undo>,
}

impl SavedQueues {
    pub(super) fn relink(&mut self, old: &Path, new: &Path) -> Result<(), String> {
        if self.writing || (self.requested.get() && !self.ready) {
            return Err("待播歌单正在读写，请稍后重试".into());
        }
        let Some(file) = self.file.as_deref() else { return Ok(()); };
        let mut lists = if self.ready { self.lists.clone() } else {
            read_lists(file).map_err(|e| e.to_string())?
        };
        let mut changed = false;
        for list in &mut lists {
            for track in &mut Arc::make_mut(list).tracks {
                changed |= super::maintenance::remap(track, old, new);
            }
        }
        if changed {
            write_lists(file, &lists).map_err(|e| e.to_string())?;
            if self.ready { self.lists = lists; }
        }
        self.invalidate_undo();
        Ok(())
    }

    pub(super) fn invalidate_undo(&mut self) {
        self.undo = None;
        self.confirming = false;
    }

    pub(super) fn load() -> Self {
        // Resolve once, but delay disk work until the queue is first expanded.
        Self {
            file: app_profile_dir().map(|dir| dir.join(FILE)),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Save,
    Clear,
    Undo,
    Prev,
    Next,
    Restore,
    Delete,
    Cancel,
}

impl AppState {
    #[cfg(test)]
    pub(crate) fn preview_queue_store(&mut self, directory: &Path) {
        self.saved_queues = SavedQueues {
            file: Some(directory.join(FILE)),
            ..Default::default()
        };
    }

    fn load_saved_lists(&self, cx: &mut Context<Self>) {
        if self.saved_queues.requested.replace(true) {
            return;
        }
        let file = self.saved_queues.file.clone();
        let task = cx.background_executor().spawn(async move {
            let file = file.ok_or_else(|| io::Error::other("no app profile"))?;
            read_lists(&file)
        });
        cx.spawn(async move |weak, cx| {
            let data = task.await;
            let _ = weak.update(cx, |state, cx| match data {
                Ok(lists) => {
                    state.saved_queues.lists = lists;
                    state.saved_queues.ready = true;
                    cx.notify();
                }
                Err(_) => state.show_toast(
                    "无法读取待播歌单，已保留原文件",
                    state.palette().text_muted,
                    cx,
                ),
            });
        })
        .detach();
    }

    fn persist_saved_lists(
        &mut self,
        lists: Library,
        selected: usize,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.saved_queues.writing = true;
        cx.notify();
        let file = self.saved_queues.file.clone();
        let task = cx.background_executor().spawn(async move {
            let file = file.ok_or_else(|| io::Error::other("no app profile"))?;
            write_lists(&file, &lists).map(|_| lists)
        });
        cx.spawn(async move |weak, cx| {
            let data = task.await;
            let _ = weak.update(cx, |state, cx| {
                state.saved_queues.writing = false;
                match data {
                    Ok(lists) => {
                        state.saved_queues.lists = lists;
                        state.saved_queues.selected = selected;
                        state.show_toast(message, state.palette().accent, cx);
                    }
                    Err(_) => state.show_toast(
                        "待播歌单写入失败，已保留原列表",
                        state.palette().text_muted,
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    fn manage_pending(&mut self, action: Action, cx: &mut Context<Self>) {
        let confirmed = std::mem::take(&mut self.saved_queues.confirming);
        let idx = self.saved_queues.selected;
        let count = self.saved_queues.lists.len();
        let message = match action {
            Action::Clear if !self.manual_queue.is_empty() || self.personal_fm_active() => {
                let was_fm = self.personal_fm_active();
                self.saved_queues.undo = Some(replace(
                    &mut self.manual_queue,
                    &mut self.itinerary,
                    &mut self.next_queue_id,
                    None,
                ));
                if was_fm {
                    "已结束漫游并清空待播，可撤销"
                } else {
                    "已清空待播，可撤销"
                }
            }
            Action::Undo => {
                let Some(undo) = self.saved_queues.undo.take() else {
                    return;
                };
                undo.apply(&mut self.manual_queue, &mut self.itinerary);
                "已撤销"
            }
            _ if !self.saved_queues.ready || self.saved_queues.writing => return,
            Action::Save => {
                let Some(first) = self.manual_queue.front() else {
                    return;
                };
                let name = match &first.track {
                    QueueTrack::Online(song) => song.title.clone(),
                    QueueTrack::Local(path, cue) => self
                        .find_local_track(path, *cue)
                        .and_then(|i| self.tracks.get(i))
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| {
                            path.file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        }),
                };
                let mut lists = self.saved_queues.lists.clone();
                lists.insert(
                    0,
                    Arc::new(Playlist {
                        name,
                        tracks: self.manual_queue.iter().map(|e| e.track.clone()).collect(),
                    }),
                );
                return self.persist_saved_lists(lists, 0, "已另存为应用内歌单", cx);
            }
            Action::Restore => {
                let Some(list) = self.saved_queues.lists.get(idx) else {
                    return;
                };
                if list.tracks.is_empty() {
                    return;
                }
                self.saved_queues.undo = Some(replace(
                    &mut self.manual_queue,
                    &mut self.itinerary,
                    &mut self.next_queue_id,
                    Some(list),
                ));
                "已恢复到待播，当前歌曲继续播放"
            }
            Action::Delete if confirmed && idx < count => {
                let mut lists = self.saved_queues.lists.clone();
                lists.remove(idx);
                return self.persist_saved_lists(
                    lists,
                    idx.min(count.saturating_sub(2)),
                    "已移除待播歌单",
                    cx,
                );
            }
            other => {
                match other {
                    Action::Delete => self.saved_queues.confirming = true,
                    Action::Prev => self.saved_queues.selected = idx.saturating_sub(1),
                    Action::Next if idx + 1 < count => self.saved_queues.selected = idx + 1,
                    _ => {}
                }
                cx.notify();
                return;
            }
        };
        self.fm.reset();
        self.ensure_fm_tail(cx);
        self.save_queue(false);
        self.refresh_playback_successor();
        self.show_toast(message, self.palette().accent, cx);
    }

    pub(crate) fn queue_manager(&self, cx: &mut Context<Self>) -> Div {
        self.load_saved_lists(cx);
        let palette = self.palette();
        let metrics = self.metrics();
        let saved = &self.saved_queues;
        let busy = !saved.ready || saved.writing;
        let button = |id: &'static str, label: &'static str, action: Action, enabled: bool| {
            Button::new(ElementId::Name(id.into()), label)
                .variant(if matches!(action, Action::Save | Action::Restore) {
                    ButtonVariant::Tinted
                } else {
                    ButtonVariant::Ghost
                })
                .pill()
                .disabled(!enabled)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.manage_pending(action, cx);
                }))
                .into_element(palette, metrics)
                .px(px(10.))
                .py(px(5.))
                .text_size(px(12.))
                .flex_none()
        };
        let row = || div().flex().items_center().gap(px(4.)).w_full().min_w_0();
        let pending = !self.manual_queue.is_empty();
        let mut actions = row()
            .child(button(
                "saved:save",
                "另存为歌单",
                Action::Save,
                pending && !busy,
            ))
            .child(button(
                "saved:clear",
                if self.personal_fm_active() { "结束并清空" } else { "清空待播" },
                Action::Clear,
                pending || self.personal_fm_active(),
            ));
        if let Some(undo) = &saved.undo {
            actions = actions.child(button(
                "saved:undo",
                if undo.replaced.is_some() {
                    "撤销恢复"
                } else {
                    "撤销清空"
                },
                Action::Undo,
                true,
            ));
        }
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .flex_none()
            .w_full()
            .max_w(px(840.))
            .when(self.radio_active(), |d| {
                let label = self
                    .selected
                    .and_then(|i| self.radio_reason(i))
                    .map_or_else(|| "私人电台".to_owned(), |why| format!("私人电台 · {why}"));
                d.child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(rgb(palette.text))
                                .child(label),
                        )
                        .child(
                            Button::new("queue:restore-radio".into(), "返回原队列")
                                .variant(ButtonVariant::Tinted)
                                .pill()
                                .on_click(cx.listener(|s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.restore_radio(cx);
                                }))
                                .into_element(palette, metrics)
                                .px(px(10.))
                                .py(px(5.))
                                .text_size(px(12.))
                                .flex_none(),
                        ),
                )
            })
            .when(pending || self.personal_fm_active() || saved.undo.is_some(), |d| d.child(actions));
        let i = saved.selected;
        let n = saved.lists.len();
        if let Some(list) = saved.lists.get(i) {
            let mut line = row()
                .child(button("saved:prev", "‹", Action::Prev, !busy && i > 0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(palette.text))
                        .child(format!(
                            "{}/{} · {} 首 · {}",
                            i + 1,
                            n,
                            list.tracks.len(),
                            list.name
                        )),
                )
                .child(button("saved:next", "›", Action::Next, !busy && i + 1 < n));
            if saved.confirming {
                line = line
                    .child(button("saved:cancel", "取消", Action::Cancel, true))
                    .child(button("saved:confirm", "确认删除", Action::Delete, !busy));
            } else {
                line = line
                    .child(button("saved:restore", "恢复待播", Action::Restore, !busy))
                    .child(button("saved:delete", "删除", Action::Delete, !busy));
            }
            panel = panel.child(line);
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netease::OnlineSong;

    fn local(id: u64) -> QueuedTrack {
        QueuedTrack {
            id,
            track: QueueTrack::Local("old.flac".into(), None),
        }
    }

    fn mixed() -> Playlist {
        Playlist {
            name: "夜间待播".into(),
            tracks: vec![
                QueueTrack::Local("disc.flac".into(), Some(0.0)),
                QueueTrack::Online(OnlineSong {
                    provider: "netease".into(),
                    id: "song-123".into(),
                    title: "示例".into(),
                    artist: "Artist".into(),
                    album: "Album".into(),
                    album_id: Some("456".into()),
                    duration: 234.5,
                    cover_url: None,
                }),
                QueueTrack::Local("disc.flac".into(), Some(47.75)),
            ],
        }
    }

    #[gpui::test]
    fn clearing_while_fm_waits_cancels_late_results_and_can_be_undone(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext;
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, cx| {
            s.itinerary.scoped = true;
            s.itinerary.personal_fm = true;
            s.await_fm_tail(true, cx);
            assert!(s.fm.waiting());
            s.manage_pending(Action::Clear, cx);
            assert!(!s.personal_fm_active());
            assert!(!s.fm.waiting());
            s.manage_pending(Action::Undo, cx);
            assert!(s.personal_fm_active());
            assert!(!s.fm.waiting());
        });
    }

    #[gpui::test]
    fn pending_save_and_reload_in_an_isolated_profile(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext;
        let tmp = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, tmp.path().to_owned()));
        app.update(cx, |s, cx| {
            s.scan_rx = None;
            s.preview_queue_store(tmp.path());
            s.load_saved_lists(cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            assert!(s.saved_queues.ready);
            s.manual_queue.push_back(local(1));
            s.manage_pending(Action::Save, cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            assert_eq!(s.saved_queues.lists.len(), 1);
            s.preview_queue_store(tmp.path());
            s.manual_queue.clear();
            s.load_saved_lists(cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            s.manage_pending(Action::Restore, cx);
            assert_eq!(s.manual_queue.len(), 1);
            assert!(matches!(&s.manual_queue[0].track, QueueTrack::Local(path,None) if path == Path::new("old.flac")));
        });
    }

    #[test]
    fn persisted_playlist_keeps_online_ids_cue_and_order() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(FILE);
        assert!(read_lists(&path).unwrap().is_empty());
        write_lists(&path, &vec![Arc::new(mixed())]).unwrap();
        let lists = read_lists(&path).unwrap();
        assert_eq!(lists[0].name, "夜间待播");
        assert!(matches!(&lists[0].tracks[..],[
            QueueTrack::Local(a,Some(first)),QueueTrack::Online(song),QueueTrack::Local(b,Some(last))
        ] if a==b && *first==0. && *last==47.75 && song.id=="song-123" && song.album_id.as_deref()==Some("456")));
        write_lists(&path, &vec![]).unwrap();
        assert!(read_lists(&path).unwrap().is_empty());
        std::fs::write(&path, b"corrupt data").unwrap();
        assert!(read_lists(&path).is_err());
    }

    #[test]
    fn clearing_then_undoing_keeps_additions_and_scope() {
        for initial in [false, true] {
            let mut queue = VecDeque::from([local(1), local(2)]);
            let mut order = Itinerary::default();
            order.scoped = initial;
            let mut serial = 2;
            let undo = replace(&mut queue, &mut order, &mut serial, None);
            assert!(queue.is_empty());
            assert_eq!(order.scoped, initial);
            queue.push_back(local(3));
            undo.apply(&mut queue, &mut order);
            assert_eq!(queue.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2, 3]);
            assert_eq!(order.scoped, initial);
        }
    }

    #[test]
    fn restore_allocates_new_ids_and_undo_keeps_later_entries() {
        let mut queue = VecDeque::from([local(8)]);
        let mut order = Itinerary::default();
        order.previous.push_back(local(7).track);
        let mut serial = 8;
        let undo = replace(&mut queue, &mut order, &mut serial, Some(&mixed()));
        assert!(order.scoped);
        assert!(order.previous.is_empty());
        assert_eq!(serial, 11);
        assert_eq!(queue.iter().map(|e| e.id).collect::<Vec<_>>(), [9, 10, 11]);
        queue.pop_front();
        queue.push_front(local(12));
        undo.apply(&mut queue, &mut order);
        assert!(!order.scoped);
        assert_eq!(order.previous.len(), 1);
        assert_eq!(queue.iter().map(|e| e.id).collect::<Vec<_>>(), [8, 12]);
    }
}

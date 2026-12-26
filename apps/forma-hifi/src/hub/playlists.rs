//! One browser for editable local and mixed playlists, rule results and song sources.
use crate::i18n::text as t;
use super::*;
use crate::library_mgr::new_field;
use crate::state::saved_queues::{Language, Playlist, Rules};
use forma_ui::TextInput;
use gpui::Entity;
use std::sync::Arc;
mod files;
mod views;

#[derive(Clone, PartialEq, Eq)]
enum Source {
    Saved(usize),
    Local(String),
    Favorites,
    Library,
    Pending,
}
impl Source {
    fn writable(&self) -> bool {
        matches!(self, Self::Saved(_) | Self::Local(_))
    }
}
struct Editor {
    create: bool,
    name: Entity<TextInput>,
    folder: Entity<TextInput>,
    description: Entity<TextInput>,
    cover: Option<PathBuf>,
    rules: Option<Rules>,
}
#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Browse,
    Copy,
    Repair,
    ConfirmRemove,
    ConfirmDelete,
}
pub(crate) struct Manager {
    source: Source,
    list: Arc<Playlist>,
    selected: BTreeSet<usize>,
    editor: Option<Editor>,
    mode: Mode,
    search: Entity<TextInput>,
    rows: Vec<usize>,
    scroll: gpui::UniformListScrollHandle,
    folded: BTreeSet<String>,
}

impl Manager {
    fn read_only(&self) -> bool {
        !self.source.writable() || self.list.rules.is_some()
    }
    fn selection(&self) -> Vec<QueueTrack> {
        let indices: Vec<_> = if self.selected.is_empty() {
            self.rows.clone()
        } else {
            self.selected.iter().copied().collect()
        };
        indices
            .into_iter()
            .filter_map(|i| self.list.tracks.get(i).cloned())
            .collect()
    }
}

// Drop onto the destination row. Preserve relative order and duplicate occurrences.
fn reorder<T>(rows: &mut Vec<T>, selected: &BTreeSet<usize>, from: usize, to: usize) -> bool {
    if from >= rows.len() || to >= rows.len() || from == to {
        return false;
    }
    if !selected.contains(&from) {
        let track = rows.remove(from);
        rows.insert(to, track);
        return true;
    }
    if selected.contains(&to) {
        return false;
    }
    let offset = to - selected.range(..to).count() + usize::from(to > from);
    let mut moved = Vec::new();
    for (i, item) in std::mem::take(rows).into_iter().enumerate() {
        if selected.contains(&i) {
            moved.push(item);
        } else {
            rows.push(item);
        }
    }
    rows.splice(offset..offset, moved);
    true
}

impl AppState {
    pub(crate) fn open_playlist_manager(&mut self, cx: &mut Context<Self>) {
        self.can_save_collection(cx);
        self.playlist_select(self.default_playlist_source(), cx);
    }

    pub(super) fn new_smart_playlist(&mut self, cx: &mut Context<Self>) {
        self.open_playlist_manager(cx);
        self.playlist_edit(true, true, cx);
    }

    pub(crate) fn playlist_store_loaded(&mut self, cx: &mut Context<Self>) {
        if self.playlist_manager.as_ref().is_some_and(|m| {
            m.editor.is_none()
                && m.mode == Mode::Browse
                && m.selected.is_empty()
                && m.search.read(cx).value().is_empty()
        }) {
            self.playlist_store_changed(cx);
        }
    }

    pub(super) fn custom_playlist_art(&self, id: Option<&str>, size: f32) -> Option<AnyElement> {
        let id = id?;
        let path = self
            .playlist_store
            .playlists
            .iter()
            .find(|p| p.id == id)?
            .cover
            .as_ref()?;
        Some(
            div()
                .size(px(size))
                .rounded(px(cover_corner_radius(size)))
                .overflow_hidden()
                .child(
                    gpui::img(path.clone())
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                )
                .into_any_element(),
        )
    }

    fn default_playlist_source(&self) -> Source {
        let (lists, selected) = self.saved_playlists();
        if selected < lists.len() {
            Source::Saved(selected)
        } else if let Some(p) = self.playlist_store.playlists.first() {
            Source::Local(p.id.clone())
        } else if !self.manual_queue.is_empty() {
            Source::Pending
        } else if !self.saved_online().is_empty() || !self.playlist_store.favorites.is_empty() {
            Source::Favorites
        } else {
            Source::Library
        }
    }

    pub(crate) fn playlist_store_changed(&mut self, cx: &mut Context<Self>) {
        if self.playlist_manager.is_some() {
            self.playlist_select(self.default_playlist_source(), cx);
        }
    }
    pub(crate) fn local_playlist_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.playlist_store.playlists.iter().any(|p| p.id == id) {
            self.playlist_select(Source::Local(id.to_owned()), cx)
        } else {
            self.playlist_store_changed(cx)
        }
    }

    fn playlist_select(&mut self, source: Source, cx: &mut Context<Self>) {
        self.cancel_playlist_repair();
        let list = match &source {
            Source::Saved(i) => {
                let Some(list) = self.saved_playlists().0.get(*i).cloned() else {
                    return;
                };
                self.choose_saved_playlist(*i);
                self.resolve_smart_playlist(list)
            }
            Source::Local(id) => {
                let Some(p) = self.playlist_store.playlists.iter().find(|p| p.id == *id) else {
                    return;
                };
                // Local TrackKey normalizes the case, queues need the real catalog path.
                let mut tracks = p
                    .tracks
                    .iter()
                    .map(|k| QueueTrack::Local(k.path.clone().into(), k.cue_start))
                    .collect::<Vec<_>>();
                self.normalize_playlist_paths(&mut tracks);
                Arc::new(Playlist {
                    name: p.name.clone(),
                    folder: p.folder.clone(),
                    description: p.description.clone(),
                    cover: p.cover.clone(),
                    rules: None,
                    tracks,
                })
            }
            Source::Library => Arc::new(Playlist {
                name: t("本地曲库", "Library").into(),
                tracks: self
                    .tracks
                    .iter()
                    .map(|t| QueueTrack::Local(t.path.clone(), t.cue_start))
                    .collect(),
                ..Default::default()
            }),
            Source::Favorites => Arc::new(Playlist {
                name: t("本机收藏", "Favorites").into(),
                tracks: self.playlist_favorites(),
                ..Default::default()
            }),
            Source::Pending => Arc::new(Playlist {
                name: t("当前待播", "Up next").into(),
                tracks: self.manual_queue.iter().map(|q| q.track.clone()).collect(),
                ..Default::default()
            }),
        };
        let search = new_field(
            "manager:query",
            t("搜索歌名、歌手、专辑", "Title, artist or album"),
            "",
            175.,
            self.palette(),
            cx,
        );
        let owner = cx.weak_entity();
        search.update(cx, |input, _| {
            input.set_on_change(move |query, _, cx| {
                let _ = owner.update(cx, |s, cx| s.playlist_search(query, cx));
            })
        });
        let scroll = self
            .playlist_manager
            .as_ref()
            .filter(|m| m.source == source && m.search.read(cx).value().is_empty())
            .map(|m| m.scroll.clone())
            .unwrap_or_default();
        let mut folded = self
            .playlist_manager
            .take()
            .map(|m| m.folded)
            .unwrap_or_default();
        folded.remove(&list.folder);
        self.playlist_manager = Some(Manager {
            source,
            rows: (0..list.tracks.len()).collect(),
            list,
            search,
            selected: Default::default(),
            editor: None,
            mode: Mode::Browse,
            scroll,
            folded,
        });
        cx.notify();
    }
    fn playlist_search(&mut self, query: &str, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        let query = query.trim().to_lowercase();
        let rows=m.list.tracks.iter().enumerate().filter_map(|(i,track)|{
            (query.is_empty() || self.pick(track).is_some_and(|p|[p.title,p.artist,p.album].iter().any(|s|s.to_lowercase().contains(&query)))
                || matches!(track,QueueTrack::Local(path,_) if path.to_string_lossy().to_lowercase().contains(&query))).then_some(i)
        }).collect();
        let m = self.playlist_manager.as_mut().unwrap();
        m.rows = rows;
        m.scroll = Default::default();
        m.selected.clear();
        cx.notify();
    }

    pub(crate) fn playlist_back(&mut self, cx: &mut Context<Self>) {
        self.cancel_playlist_repair();
        let Some(m) = &mut self.playlist_manager else {
            return;
        };
        if m.editor.take().is_none() && m.mode == Mode::Browse {
            self.playlist_manager = None;
        } else {
            m.mode = Mode::Browse;
        }
        cx.notify();
    }

    fn playlist_edit(&mut self, create: bool, smart: bool, cx: &mut Context<Self>) {
        let p = self.palette();
        let Some(m) = &mut self.playlist_manager else {
            return;
        };
        let empty = Playlist::default();
        let list = if create { &empty } else { m.list.as_ref() };
        let rules = if create && smart {
            Some(Rules {
                recent: true,
                ..Default::default()
            })
        } else {
            list.rules
        };
        m.editor = Some(Editor {
            create,
            rules,
            cover: list.cover.clone(),
            name: new_field("manager:name", t("歌单名称", "Playlist name"), &list.name, 330., p, cx),
            folder: new_field(
                "manager:folder",
                t("输入文件夹名创建或归类，留空移出", "Folder name, or leave blank to remove"),
                &list.folder,
                330.,
                p,
                cx,
            ),
            description: new_field(
                "manager:desc",
                t("简介（选填）", "Description (optional)"),
                &list.description,
                330.,
                p,
                cx,
            ),
        });
        cx.notify();
    }

    fn playlist_submit(&mut self, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        let Some(edit) = &m.editor else {
            return;
        };
        let name = edit.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.show_toast(t("请输入歌单名称", "Enter a playlist name"), self.palette().error, cx);
            return;
        }
        let tracks = if edit.create {
            if edit.rules.is_none() && !m.selected.is_empty() {
                m.selection()
            } else {
                Vec::new()
            }
        } else {
            m.list.tracks.clone()
        };
        let p = Playlist {
            name,
            description: edit.description.read(cx).value().trim().to_owned(),
            folder: edit.folder.read(cx).value().trim().to_owned(),
            rules: edit.rules,
            cover: edit.cover.clone(),
            tracks,
        };
        if edit.create {
            self.store_playlist(None, Some(p), cx);
        } else {
            self.playlist_commit(Some(p), cx);
        }
    }
    fn playlist_commit(&mut self, list: Option<Playlist>, cx: &mut Context<Self>) {
        match self.playlist_manager.as_ref().map(|m| m.source.clone()) {
            Some(Source::Saved(i)) => {
                self.store_playlist(Some(i), list, cx);
            }
            Some(Source::Local(id)) => self.store_local_list(&id, list, cx),
            _ => {}
        }
    }

    fn playlist_move(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        if m.read_only() {
            return;
        }
        let mut list = m.list.as_ref().clone();
        if reorder(&mut list.tracks, &m.selected, from, to) {
            self.playlist_commit(Some(list), cx);
        }
    }
    fn playlist_remove(&mut self, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        if m.read_only() || m.selected.is_empty() {
            return;
        }
        let mut list = m.list.as_ref().clone();
        let mut i = 0;
        list.tracks.retain(|_| {
            let keep = !m.selected.contains(&i);
            i += 1;
            keep
        });
        self.playlist_commit(Some(list), cx);
    }
    fn playlist_copy(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        let Some(dest) = self
            .saved_playlists()
            .0
            .get(i)
            .filter(|d| d.rules.is_none())
        else {
            return;
        };
        let mut list = dest.as_ref().clone();
        list.tracks.extend(m.selection());
        self.store_playlist(Some(i), Some(list), cx);
    }
    fn playlist_copy_local(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(m) = &self.playlist_manager else {
            return;
        };
        let Some(dest) = self.playlist_store.playlists.iter().find(|l| l.id == id) else {
            return;
        };
        let mut seen = std::collections::HashSet::new();
        let mut tracks = dest
            .tracks
            .iter()
            .map(|t| {
                seen.insert((t.path.clone(), t.cue_start.map(f64::to_bits)));
                QueueTrack::Local(t.path.clone().into(), t.cue_start)
            })
            .collect::<Vec<_>>();
        for t in m.selection() {
            let QueueTrack::Local(path, cue) = &t else {
                return;
            };
            if seen.insert((
                forma_library::TrackKey::new(path, *cue).path,
                cue.map(f64::to_bits),
            )) {
                tracks.push(t);
            }
        }
        if tracks.len() == dest.tracks.len() {
            self.show_toast(t("这些曲目已在本地歌单中", "These tracks are already in that playlist"), self.palette().text_muted, cx);
            return;
        }
        let list = Playlist {
            name: dest.name.clone(),
            description: dest.description.clone(),
            folder: dest.folder.clone(),
            cover: dest.cover.clone(),
            rules: None,
            tracks,
        };
        self.store_local_list(id, Some(list), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn playlist_editor_roundtrips_metadata_selection_and_order(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_path_buf()));
        app.update(cx, |s, cx| {
            s.preview_queue_store(dir.path());
            s.open_playlist_manager(cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            let tracks = vec![
                QueueTrack::Local("file.flac".into(), Some(0.)),
                QueueTrack::Online(crate::catalog::fixture("qq", "23", "雨の夜", "花", 180.)),
                QueueTrack::Local("file.flac".into(), Some(42.5)),
            ];
            assert!(s.import_named_playlist("原歌单".into(), tracks, cx));
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            s.playlist_edit(false, false, cx);
            let e = s
                .playlist_manager
                .as_mut()
                .unwrap()
                .editor
                .as_mut()
                .unwrap();
            e.name.update(cx, |f, cx| f.set_value("测试歌单", cx));
            e.folder.update(cx, |f, cx| f.set_value("归档", cx));
            e.description.update(cx, |f, cx| f.set_value("周五", cx));
            e.cover = Some("art.png".into());
            s.playlist_submit(cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            s.playlist_manager.as_mut().unwrap().selected.extend([0, 1]);
            s.playlist_move(1, 2, cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            s.preview_queue_store(dir.path());
            s.open_playlist_manager(cx);
        });
        cx.run_until_parked();
        app.update(cx,|s,cx|{
            let m=s.playlist_manager.as_mut().unwrap();
            assert_eq!(m.list.name,"测试歌单");
            assert_eq!(m.list.folder,"归档");
            assert_eq!(m.list.description,"周五");
            assert_eq!(m.list.cover,Some("art.png".into()));
            assert!(matches!(&m.list.tracks[..],[QueueTrack::Local(_,Some(a)),QueueTrack::Local(_,Some(b)),QueueTrack::Online(_)] if *a==42.5 && *b==0.));
            m.selected.extend([0,1]);
            s.playlist_remove(cx);
        });
        cx.run_until_parked();
        app.update(cx, |s, cx| {
            assert_eq!(s.playlist_manager.as_ref().unwrap().list.tracks.len(), 1);
            s.playlist_back(cx);
            assert!(s.playlist_manager.is_none());
        });
    }
    #[test]
    fn playlist_block_drag_keeps_order_and_positions() {
        let mut rows = vec![0, 1, 2, 3, 4, 5];
        assert!(reorder(&mut rows, &BTreeSet::from([1, 3]), 1, 4));
        assert_eq!(rows, [0, 2, 4, 1, 3, 5]);
        assert!(reorder(&mut rows, &BTreeSet::from([3, 4]), 4, 0));
        assert_eq!(rows, [1, 3, 0, 2, 4, 5]);
        assert!(!reorder(&mut rows, &BTreeSet::from([0, 1]), 1, 0));
        assert!(reorder(&mut rows, &BTreeSet::new(), 5, 0));
        assert_eq!(rows, [5, 1, 3, 0, 2, 4]);
    }
}

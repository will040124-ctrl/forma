//! Shared storage for the playlist browser, queue snapshots and platform imports.
//! A dynamic list persists its rule only. Never turn yesterday's result into its source.
use super::*;
use crate::state::OrderedStateWriter;
use forma_library::TrackKey;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Language {
    #[default]
    Any,
    Kana,
    Han,
    Hangul,
    Latin,
}

impl Language {
    fn accepts(self, title: &str) -> bool {
        let contains = |start, end| title.chars().any(|c| (start..=end).contains(&c));
        let kana = contains('ぁ', 'ヿ') || contains('ｦ', 'ﾟ');
        let korean = contains('가', '힣');
        match self {
            Self::Any => true,
            Self::Kana => kana,
            Self::Han => !kana && !korean && contains('一', '鿿'),
            Self::Hangul => korean,
            Self::Latin => {
                !kana
                    && !korean
                    && !contains('一', '鿿')
                    && title.chars().any(|c| c.is_ascii_alphabetic())
            }
        }
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Rules {
    pub recent: bool,
    pub lossless: bool,
    pub unfinished: bool,
    pub language: Language,
}

fn key(track: &QueueTrack) -> String {
    match track {
        QueueTrack::Online(s) => format!("{}:{}:{}", s.provider.len(), s.provider, s.id),
        QueueTrack::Local(path, cue) => format!("L:{cue:?}:{}", TrackKey::new(path, *cue).path),
    }
}

fn is_recent(date: Option<i64>, now: i64) -> bool {
    date.is_some_and(|t| (now.saturating_sub(30 * 86400)..=now).contains(&t))
}

const DATES: &str = "playlist-favorite-dates.json";

impl AppState {
    fn favorite_dates(&mut self) -> &mut HashMap<String, i64> {
        self.saved_queues.dates.get_or_insert_with(|| {
            app_profile_dir()
                .and_then(|d| std::fs::File::open(d.join(DATES)).ok())
                .and_then(|f| serde_json::from_reader(f.take(MAX_BYTES)).ok())
                .unwrap_or_default()
        })
    }

    pub(in crate::state) fn date_favorite(&mut self, track: &QueueTrack, liked: bool) {
        static WRITER: OrderedStateWriter = OrderedStateWriter::new();
        let dates = self.favorite_dates();
        if liked {
            dates.insert(key(track), chrono::Utc::now().timestamp());
        } else {
            dates.remove(&key(track));
        }
        if let Some(dir) = app_profile_dir() {
            let next = dates.clone();
            WRITER.write_with(
                dir.join(DATES),
                move || serde_json::to_string(&next).ok(),
                false,
            );
        }
    }

    pub(crate) fn playlist_favorites(&self) -> Vec<QueueTrack> {
        self.resolved_favorite_indices()
            .into_iter()
            .map(|i| {
                let t = &self.tracks[i];
                QueueTrack::Local(t.path.clone(), t.cue_start)
            })
            .chain(self.saved_online().iter().cloned().map(QueueTrack::Online))
            .collect()
    }

    pub(crate) fn resolve_smart_playlist(&mut self, list: Arc<Playlist>) -> Arc<Playlist> {
        let Some(rules) = list.rules else {
            return list;
        };
        let now = chrono::Utc::now().timestamp();
        let mut tracks = if rules.recent {
            let favorites = self.playlist_favorites();
            let dates = self.favorite_dates();
            let mut entries = favorites
                .into_iter()
                .filter_map(|t| {
                    let date = dates.get(&key(&t)).copied();
                    is_recent(date, now).then_some((date, t))
                })
                .collect::<Vec<_>>();
            entries.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
            entries.into_iter().map(|(_, track)| track).collect()
        } else if rules.unfinished {
            self.listening_log()
                .map(|(_, track)| track.clone())
                .collect()
        } else {
            self.tracks
                .iter()
                .map(|t| QueueTrack::Local(t.path.clone(), t.cue_start))
                .chain(
                    self.saved_online()
                        .iter()
                        .filter(|s| self.linked_download(s).is_none())
                        .cloned()
                        .map(QueueTrack::Online),
                )
                .collect::<Vec<_>>()
        };
        let mut latest = HashMap::new();
        if rules.unfinished {
            for (row, t) in self.listening_log() {
                latest
                    .entry(key(t))
                    .or_insert(!row.complete && row.heard.is_some_and(|v| v > 0.));
            }
        }
        let mut seen = HashSet::new();
        tracks.retain(|t| {
            let id = key(t);
            if (rules.unfinished && latest.get(&id) != Some(&true)) || !seen.insert(id) {
                return false;
            }
            let (title, index) = match t {
                QueueTrack::Local(path, cue) => {
                    let Some(i) = self.find_local_track(path, *cue) else {
                        return false;
                    };
                    (&self.tracks[i].title, Some(i))
                }
                QueueTrack::Online(s) => (&s.title, self.linked_download(s)),
            };
            rules.language.accepts(title)
                && (!rules.lossless || index.is_some_and(|i| self.tracks[i].lossless))
        });
        Arc::new(Playlist {
            tracks,
            ..list.as_ref().clone()
        })
    }

    pub(crate) fn saved_playlists(&self) -> (&[Arc<Playlist>], usize) {
        (&self.saved_queues.lists, self.saved_queues.selected)
    }

    pub(crate) fn choose_saved_playlist(&mut self, index: usize) {
        self.saved_queues.selected = index;
        self.saved_queues.confirming = false;
    }

    pub(crate) fn selected_playlist(&self) -> Option<(String, Vec<QueueTrack>)> {
        let (lists, index) = self.saved_playlists();
        let list = lists.get(index).filter(|p| p.rules.is_none())?;
        Some((list.name.clone(), list.tracks.clone()))
    }

    pub(crate) fn commit_playlist_repair(
        &mut self,
        tracks: Vec<QueueTrack>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (lists, index) = self.saved_playlists();
        let Some(current) = lists.get(index).filter(|p| p.rules.is_none()) else {
            return false;
        };
        let list = Playlist {
            tracks,
            ..current.as_ref().clone()
        };
        self.store_playlist(Some(index), Some(list), cx)
    }

    pub(crate) fn import_named_playlist(
        &mut self,
        name: String,
        tracks: Vec<QueueTrack>,
        cx: &mut Context<Self>,
    ) -> bool {
        !tracks.is_empty()
            && self.store_playlist(
                None,
                Some(Playlist {
                    name,
                    tracks,
                    ..Default::default()
                }),
                cx,
            )
    }

    pub(crate) fn store_playlist(
        &mut self,
        index: Option<usize>,
        list: Option<Playlist>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.store_playlist_with_message(index, list, t("歌单已更新", "Playlist updated"), cx)
    }

    pub(crate) fn store_playlist_with_message(
        &mut self,
        index: Option<usize>,
        mut list: Option<Playlist>,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_save_collection(cx) {
            return false;
        }
        if let Some(p) = &mut list
            && p.rules.is_some()
        {
            p.tracks.clear();
        }
        let mut lists = self.saved_queues.lists.clone();
        let selected = match (index, list) {
            (Some(i), Some(p)) if i < lists.len() => {
                lists[i] = Arc::new(p);
                i
            }
            (Some(i), None) if i < lists.len() => {
                lists.remove(i);
                i.min(lists.len().saturating_sub(1))
            }
            (None, Some(p)) => {
                lists.insert(0, Arc::new(p));
                0
            }
            _ => return false,
        };
        self.saved_queues.confirming = false;
        self.persist_saved_lists(lists, selected, message, cx);
        true
    }

    pub(crate) fn store_local_list(
        &mut self,
        id: &str,
        list: Option<Playlist>,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.playlist_store.clone();
        if let Some(p) = list {
            if !next.rename_playlist(id, &p.name) {
                return;
            }
            let Some(local) = next.playlists.iter_mut().find(|p| p.id == id) else {
                return;
            };
            local.description = p.description;
            local.cover = p.cover;
            local.folder = p.folder;
            local.tracks = p
                .tracks
                .into_iter()
                .filter_map(|track| match track {
                    QueueTrack::Local(path, cue) => Some(TrackKey::new(&path, cue)),
                    QueueTrack::Online(_) => None,
                })
                .collect();
        } else if !next.delete_playlist(id) {
            return;
        }
        if let Some(path) = crate::state::playlists_path()
            && next.save(&path).is_err()
        {
            self.show_toast(t("本地歌单保存失败", "Couldn’t save the local playlist"), self.palette().error, cx);
            return;
        }
        self.playlist_store = next;
        self.hub_album = None;
        self.trigger_collection_reveal();
        self.local_playlist_changed(id, cx);
        self.show_toast(t("本地歌单已更新", "Local playlist updated"), self.palette().accent, cx);
    }

    pub(crate) fn playlist_play(
        &mut self,
        mut tracks: Vec<QueueTrack>,
        play: bool,
        cx: &mut Context<Self>,
    ) {
        if play {
            tracks.retain(|t| self.queued_track_available(t));
            if tracks.is_empty() {
                self.show_toast(
                    t("没有可播放的曲目，请检查曲库或音源", "No playable tracks. Check the library or music source."),
                    self.palette().text_muted,
                    cx,
                );
                return;
            }
            self.playlist_manager = None;
            self.play_history_queue(tracks, cx);
        } else {
            self.materialize_tail();
            self.saved_queues.invalidate_undo();
            let count = tracks.len();
            for track in tracks {
                let item = self.queued(track);
                self.manual_queue.push_back(item);
            }
            self.refresh_playback_successor();
            self.save_queue(false);
            self.show_toast(
                crate::ui_format!("已加入队尾 · {}", "Added to queue · {}", crate::i18n::tracks(count)),
                self.palette().accent,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[gpui::test]
    fn playlist_combined_rules_use_favorite_date_and_latest_play(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            s.scan_rx = None;
            let mut track = crate::hub::native_preview::demo_track();
            track.title = "雨の夜".into();
            let local = QueueTrack::Local(track.path.clone(), None);
            s.tracks = vec![track];
            s.rebuild_local_shelves();
            let rule = Arc::new(Playlist {
                rules: Some(Rules {
                    lossless: true,
                    language: Language::Kana,
                    recent: true,
                    unfinished: true,
                }),
                ..Default::default()
            });
            s.toggle_local_favorite(0, cx);
            assert!(s.resolve_smart_playlist(rule.clone()).tracks.is_empty());
            s.demo_history_row(local.clone(), 1000, Some(4.), false);
            assert_eq!(s.resolve_smart_playlist(rule.clone()).tracks.len(), 1);
            s.tracks[0].lossless = false;
            assert!(s.resolve_smart_playlist(rule.clone()).tracks.is_empty());
            s.tracks[0].lossless = true;
            s.demo_history_row(local, 1005, Some(180.), true);
            assert!(s.resolve_smart_playlist(rule).tracks.is_empty());
        });
    }

    #[test]
    fn playlist_date_and_script_filters() {
        let now = 1_800_000_000;
        assert!(!is_recent(None, now));
        assert!(!is_recent(Some(now + 1), now));
        assert!(is_recent(Some(now - 30 * 86400), now));
        assert!(!is_recent(Some(now - 30 * 86400 - 1), now));
        assert!(Language::Kana.accepts("雨の夜"));
        assert!(!Language::Han.accepts("雨の夜"));
        assert!(Language::Han.accepts("夜雨"));
        assert!(Language::Hangul.accepts("노래"));
        assert!(Language::Latin.accepts("Sky"));
    }

    #[test]
    fn old_playlist_schema_survives_and_cue_keys_are_distinct() {
        let p: Playlist = serde_json::from_str(r#"{"name":"Old","tracks":[]}"#).unwrap();
        assert!(p.rules.is_none() && p.cover.is_none() && p.folder.is_empty());
        assert_ne!(
            key(&QueueTrack::Local("disc".into(), None)),
            key(&QueueTrack::Local("disc".into(), Some(0.)))
        );
    }
}

//! A station borrows the normal scoped queue and its transport controls.
//! Only the original return point is retained across subsequent station changes.
use crate::i18n::text as t;
use super::*;
use crate::sonic::Profile;
use forma_library::Track;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const NEIGHBORS: usize = 24;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Radio(Option<Arc<Station>>);

#[derive(Clone, Serialize, Deserialize)]
struct Station {
    original: Arc<ReturnPoint>,
    songs: Vec<(PathBuf, Option<f64>, Reason)>,
    #[serde(skip)]
    by_path: OnceLock<Vec<usize>>,
}

impl Station {
    // A map route may span the whole library. Look up visible rows by their
    // persistent identity, without copying paths or scanning all songs per row.
    fn reason(&self, track: &Track) -> Option<Reason> {
        let by_path = self.by_path.get_or_init(|| {
            let mut indices: Vec<_> = (0..self.songs.len()).collect();
            indices.sort_unstable_by(|&a, &b| self.songs[a].0.cmp(&self.songs[b].0));
            indices
        });
        let start = by_path.partition_point(|&i| self.songs[i].0 < track.path);
        by_path[start..]
            .iter()
            .map(|&i| &self.songs[i])
            .take_while(|(path, _, _)| *path == track.path)
            .find_map(|(_, cue, reason)| cue_matches(track.cue_start, *cue).then_some(*reason))
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct ReturnPoint {
    current: Option<QueueTrack>,
    position: f64,
    playing: bool,
    history_id: Option<u64>,
    manual: VecDeque<QueuedTrack>,
    itinerary: itinerary::Itinerary,
    online: Vec<netease::OnlineSong>,
    cursor: usize,
    shuffled: HashSet<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    additions: Vec<QueueTrack>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Reason {
    Seed,
    Selected,
    Similar(Profile, Profile),
    Favorite,
    Recent,
}

// Keep CUE slices distinct even when the source or measured content repeats.
// Fall back to tags and duration only when either recording digest is unknown.
#[derive(Default)]
struct Recordings {
    locations: HashSet<(String, Option<u64>)>,
    digests: HashSet<(u64, Option<u64>)>,
    versions: HashMap<(String, String, Option<u64>), Vec<(f64, u64)>>,
}

impl Recordings {
    fn insert(&mut self, track: &Track, recording: u64) -> bool {
        let cue = track.cue_start.map(|s| (s * 1000.).round() as u64);
        let path = forma_library::TrackKey::from_track(track).path;
        if !self.locations.insert((path, cue))
            || (recording != 0 && self.digests.contains(&(recording, cue)))
        {
            return false;
        }
        let artist = track.artist.trim().to_lowercase();
        let title = track.title.trim().to_lowercase();
        if !artist.is_empty()
            && !title.is_empty()
            && track.duration.is_finite()
            && track.duration > 0.
        {
            let versions = self.versions.entry((artist, title, cue)).or_default();
            if versions.iter().any(|&(duration, digest)| {
                (recording == 0 || digest == 0) && (track.duration - duration).abs() <= 1.
            }) {
                return false;
            }
            versions.push((track.duration, recording));
        }
        if recording != 0 {
            self.digests.insert((recording, cue));
        }
        true
    }
}

impl AppState {
    pub(super) fn relink_station(&mut self, old: &std::path::Path, new: &std::path::Path) {
        let Some(station) = self.radio.0.as_mut() else { return; };
        let station = Arc::make_mut(station);
        for (path, _, _) in &mut station.songs {
            if maintenance::same_path(path, old) { *path = new.to_owned(); }
        }
        station.by_path.take();
        let saved = Arc::make_mut(&mut station.original);
        for track in saved.current.iter_mut().chain(&mut saved.additions)
            .chain(&mut saved.itinerary.previous).chain(saved.manual.iter_mut().map(|q| &mut q.track)) {
            maintenance::remap(track, old, new);
        }
    }

    pub(crate) fn radio_active(&self) -> bool {
        self.radio.0.is_some()
    }

    pub(crate) fn is_map_preview(&self, index: usize) -> bool {
        self.radio.0.as_ref().is_some_and(|station| {
            matches!(station.songs.as_slice(), [(path, cue, Reason::Selected)]
                if self.tracks.get(index).is_some_and(|t|
                    t.path == *path && cue_matches(t.cue_start, *cue)))
        })
    }

    pub(crate) fn radio_reason(&self, index: usize) -> Option<&'static str> {
        let station = self.radio.0.as_ref()?;
        let track = self.tracks.get(index)?;
        Some(match station.reason(track)? {
            Reason::Seed => t("电台起点", "Radio seed"),
            Reason::Selected => t("来自地图选区", "From your map selection"),
            Reason::Favorite => t("声音相近 · 已收藏", "Similar sound · Liked"),
            Reason::Recent => t("声音相近 · 近 30 天完整听过", "Similar sound · Played in full in the last 30 days"),
            // Preserve the original explanation across rescans and cache eviction.
            Reason::Similar(a, b) => a.reason(b),
        })
    }

    fn radio_preference(&self) -> impl Fn(usize, Profile, Profile) -> (f32, Reason) + '_ {
        let stats = self.listening_stats();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        move |i, source, other| {
            if self.is_local_track_favorite(i) {
                (0.04, Reason::Favorite)
            } else if stats
                .get(i)
                .is_some_and(|s| s.last_complete && s.last <= now && now - s.last <= 30 * 86400)
            {
                (0.02, Reason::Recent)
            } else {
                (0., Reason::Similar(source, other))
            }
        }
    }

    fn radio_order(&self, seed: usize, selection: &[usize]) -> Vec<(usize, Reason)> {
        let mut seen = Recordings::default();
        let mut order = Vec::new();
        let mut add = |i: usize, reason| {
            if let Some(track) = self.tracks.get(i)
                && seen.insert(track, self.sonic.profile(i).map_or(0, |p| p.recording))
            {
                order.push((i, reason));
                true
            } else {
                false
            }
        };
        if !selection.is_empty() {
            if selection.contains(&seed) {
                add(seed, Reason::Selected);
            }
            for &i in selection {
                add(i, Reason::Selected);
            }
            return order;
        }
        if !add(seed, Reason::Seed) {
            return Vec::new();
        }
        let Some(source) = self.sonic.profile(seed) else {
            return Vec::new();
        };
        let preference = self.radio_preference();
        let mut candidates: Vec<_> = self
            .sonic
            .neighbors(seed, NEIGHBORS * 4)
            .into_iter()
            .filter_map(|n| {
                let other = self.sonic.profile(n.index)?;
                let (bonus, reason) = preference(n.index, source, other);
                Some((n.index, n.score + bonus, reason))
            })
            .collect();
        candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut remaining = NEIGHBORS;
        for (i, _, reason) in candidates {
            if add(i, reason) {
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
        order
    }

    /// A blend includes the original choices, then expands beyond them.
    /// "Play selection" deliberately keeps the closed route instead.
    fn blended_order(&self, selected: &[usize]) -> Vec<(usize, Reason)> {
        let Some(&first) = selected.first() else {
            return Vec::new();
        };
        let mut order = self.radio_order(first, selected);
        let mut seen = Recordings::default();
        let seeds: Vec<_> = order
            .iter()
            .filter_map(|&(i, _)| {
                let p = self.sonic.profile(i)?;
                seen.insert(&self.tracks[i], p.recording);
                Some(p)
            })
            .collect();
        if seeds.is_empty() || order.len() != seeds.len() {
            return Vec::new();
        }
        order[0].1 = Reason::Seed;
        let mut candidates: Vec<_> = self
            .sonic
            .indices()
            .iter()
            .filter_map(|&i| {
                let other = self.sonic.profile(i)?;
                let mut closest = seeds[0];
                let mut best = -1.;
                let mut total = 0.;
                for &p in &seeds {
                    let score = p.similarity(other);
                    total += score;
                    if score > best {
                        best = score;
                        closest = p;
                    }
                }
                // Include music close to an individual seed without letting a
                // single outlier eclipse the group's shared traits.
                let score = 0.7 * total / seeds.len() as f32 + 0.3 * best;
                Some((i, score, closest, other))
            })
            .collect();
        candidates.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let preference = self.radio_preference();
        let mut ranked: Vec<_> = candidates
            .into_iter()
            .take(NEIGHBORS * 4 + seeds.len())
            .map(|(i, score, closest, other)| {
                let (bonus, reason) = preference(i, closest, other);
                (i, score + bonus, reason, other.recording)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (i, _, reason, recording) in ranked {
            if order.len() >= NEIGHBORS + seeds.len() {
                break;
            }
            if let Some(track) = self.tracks.get(i)
                && seen.insert(track, recording)
            {
                order.push((i, reason));
            }
        }
        order
    }

    pub(crate) fn start_blend(&mut self, selected: &[usize], cx: &mut Context<Self>) {
        if selected.iter().any(|&i| self.sonic.profile(i).is_none()) {
            self.analyze_tracks(selected, cx);
            self.show_toast(
                t("请等所选歌曲分析完成后再启动电台", "Wait for analysis to finish before starting radio"),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        let order = self.blended_order(selected);
        if !order
            .iter()
            .any(|(_, why)| matches!(why, Reason::Similar(..)))
        {
            self.show_toast(
                t("暂无选区以外的推荐，可以直接播放选区", "No other matches. You can play the selection directly."),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        self.play_station(order, cx);
    }

    pub(crate) fn sound_picks(&self, seed: usize) -> Vec<(usize, &'static str)> {
        self.radio_order(seed, &[])
            .into_iter()
            .skip(1)
            .take(4)
            .filter_map(|(i, r)| {
                Some((
                    i,
                    match r {
                        Reason::Favorite => t("声音相近 · 已收藏", "Similar sound · Liked"),
                        Reason::Recent => t("声音相近 · 最近听过", "Similar sound · Recently played"),
                        Reason::Similar(a, b) => a.reason(b),
                        _ => return None,
                    },
                ))
            })
            .collect()
    }

    fn radio_return_point(&self, snapshot: &Snapshot) -> ReturnPoint {
        let current = self.current_queue_track();
        let matched = self.snapshot_matches_track(snapshot);
        let position = if matched {
            if snapshot.ended {
                0.
            } else {
                self.position_with_seek(snapshot)
            }
        } else {
            match (&current, &self.last_checkpoint) {
                (
                    Some(QueueTrack::Local(path, cue)),
                    Some(LastSession::Local(saved, pos, start)),
                ) if absolute_session_path(path) == *saved && cue_matches(*cue, *start) => *pos,
                (Some(QueueTrack::Online(_)), _) => self.online_resume_position.unwrap_or(0.),
                _ => 0.,
            }
        };
        ReturnPoint {
            current,
            position: position.max(0.),
            playing: matched && snapshot.playing,
            history_id: self.radio_history_id(),
            manual: self.manual_queue.clone(),
            itinerary: self.itinerary.clone(),
            online: self.online_queue.clone(),
            cursor: self.online_queue_pos,
            shuffled: self.shuffle_played.clone(),
            additions: Vec::new(),
        }
    }

    pub(crate) fn start_radio(&mut self, seed: usize, selection: &[usize], cx: &mut Context<Self>) {
        let order = self.radio_order(seed, selection);
        if order.len() < 2 {
            let message = if selection.is_empty() {
                t("暂时没有可播的相似曲目，请先分析更多本地歌曲", "Analyze more local tracks to find similar music")
            } else {
                t("请在地图上选择至少两首不同的歌曲", "Select at least two different tracks on the map")
            };
            self.show_toast(message, self.palette().text_muted, cx);
            return;
        }
        self.play_station(order, cx);
    }

    // A map route can be a single preview, including when several files
    // represent one recording. An empty selection must never start a radio.
    pub(crate) fn start_map_route(&mut self, selection: &[usize], cx: &mut Context<Self>) {
        if let Some(&first) = selection.first() {
            self.play_station(self.radio_order(first, selection), cx);
        }
    }

    pub(crate) fn online_map_route(&mut self, songs:Vec<netease::OnlineSong>, enqueue:bool, cx:&mut Context<Self>){
        if songs.is_empty(){return;}
        let count=songs.len();
        let tracks=songs.into_iter().map(QueueTrack::Online);
        if enqueue{
            if let Some(station)=self.radio.0.as_mut(){
                Arc::make_mut(&mut Arc::make_mut(station).original).additions.extend(tracks);
            }else{
                self.saved_queues.invalidate_undo();
                for track in tracks{
                    let entry=self.queued(track);
                    self.manual_queue.push_back(entry);
                }
                self.refresh_playback_successor();
            }
            self.save_queue(false);
            self.show_toast(crate::ui_format!("已加入 {count} 首在线歌曲", "Online tracks queued · {count}"),self.palette().accent,cx);
        }else{
            let snapshot=self.engine.snapshot();
            self.sync_gapless_track(&snapshot,cx);
            let original=self.radio.0.as_ref().map_or_else(||Arc::new(self.radio_return_point(&snapshot)),|s|s.original.clone());
            self.radio=Radio(Some(Arc::new(Station{original,songs:Vec::new(),by_path:OnceLock::new()})));
            self.play_history_queue(tracks.collect(),cx);
        }
    }

    pub(crate) fn queue_map_selection(&mut self, selection: &[usize], cx: &mut Context<Self>) {
        let Some(&first) = selection.first() else {
            return;
        };
        let order = self.radio_order(first, selection);
        let count = order.len();
        if count == 0 {
            return;
        }
        let Some(station) = self.radio.0.as_mut() else {
            let indices: Vec<_> = order.into_iter().map(|(i, _)| i).collect();
            self.queue_local_collection(&indices, cx);
            return;
        };
        // Keep the audition scoped. User additions follow the saved queue
        // through further previews, station changes and application restarts.
        let saved = Arc::make_mut(&mut Arc::make_mut(station).original);
        saved.additions.extend(order.into_iter().map(|(i, _)| {
            let t = &self.tracks[i];
            QueueTrack::Local(t.path.clone(), t.cue_start)
        }));
        self.save_queue(false);
        self.show_toast(
            crate::ui_format!("已将 {}加入原队列", "Added to original queue · {}", crate::i18n::tracks(count)),
            self.palette().accent,
            cx,
        );
    }

    fn play_station(&mut self, order: Vec<(usize, Reason)>, cx: &mut Context<Self>) {
        let Some(&(start, reason)) = order.first() else {
            return;
        };
        let snapshot = self.engine.snapshot();
        self.sync_gapless_track(&snapshot, cx);
        let original = self.radio.0.as_ref().map_or_else(
            || Arc::new(self.radio_return_point(&snapshot)),
            |s| s.original.clone(),
        );
        self.reset_order();
        self.shuffle_played.clear();
        let mut songs = Vec::with_capacity(order.len());
        for &(i, reason) in &order {
            let track = &self.tracks[i];
            if !songs.is_empty() {
                self.next_queue_id = self.next_queue_id.wrapping_add(1);
                self.manual_queue.push_back(QueuedTrack {
                    id: self.next_queue_id,
                    track: QueueTrack::Local(track.path.clone(), track.cue_start),
                });
            }
            songs.push((track.path.clone(), track.cue_start, reason));
        }
        self.radio = Radio(Some(Arc::new(Station {
            original,
            songs,
            by_path: OnceLock::new(),
        })));
        if self.selected == Some(start)
            && self.snapshot_matches_track(&snapshot)
            && !snapshot.ended
            && snapshot.duration > 0.
            && self.listening.b.is_none()
        {
            // Keep a playing seed in the same listening session.
            if !snapshot.playing {
                self.engine.command(Command::Resume);
                self.transport_wake.notify_one();
            }
            self.remember_shuffled(start);
            self.refresh_playback_successor();
            self.save_queue(false);
            cx.notify();
        } else {
            self.play_index_in(start, false, cx);
        }
        if order.len() > 1 {
            let label = if matches!(reason, Reason::Selected) {
                t("音乐地图", "Music Map")
            } else {
                t("私人电台", "My radio")
            };
            self.show_toast(
                format!("{label} · {}", crate::i18n::tracks(order.len())),
                self.palette().accent,
                cx,
            );
        }
    }

    pub(crate) fn restore_radio(&mut self, cx: &mut Context<Self>) {
        let Some(station) = self.radio.0.as_ref() else {
            return;
        };
        let saved = station.original.clone();
        let local = match &saved.current {
            Some(QueueTrack::Local(path, cue)) => self.find_local_track(path, *cue),
            _ => None,
        };
        let missing = local.is_none() && matches!(saved.current, Some(QueueTrack::Local(..)));
        if missing && self.scan_rx.is_some() {
            self.show_toast(
                t("正在扫描曲库，请稍后返回原队列", "Library scan in progress. Restore the queue when it finishes."),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        self.radio = Radio::default();
        self.saved_queues.invalidate_undo();
        self.cancel_online_request();
        self.listening.reset_marks();
        self.seek_intent = None;
        self.full_seek_preview.set(None);
        self.online_resume_position = None;
        self.online_play_error = None;
        self.local_requested_at = None;
        self.now_quality.clear();
        self.online_status.clear();
        self.song_palette = NEUTRAL_ART_LIGHT;
        self.manual_queue.clone_from(&saved.manual);
        self.fm.reset();
        self.itinerary.clone_from(&saved.itinerary);
        self.online_queue.clone_from(&saved.online);
        self.online_queue_pos = saved.cursor;
        self.shuffle_played.clone_from(&saved.shuffled);
        for item in &self.manual_queue {
            self.next_queue_id = self.next_queue_id.max(item.id);
        }
        self.restore_radio_history(if missing { None } else { saved.history_id });
        self.transport_wake.notify_one();
        if let Some(i) = local {
            self.local_requested_at = Some(Instant::now());
            self.restore_last_session(i, saved.position, cx);
            if saved.position == 0. {
                self.attach_active_history();
            }
            if saved.playing {
                self.engine.command(Command::Resume);
            }
        } else {
            self.engine.command(Command::Stop);
            self.selected = None;
            self.now_online = None;
            self.clear_missing_local_lyrics();
            if let Some(QueueTrack::Online(song)) = &saved.current {
                self.restore_online_session(song.clone(), saved.position, cx);
                if saved.position == 0. {
                    self.attach_active_history();
                }
                if saved.playing {
                    self.toggle_play_in(false, cx);
                }
            } else {
                if let Some(track) = &saved.current {
                    self.next_queue_id = self.next_queue_id.wrapping_add(1);
                    self.manual_queue.push_front(QueuedTrack {
                        id: self.next_queue_id,
                        track: track.clone(),
                    });
                }
                self.playback_generation = self.playback_generation.wrapping_add(1);
                self.last_checkpoint = None;
                LastSession::clear();
            }
        }
        if let Some(checkpoint) = &self.last_checkpoint {
            checkpoint.save(false);
        }
        if !saved.additions.is_empty() {
            // Only the restored context can materialize the original album
            // or online tail. Allocate IDs here to avoid persisted collisions.
            self.materialize_tail();
            for track in &saved.additions {
                self.next_queue_id = self.next_queue_id.wrapping_add(1);
                self.manual_queue.push_back(QueuedTrack {
                    id: self.next_queue_id,
                    track: track.clone(),
                });
            }
        }
        self.save_queue(false);
        self.refresh_playback_successor();
        let message = if missing {
            t("原曲暂时不可用，已保留在待播首位", "Original track unavailable. It remains first in the queue.")
        } else {
            t("已返回原队列", "Original queue restored")
        };
        self.show_toast(message, self.palette().accent, cx);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::hub::native_preview::demo_track;
    use gpui::TestAppContext;

    fn catalog(state: &mut AppState) {
        state.scan_rx = None;
        state.repeat = RepeatMode::Off;
        state.shuffle = false;
        state.tracks = (0..6)
            .map(|i| {
                let mut t = demo_track();
                t.title = format!("Track {i}");
                t.path = format!("track-{i}.flac").into();
                if i < 2 {
                    t.path = "disc.flac".into();
                    t.cue_start = Some(i as f64 * 188.);
                    t.title = "Untitled".into();
                }
                t
            })
            .collect();
    }

    #[test]
    fn dedupe_does_not_discard_sibling_cues_or_different_edits() {
        let mut seen = Recordings::default();
        let mut t = demo_track();
        assert!(seen.insert(&t, 0));
        assert!(!seen.insert(&t, 0));
        t.path = "copy.wav".into();
        t.artist = " FORMA ".into();
        t.duration += 0.2;
        assert!(!seen.insert(&t, 11));
        t.path = "edit.wav".into();
        t.duration += 4.;
        assert!(seen.insert(&t, 11));
        t.path = "different-take.wav".into();
        assert!(seen.insert(&t, 12));
        for offset in [0., 188.] {
            t.cue_start = Some(offset);
            assert!(seen.insert(&t, 12));
            assert!(!seen.insert(&t, 12));
        }
    }

    #[gpui::test]
    fn renamed_recordings_play_once_in_neighbors_and_selection(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, _| {
            catalog(s);
            s.tracks[2].title = "FirstLight".into();
            s.tracks[3].title = "SeaWind".into();
            for (i, recording) in [7, 7, 42, 42, 67, 67].into_iter().enumerate() {
                s.sonic.insert_profile(
                    i,
                    Profile {
                        energy: 0.5,
                        recording,
                        ..Default::default()
                    },
                );
            }
            let indices = |seed, selection: &[usize]| {
                s.radio_order(seed, selection)
                    .into_iter()
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>()
            };
            assert_eq!(indices(2, &[]), vec![2, 0, 1, 4]);
            assert_eq!(indices(3, &[2, 3, 5, 4, 0, 1]), vec![3, 5, 0, 1]);
        });
    }

    #[gpui::test]
    fn map_preview_and_duplicate_only_routes_never_advance_outside_the_selection(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            s.play_from_selection(&[0, 1, 2], 1, cx);
            let pending_id = s.manual_queue[0].id;
            s.start_map_route(&[], cx);
            s.start_map_route(&[99], cx);
            assert!(!s.radio_active());
            assert_eq!(s.selected, Some(1));
            for i in [3, 4] {
                s.sonic.insert_profile(
                    i,
                    Profile {
                        recording: 42,
                        ..Default::default()
                    },
                );
            }
            for route in [&[5][..], &[4, 3, 3, 99][..]] {
                s.start_map_route(route, cx);
                assert!(s.is_map_preview(route[0]));
                assert!(s.manual_queue.is_empty());
                assert!(s.itinerary.previous.is_empty());
                assert!(!s.can_step_playback(1));
                assert_eq!(s.next_gapless_local_index(), None);
                s.step_playback(1, cx);
                assert_eq!(s.selected, Some(route[0]));
            }
            s.restore_radio(cx);
            assert_eq!(s.selected, Some(1));
            assert_eq!(s.manual_queue[0].id, pending_id);
            s.step_playback(-1, cx);
            assert_eq!(s.selected, Some(0));
        });
    }

    #[gpui::test]
    fn map_additions_survive_route_changes_and_follow_the_original_queue(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            s.play_from_selection(&[2, 3], 0, cx);
            s.start_map_route(&[5, 4], cx);
            s.queue_map_selection(&[0, 0, 1], cx);
            assert!(!s.is_map_preview(5));
            assert_eq!(s.manual_queue.len(), 1);
            s.step_playback(1, cx);
            assert_eq!(s.selected, Some(4));
            assert!(!s.can_step_playback(1));
            assert_eq!(s.radio_reason(0), None);
            s.start_map_route(&[5], cx);
            s.radio = serde_json::from_slice(&serde_json::to_vec(&s.radio).unwrap()).unwrap();
            s.next_queue_id = 0;
            s.tracks.swap(0, 4);
            s.restore_radio(cx);
            assert_eq!(s.selected, Some(2));
            assert_eq!(s.manual_queue.len(), 3);
            let ids: HashSet<_> = s.manual_queue.iter().map(|item| item.id).collect();
            assert_eq!(ids.len(), 3);
            for i in [3, 4, 1] {
                s.step_playback(1, cx);
                assert_eq!(s.selected, Some(i));
            }
            assert!(!s.can_step_playback(1));
        });
    }

    #[gpui::test]
    fn blend_extends_the_route_without_losing_the_original_queue(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            for (i, digest) in [1, 2, 10, 11, 12, 10].into_iter().enumerate() {
                s.sonic.insert_profile(
                    i,
                    Profile {
                        recording: digest,
                        energy: i as f32 / 8.,
                        ..Default::default()
                    },
                );
            }
            assert_eq!(s.radio_order(2, &[2, 3]).len(), 2);
            let order = s.blended_order(&[2, 3]);
            assert_eq!(order.len(), 5);
            assert_eq!((order[0].0, order[1].0), (2, 3));
            assert!(!order.iter().any(|(i, _)| *i == 5));
            s.play_from_selection(&[0, 1], 0, cx);
            s.start_blend(&[2, 3], cx);
            assert!(s.radio_active());
            assert_eq!(s.manual_queue.len(), 4);
            assert_eq!(s.radio_reason(3), Some("来自地图选区"));
            s.restore_radio(cx);
            assert_eq!(s.selected, Some(0));
            assert_eq!(s.manual_queue.len(), 1);
        });
    }

    #[gpui::test]
    fn radio_seed_ranks_favorites_and_ignores_missing_analysis(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            s.play_from_selection(&[0, 1, 2], 0, cx);
            let generation = s.playback_generation;
            s.start_radio(2, &[], cx);
            s.start_radio(3, &[3, 3, 99], cx);
            assert!(!s.radio_active());
            assert_eq!(s.playback_generation, generation);
            assert_eq!(s.manual_queue.len(), 2);
            let profile = Profile {
                pulse: 0.5,
                energy: 0.6,
                attacks: 0.4,
                bpm: 100.,
                ..Default::default()
            };
            for i in 2..6 {
                s.sonic.insert_profile(i, profile);
            }
            s.tracks[5].title = s.tracks[2].title.clone();
            s.toggle_local_favorite(4, cx);
            s.start_radio(2, &[], cx);
            assert!(s.radio_active());
            assert_eq!(s.selected, Some(2));
            assert_eq!(s.manual_queue.len(), 2);
            assert!(s.radio_reason(4).unwrap().contains("收藏"));
            assert!(s.radio_reason(5).is_none());
            assert!(s.radio_reason(0).is_none());
            let reason = s.radio_reason(3).unwrap();
            s.radio = serde_json::from_slice(&serde_json::to_vec(&s.radio).unwrap()).unwrap();
            assert_eq!(s.radio_reason(3), Some(reason));
            s.step_playback(1, cx);
            assert_eq!(s.selected, Some(4));
            s.step_playback(1, cx);
            assert_eq!(s.selected, Some(3));
            assert!(!s.can_step_playback(1));
        });
    }

    #[gpui::test]
    fn scoped_station_restores_progress_back_stack_and_history_across_rescan(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            s.play_from_selection(&[0, 1, 2], 1, cx);
            let pending_id = s.manual_queue[0].id;
            s.shuffle_played.insert(47);
            let mut snap = s.engine.snapshot();
            snap.playing = false;
            snap.source = s.engine.current_source();
            snap.track = s.tracks[1].path.clone();
            snap.position = 45.25;
            snap.ended = false;
            snap.first_output_at = Some(Instant::now());
            s.record_output(&snap, cx);
            let original_id = s.history_head().unwrap();
            // Use a deterministic device snapshot rather than timing a decoder.
            let saved = s.radio_return_point(&snap);
            assert_eq!(saved.position, 45.25);
            assert_eq!(saved.history_id, Some(original_id));
            s.start_radio(4, &[3, 4, 3, 99], cx);
            assert_eq!(s.selected, Some(4));
            assert_eq!(s.manual_queue.len(), 1);
            assert!(s.itinerary.previous.is_empty());
            Arc::make_mut(s.radio.0.as_mut().unwrap()).original = Arc::new(saved);
            snap.source = s.engine.current_source();
            snap.track = s.tracks[4].path.clone();
            snap.first_output_at = Some(Instant::now());
            s.record_output(&snap, cx);
            assert_ne!(s.history_head(), Some(original_id));
            s.step_playback(1, cx);
            assert_eq!(s.selected, Some(3));
            s.start_radio(2, &[0, 1], cx);
            assert_eq!(s.selected, Some(0));
            assert_eq!(s.manual_queue.len(), 1);
            s.radio = serde_json::from_slice(&serde_json::to_vec(&s.radio).unwrap()).unwrap();
            s.tracks.swap(1, 5);
            assert_eq!(s.radio_reason(5), Some("来自地图选区"));
            s.restore_radio(cx);
            assert!(!s.radio_active());
            assert_eq!(s.selected, Some(5));
            assert_eq!(s.manual_queue[0].id, pending_id);
            assert!(s.shuffle_played.contains(&47));
            assert!(matches!(
                s.last_checkpoint,
                Some(LastSession::Local(_, 45.25, Some(188.)))
            ));
            snap.source = s.engine.current_source();
            snap.track = s.tracks[5].path.clone();
            snap.first_output_at = Some(Instant::now());
            s.record_output(&snap, cx);
            assert_eq!(s.history_rows().len(), 2);
            assert_eq!(s.history_live().unwrap().0, original_id);
            s.step_playback(-1, cx);
            assert_eq!(s.selected, Some(0));
        });
    }

    #[gpui::test]
    fn online_map_preview_retains_prior_track_and_queue_across_layers(cx:&mut TestAppContext){
        use std::sync::mpsc;
        let dir=tempfile::tempdir().unwrap();
        let state=cx.new(|cx| AppState::new(cx,dir.path().into()));
        let (tx,_req)=mpsc::channel();
        let (playback,_play)=mpsc::channel();
        let (_events,rx)=mpsc::channel();
        state.update(cx, |s,cx|{
            catalog(s);
            // The live map is built only from the user's added providers.
            s.sources.selection.select("qq");
            s.sources.selection.select("netease");
            let seed=crate::catalog::fixture("netease","71","One","J",126.);
            let other=crate::catalog::fixture("qq","71","Two","G",188.);
            s.online_queue=vec![seed.clone()];
            s.restore_online_session(seed.clone(),59.25,cx);
            s.netease=Some(netease::Worker::fixture(tx, playback, rx));
            s.queue_track(QueueTrack::Local(s.tracks[2].path.clone(),None),QueuePlacement::Next,cx);
            let prior=s.manual_queue[0].id;
            s.online_map_route(vec![other.clone(),seed.clone()],false,cx);
            assert!(s.radio_active()&&s.selected.is_none());
            assert_eq!(s.pending_online.as_ref().unwrap().provider,"qq");
            s.online_map_route(vec![other.clone()],true,cx);
            s.online_map_route(vec![seed],false,cx);
            s.radio=serde_json::from_slice(&serde_json::to_vec(&s.radio).unwrap()).unwrap();
            s.restore_radio(cx);
            assert!(s.selected.is_none()&&s.pending_online.is_none());
            assert_eq!(s.online_resume_position,Some(59.25));
            assert_eq!(s.manual_queue[0].id,prior);
            assert!(matches!(&s.manual_queue.back().unwrap().track,QueueTrack::Online(s)if s.provider=="qq"));
            assert!(!s.radio_active());
        });
    }

    #[gpui::test]
    fn paused_online_context_preserves_repeated_song_cursor_without_network(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            let song = netease::OnlineSong {
                provider: "netease".into(),
                id: "42".into(),
                title: "song".into(),
                artist: "artist".into(),
                album: String::new(),
                album_id: None,
                duration: 150.,
                cover_url: None,
            };
            s.online_queue = vec![song.clone(), song.clone()];
            s.online_queue_pos = 1;
            s.restore_online_session(song, 65.5, cx);
            s.start_radio(3, &[3, 4], cx);
            assert!(s.online_queue.is_empty());
            s.restore_radio(cx);
            assert!(s.selected.is_none() && s.pending_online.is_none());
            assert_eq!(s.online_queue.len(), 2);
            assert_eq!(s.online_queue_pos, 1);
            assert_eq!(s.online_resume_position, Some(65.5));
            assert!(s.history_rows().is_empty());
        });
    }

    #[gpui::test]
    fn missing_original_keeps_pending_and_empty_origin_stops(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            catalog(s);
            s.start_radio(2, &[2, 3], cx);
            s.restore_radio(cx);
            assert!(s.selected.is_none() && s.last_checkpoint.is_none());
            s.play_from_selection(&[5, 1], 0, cx);
            s.start_radio(2, &[2, 3], cx);
            s.tracks.pop();
            s.scan_rx = Some(mpsc::channel().1);
            s.restore_radio(cx);
            assert!(s.radio_active());
            assert_eq!(s.selected, Some(2));
            s.scan_rx = None;
            s.restore_radio(cx);
            assert!(s.selected.is_none());
            assert_eq!(s.manual_queue.len(), 2);
            let first = &s.manual_queue[0].track;
            assert!(matches!(first, QueueTrack::Local(p, None) if p.ends_with("track-5.flac")));
            assert!(matches!(
                s.manual_queue[1].track,
                QueueTrack::Local(_, Some(188.))
            ));
        });
    }
}

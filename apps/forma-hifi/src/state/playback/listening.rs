use super::*;

const IMPORTS: &str = "listening-imports.json";
static IMPORT_WRITER: OrderedStateWriter = OrderedStateWriter::new();

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn local_key(path: &std::path::Path, cue: Option<f64>) -> String {
    let mut key = forma_library::TrackKey::new(path, cue).path;
    // A NUL is impossible inside a path. Keep a file and its zero-start CUE distinct.
    if let Some(offset) = cue {
        key.push('\0');
        key.push_str(&((offset * 1000.).round() as u64).to_string());
    }
    key
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct HistoryRow {
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) played_at: u64,
    #[serde(default)]
    pub(crate) heard: Option<f64>,
    #[serde(default)]
    pub(crate) complete: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct HistoryEntry {
    row: HistoryRow,
    track: QueueTrack,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Saved {
    Current {
        entries: VecDeque<HistoryEntry>,
        paused: bool,
        active: Option<u64>,
        #[serde(default)]
        unknown_until: u64,
    },
    Legacy(VecDeque<HistoryEntry>),
}

impl Default for Saved {
    fn default() -> Self {
        Self::Legacy(Default::default())
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct ListeningStats {
    pub last: u64,
    pub last_id: u64,
    pub last_complete: bool,
    pub count: usize,
    pub completed: bool,
    pub added: u64,
    pub legacy: bool,
    pub unplayed: bool,
}

#[derive(Default)]
pub(in crate::state) struct PlaybackHistory {
    entries: VecDeque<Arc<HistoryEntry>>,
    next_id: u64,
    recorded_generation: Option<u64>,
    restored_online: Option<u64>,
    paused: bool,
    active: Option<u64>,
    sample: Option<(u64, f64, Instant)>,
    revision: u64,
    imports: Option<HashMap<String, u64>>,
    catalog: Vec<String>,
    last_write: Option<Instant>,
    unknown_until: u64,
}

impl PlaybackHistory {
    pub(in crate::state) fn load() -> Self {
        let (mut entries, paused, active, unknown_until) = match read_profile(HISTORY_FILE) {
            Saved::Current {
                entries,
                paused,
                active,
                unknown_until,
            } => (entries, paused, active, unknown_until),
            Saved::Legacy(entries) => (entries, false, None, 0),
        };
        entries.truncate(HISTORY_LIMIT);
        Self {
            next_id: entries.iter().map(|e| e.row.id).max().unwrap_or_default(),
            entries: entries.into_iter().map(Arc::new).collect(),
            paused,
            active,
            imports: read_profile(IMPORTS),
            unknown_until,
            ..Default::default()
        }
    }

    fn record(&mut self, track: QueueTrack, title: String, artist: String, played_at: u64) {
        self.next_id = self.next_id.wrapping_add(1);
        self.active = Some(self.next_id);
        self.entries.push_front(Arc::new(HistoryEntry {
            row: HistoryRow {
                id: self.next_id,
                title,
                artist,
                played_at,
                heard: Some(0.),
                complete: false,
            },
            track,
        }));
        if self.entries.len() > HISTORY_LIMIT
            && let Some(evicted) = self.entries.pop_back()
        {
            self.unknown_until = self.unknown_until.max(evicted.row.played_at);
        }
        self.revision += 1;
    }

    pub(super) fn save(&self, wait: bool) {
        #[derive(Serialize)]
        struct File<'a> {
            entries: Vec<&'a HistoryEntry>,
            paused: bool,
            active: Option<u64>,
            unknown_until: u64,
        }
        static WRITER: OrderedStateWriter = OrderedStateWriter::new();
        if let Some(dir) = app_profile_dir() {
            let entries = self.entries.clone();
            let paused = self.paused;
            let unknown_until = self.unknown_until;
            let active = self.active;
            WRITER.write_with(
                dir.join(HISTORY_FILE),
                move || {
                    serde_json::to_string(&File {
                        entries: entries.iter().map(Arc::as_ref).collect(),
                        paused,
                        active,
                        unknown_until,
                    })
                    .ok()
                },
                wait,
            );
        }
    }

    // Returning from a radio can continue an older row without changing
    // chronology or counting a second play. Most sessions hit the front.
    fn active_entry(&self) -> Option<&HistoryEntry> {
        let id = self.active?;
        self.entries.iter().find(|e| e.row.id == id).map(Arc::as_ref)
    }

    fn observe(&mut self, snapshot: &Snapshot, at: Instant) -> bool {
        let Some(id) = self.active else { return false };
        let Some(entry) = self.entries.iter_mut().find(|e| e.row.id == id) else {
            return false;
        };
        if snapshot.section_pass.is_some() {
            // Repeated A–B passes must not become full-song credit on exit.
            self.sample = None;
            return false;
        }
        let pos = position(snapshot.position);
        let previous = self.sample.replace((snapshot.completed_seek, pos, at));
        let Some((seek, start, then)) = previous else {
            return false;
        };
        // Engine position counts consumed frames. Reject seeks, resets and stale snapshots.
        let delta = pos - start;
        if seek != snapshot.completed_seek
            || delta <= 0.
            || delta > at.duration_since(then).as_secs_f64() + 0.25
        {
            return false;
        }
        let row = &mut Arc::make_mut(entry).row;
        let heard = row.heard.get_or_insert(0.);
        *heard += delta;
        let completed = !row.complete
            && snapshot.duration > 0.
            && *heard >= snapshot.duration * 0.9
            && pos >= snapshot.duration * 0.9;
        if completed {
            row.complete = true;
            self.revision += 1;
        }
        if snapshot.ended {
            self.active = None;
        }
        completed
            || snapshot.ended
            || !snapshot.playing
            || self
                .last_write
                .is_none_or(|last| at.duration_since(last) >= Duration::from_secs(30))
    }
}

impl AppState {
    pub(in crate::state) fn radio_history_id(&self) -> Option<u64> {
        (self.history.recorded_generation == Some(self.playback_generation)
            || self.history.restored_online == Some(self.playback_generation.wrapping_add(1)))
            .then_some(self.history.active)
            .flatten()
    }

    pub(in crate::state) fn restore_radio_history(&mut self, id: Option<u64>) {
        self.history.active = id.filter(|id| self.history.entries.iter().any(|e| e.row.id == *id));
        self.history.sample = None;
        self.history.restored_online = None;
        self.history.revision += 1;
        self.history.save(false);
    }

    pub(in crate::state) fn resume_history(&mut self, pos: f64) {
        if pos > 0. {
            self.attach_active_history();
        }
    }

    pub(in crate::state) fn attach_active_history(&mut self) {
        if self.history.paused {
            return;
        }
        let Some(entry) = self.history.active_entry() else {
            return;
        };
        let generation = match &entry.track {
            QueueTrack::Local(path, cue)
                if self
                    .current_track()
                    .is_some_and(|t| t.path == *path && cue_matches(t.cue_start, *cue)) =>
            {
                self.playback_generation
            }
            // Connecting to the stream after a paused restore issues the next generation.
            QueueTrack::Online(song)
                if self
                    .online_queue
                    .get(self.online_queue_pos)
                    .is_some_and(|s| Self::same_song(song, s)) =>
            {
                self.history.restored_online = Some(self.playback_generation.wrapping_add(1));
                return;
            }
            _ => return,
        };
        self.history.recorded_generation = Some(generation);
    }

    pub(in crate::state) fn relink_listening(&mut self, old: &std::path::Path, new: &std::path::Path) {
        for entry in &mut self.history.entries {
            if matches!(&entry.track, QueueTrack::Local(path, _) if maintenance::same_path(path, old)) {
                maintenance::remap(&mut Arc::make_mut(entry).track, old, new);
            }
        }
        if let Some(imports) = &mut self.history.imports {
            let from = local_key(old, None);
            let to = local_key(new, None);
            let keys: Vec<_> = imports.keys()
                .filter(|key| key.split('\0').next() == Some(from.as_str())).cloned().collect();
            for key in keys {
                if let Some(date) = imports.remove(&key) {
                    imports.entry(format!("{}{}", to, &key[from.len()..]))
                        .and_modify(|v| *v = (*v).min(date)).or_insert(date);
                }
            }
            if let Some(dir) = app_profile_dir() {
                let dates = imports.clone();
                IMPORT_WRITER.write_with(dir.join(IMPORTS), move || serde_json::to_string(&dates).ok(), true);
            }
        }
        self.history.revision += 1;
        self.history.save(true);
    }

    pub(in crate::state) fn index_listening_catalog(&mut self) {
        self.history.revision += 1;
        self.history.catalog = self
            .tracks
            .iter()
            .map(|t| local_key(&t.path, t.cue_start))
            .collect();
        if self.session_catalog_is_partial {
            return;
        }
        // The initial catalog is a baseline. Never infer import dates from file timestamps.
        let date = if self.history.imports.is_some() {
            now()
        } else {
            0
        };
        let imports = self.history.imports.get_or_insert_with(HashMap::new);
        let before = imports.len();
        for key in &self.history.catalog {
            imports.entry(key.clone()).or_insert(date);
        }
        if (date == 0 || imports.len() != before)
            && let Some(dir) = app_profile_dir()
        {
            let dates = imports.clone();
            IMPORT_WRITER.write_with(
                dir.join(IMPORTS),
                move || serde_json::to_string(&dates).ok(),
                false,
            );
        }
    }

    pub(crate) fn listening_revision(&self) -> u64 {
        self.history.revision
    }

    pub(crate) fn listening_stats(&self) -> Vec<ListeningStats> {
        let mut stats = HashMap::new();
        for e in &self.history.entries {
            if let QueueTrack::Local(path, cue) = &e.track {
                let stat = stats
                    .entry(local_key(path, *cue))
                    .or_insert_with(ListeningStats::default);
                if stat.count == 0 {
                    stat.last = e.row.played_at;
                    stat.last_id = e.row.id;
                    stat.last_complete = e.row.complete;
                }
                stat.count += 1;
                stat.completed |= e.row.complete;
                stat.legacy |= e.row.heard.is_none();
            }
        }
        self.history
            .catalog
            .iter()
            .map(|key| {
                let mut stat = stats.get(key).copied().unwrap_or_default();
                stat.added = self
                    .history
                    .imports
                    .as_ref()
                    .and_then(|m| m.get(key))
                    .copied()
                    .unwrap_or_default();
                // Gaps in recording cannot prove that a track has never been played.
                stat.unplayed = !self.history.paused
                    && stat.count == 0
                    && stat.added > self.history.unknown_until;
                stat
            })
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn history_head(&self) -> Option<u64> {
        self.history.entries.front().map(|entry| entry.row.id)
    }

    #[cfg(test)]
    pub(crate) fn demo_history_row(&mut self,track: QueueTrack,when:u64,heard:Option<f64>,complete:bool) {
        let item=self.pick(&track).expect("valid preview track");
        self.history.record(track,item.title,item.artist,when);
        let row=&mut Arc::make_mut(self.history.entries.front_mut().unwrap()).row;
        row.heard=heard;row.complete=complete;
    }
    pub(crate) fn listening_log(&self) -> impl Iterator<Item=(&HistoryRow,&QueueTrack)> {
        self.history.entries.iter().map(|e|(&e.row,&e.track))
    }

    pub(crate) fn history_rows(&self) -> Vec<HistoryRow> {
        self.history.entries.iter().map(|e| e.row.clone()).collect()
    }

    pub(crate) fn history_live(&self) -> Option<(u64, f64)> {
        let entry = self.history.active_entry()
            .or_else(|| self.history.entries.front().map(Arc::as_ref))?;
        let row = &entry.row;
        Some((row.id, row.heard?))
    }

    pub(crate) fn history_paused(&self) -> bool {
        self.history.paused
    }

    pub(crate) fn toggle_history(&mut self, cx: &mut Context<Self>) {
        self.history.paused = !self.history.paused;
        self.history.revision += 1;
        self.history.unknown_until = now();
        self.history.sample = None;

        self.history.save(false);
        cx.notify();
    }

    pub(crate) fn delete_history(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(entry) = self.history.entries.iter().find(|e| e.row.id == id) {
            self.history.unknown_until = self.history.unknown_until.max(entry.row.played_at);
        }
        self.history.entries.retain(|e| e.row.id != id);
        if self.history.active == Some(id) {
            self.history.active = None;
        }
        self.history.revision += 1;
        self.history.save(false);
        cx.notify();
    }

    pub(crate) fn replay_history_set(&mut self, ids: &[u64], cx: &mut Context<Self>) {
        let ids: HashSet<_> = ids.iter().copied().collect();
        let tracks = self
            .history
            .entries
            .iter()
            .rev()
            .filter(|e| ids.contains(&e.row.id))
            .map(|e| e.track.clone())
            .collect();
        self.play_history_queue(tracks, cx);
    }

    pub(in crate::state) fn record_output(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if self.history.paused
            || playback.first_output_at.is_none()
            || !self.snapshot_matches_track(playback)
        {
            return;
        }
        let at = Instant::now();
        // The user may pick a different song instead of resuming the saved stream.
        if self.history.restored_online.take() == Some(self.playback_generation)
            && let Some(entry) = self.history.active_entry()
            && let QueueTrack::Online(saved) = &entry.track
            && self
                .current_online_song()
                .is_some_and(|song| Self::same_song(&song, saved))
        {
            self.history.recorded_generation = Some(self.playback_generation);
        }
        if self.history.recorded_generation == Some(self.playback_generation) {
            if self.history.observe(playback, at) {
                self.history.last_write = Some(at);
                self.history.save(false);
                cx.notify();
            }
            return;
        }
        let (track, title, artist) = if let Some(track) = self.current_track() {
            (
                QueueTrack::Local(track.path.clone(), track.cue_start),
                track.title.clone(),
                track.artist.clone(),
            )
        } else if let Some(song) = self.current_online_song() {
            (QueueTrack::Online(song.clone()), song.title, song.artist)
        } else {
            return;
        };
        self.history.recorded_generation = Some(self.playback_generation);
        self.history.record(track, title, artist, now());
        self.history.sample = Some((playback.completed_seek, position(playback.position), at));
        self.history.last_write = Some(at);
        self.history.save(false);
        cx.notify();
    }
}

impl AppState {
    pub(crate) fn replay_history(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(track) = self
            .history
            .entries
            .iter()
            .find(|e| e.row.id == id)
            .map(|e| e.track.clone())
        else {
            return;
        };
        match track {
            QueueTrack::Local(path, cue) => {
                if let Some(i) = self.find_local_track(&path, cue) {
                    self.play_index(i, cx);
                } else {
                    let message = if self.scan_rx.is_some() {
                        crate::i18n::text("曲库扫描中，请稍后重试", "Library scan in progress. Try again soon.")
                    } else {
                        crate::i18n::text("曲库中找不到这首歌", "Track missing from library")
                    };
                    self.show_toast(message, self.palette().error, cx);
                }
            }
            QueueTrack::Online(song) => self.play_online(song, cx),
        }
    }

    pub(crate) fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.history.entries.clear();
        self.history.unknown_until = now();
        self.history.active = None;
        self.history.revision += 1;
        self.history.save(false);
        cx.notify();
    }
}
#[test]
fn history_keeps_distinct_cues_and_each_repeat() {
    let mut history = PlaybackHistory::default();
    for (time, start) in [(1, 10.0), (2, 20.0), (3, 10.0)] {
        history.record(
            QueueTrack::Local("album.flac".into(), Some(start)),
            "song".into(),
            "artist".into(),
            time,
        );
    }
    let data = serde_json::to_string(&history.entries.iter().map(Arc::as_ref).collect::<Vec<_>>())
        .unwrap();
    let entries: VecDeque<HistoryEntry> = serde_json::from_str(&data).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].row.played_at, 3);
    assert_eq!(entries[1].row.played_at, 2);
}

impl AppState {
    pub(crate) fn load_smart_rules<T: serde::de::DeserializeOwned + Default>() -> T {
        read_profile("smart-rules.json")
    }
    pub(crate) fn save_smart_rules<T: Serialize>(rules: &T) {
        static WRITER: OrderedStateWriter = OrderedStateWriter::new();
        if let Some(dir) = app_profile_dir()
            && let Ok(text) = serde_json::to_string(rules)
        {
            WRITER.write(dir.join("smart-rules.json"), text, false);
        }
    }
}

#[test]
fn legacy_plays_are_unknown_and_zero_start_is_distinct() {
    let row: HistoryRow =
        serde_json::from_str(r#"{"id":2,"title":"x","artist":"y","played_at":5}"#).unwrap();
    assert!(row.heard.is_none());
    let path = std::path::Path::new("album.flac");
    assert_ne!(local_key(path, None), local_key(path, Some(0.)));
}
#[gpui::test]
fn consumption_excludes_seek_pause_and_restored_position(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, _| {
        let mut playback = s.engine.snapshot();
        playback.duration = 10.;
        playback.position = 0.;
        playback.playing = true;
        let mut history = PlaybackHistory::default();
        history.record(
            QueueTrack::Local("a".into(), None),
            "a".into(),
            String::new(),
            1,
        );
        let start = Instant::now();
        history.observe(&playback, start);
        playback.position = 2.;
        history.observe(&playback, start + Duration::from_secs(2));
        playback.position = 9.;
        playback.completed_seek += 1;
        history.observe(&playback, start + Duration::from_secs(3));
        playback.playing = false;
        history.observe(&playback, start + Duration::from_secs(12));
        assert_eq!(history.entries[0].row.heard, Some(2.));
        assert!(!history.entries[0].row.complete);
        playback.position = 2.;
        playback.completed_seek += 1;
        playback.playing = true;
        playback.section_pass = Some(1);
        history.observe(&playback, start + Duration::from_secs(13));
        playback.position = 9.;
        history.observe(&playback, start + Duration::from_secs(20));
        playback.section_pass = None;
        playback.position = 9.5;
        history.observe(&playback, start + Duration::from_secs(21));
        assert_eq!(history.entries[0].row.heard, Some(2.));
        assert!(!history.entries[0].row.complete);
        playback.position = 2.;
        playback.completed_seek += 1;
        history.observe(&playback, start + Duration::from_secs(22));
        playback.position = 9.;
        history.observe(&playback, start + Duration::from_secs(29));
        assert_eq!(history.entries[0].row.heard, Some(9.));
        assert!(history.entries[0].row.complete);
    });
}
#[gpui::test]
fn unknown_dates_and_gaps_do_not_claim_never_played(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let path = dir.path().join("album.flac");
        let cue = local_key(&path, Some(0.));
        let file = local_key(&path, None);
        s.history.catalog = vec![file.clone(), cue.clone()];
        s.history.imports = Some(HashMap::from([(file, 0), (cue, 100)]));
        let stats = s.listening_stats();
        assert!(!stats[0].unplayed);
        assert!(stats[1].unplayed);
        s.history.record(
            QueueTrack::Local(path, Some(0.)),
            String::new(),
            String::new(),
            110,
        );
        let stats = s.listening_stats();
        assert_eq!(stats[0].count, 0);
        assert_eq!(stats[1].count, 1);
        assert!(!stats[1].unplayed);
        s.delete_history(stats[1].last_id, cx);
        assert!(!s.listening_stats()[1].unplayed);
    });
}

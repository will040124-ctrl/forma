//! Durable playback identities, queue state and recent listening.
use super::*;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn cue_matches(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() < 0.01,
        (None, None) => true,
        _ => false,
    }
}

fn position(value: f64) -> f64 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) enum LastSession {
    Local(PathBuf, f64, Option<f64>),
    Online(netease::OnlineSong, f64),
}

static SESSION_WRITER: OrderedStateWriter = OrderedStateWriter::new();

impl LastSession {
    const HEADER: &str = "forma-session-v2";

    pub(super) fn local_resume(&self) -> Option<(PathBuf, Option<f64>, f64)> {
        match self {
            Self::Local(path, pos, cue) => Some((absolute_session_path(path), *cue, *pos)),
            Self::Online(..) => None,
        }
    }

    pub(super) fn encode(&self) -> Option<String> {
        Some(format!("{}\n{}", Self::HEADER, serde_json::to_string(self).ok()?))
    }

    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let first = lines.next()?.trim();
        let session = match first {
            Self::HEADER => serde_json::from_str(lines.next()?).ok()?,
            "forma-online-v1" => Self::Online(serde_json::from_str(lines.next()?).ok()?, 0.0),
            "" => return None,
            path => Self::Local(
                path.into(),
                lines.next().and_then(|v| v.trim().parse().ok()).unwrap_or_default(),
                None,
            ),
        };
        match session {
            Self::Local(path, pos, cue) if !path.as_os_str().is_empty() && cue.is_none_or(|s| s >= 0.0) => {
                Some(Self::Local(path, position(pos), cue))
            }
            Self::Online(song, pos) if !song.provider.is_empty() && !song.id.is_empty() => {
                Some(Self::Online(song, position(pos)))
            }
            _ => None,
        }
    }

    pub(super) fn save(&self, wait: bool) {
        if let (Some(path), Some(text)) = (last_session_path(), self.encode()) {
            SESSION_WRITER.write(path, text, wait);
        }
    }

    pub(super) fn clear() {
        if let Some(path) = last_session_path() {
            SESSION_WRITER.write(path, String::new(), false);
        }
    }
}

fn read_profile<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    app_profile_dir()
        .and_then(|dir| std::fs::read(dir.join(name)).ok())
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

const QUEUE_FILE: &str = "playback-queue-v1.json";
const HISTORY_FILE: &str = "playback-history-v1.json";
const HISTORY_LIMIT: usize = 5000;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct PlaybackQueue {
    #[serde(default)]
    itinerary: super::itinerary::Itinerary,
    #[serde(default)]
    radio: super::radio::Radio,
    manual: VecDeque<QueuedTrack>,
    online: Vec<netease::OnlineSong>,
    cursor: usize,
    played: HashSet<u64>,
}

impl PlaybackQueue {
    pub(super) fn load() -> Self {
        read_profile(QUEUE_FILE)
    }
}

mod listening;
pub(crate) use listening::HistoryRow;
pub(super) use listening::PlaybackHistory;

impl AppState {
    pub(super) fn restore_queue(&mut self, queue: PlaybackQueue, cx: &mut Context<Self>) {
        self.manual_queue = queue.manual;
        self.itinerary = queue.itinerary;
        self.radio = queue.radio;
        self.next_queue_id = self.manual_queue.iter().map(|e| e.id).max().unwrap_or_default();
        if self.shuffle {
            self.shuffle_played = queue.played;
        }
        if let Some(LastSession::Online(song, pos)) = self.last_checkpoint.clone() {
            self.online_queue = queue.online;
            self.online_queue_pos = queue.cursor;
            self.restore_online_session(song, pos, cx);
        }
    }

    pub(super) fn save_queue(&self, wait: bool) {
        static WRITER: OrderedStateWriter = OrderedStateWriter::new();
        let Some(dir) = app_profile_dir() else { return };
        let queue = PlaybackQueue {
            itinerary: self.itinerary.clone(),
            radio: self.radio.clone(),
            manual: self.manual_queue.clone(),
            online: self.online_queue.clone(),
            cursor: self.online_queue_pos,
            played: self.shuffle_played.clone(),
        };
        WRITER.write_with(dir.join(QUEUE_FILE), move || serde_json::to_string(&queue).ok(), wait);
    }

    pub(super) fn playback_checkpoint(&self, snapshot: &Snapshot) -> Option<LastSession> {
        if !self.snapshot_matches_track(snapshot) {
            return None;
        }
        let pos = if snapshot.ended { 0.0 } else { position(self.position_with_seek(snapshot)) };
        if let Some(t) = self.current_track() {
            Some(LastSession::Local(absolute_session_path(&t.path), pos, t.cue_start))
        } else {
            self.current_online_song().map(|song| LastSession::Online(song, pos))
        }
    }

    pub(super) fn checkpoint_playback(&mut self, snapshot: &Snapshot) {
        self.last_save = Instant::now();
        if let Some(checkpoint) = self.playback_checkpoint(snapshot) {
            checkpoint.save(false);
            self.last_checkpoint = Some(checkpoint);
        }
    }

    pub(crate) fn flush_last_session(&self) {
        if let Some(checkpoint) =
            self.playback_checkpoint(&self.engine.snapshot()).as_ref().or(self.last_checkpoint.as_ref())
        {
            checkpoint.save(true);
        }
        self.save_queue(true);
        self.history.save(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn song(id: &str) -> netease::OnlineSong {
        netease::OnlineSong {
            provider: "netease".into(),
            id: id.into(),
            title: format!("曲目 {id}"),
            artist: "测试".into(),
            album: String::new(),
            album_id: None,
            duration: 120.0,
            cover_url: None,
        }
    }

    #[test]
    fn cue_checkpoint_and_legacy_online_sessions_decode() {
        let cue = LastSession::Local("专辑.flac".into(), 23.75, Some(132.5));
        let decoded = LastSession::parse(&cue.encode().unwrap()).unwrap();
        assert!(matches!(decoded, LastSession::Local(_, 23.75, Some(132.5))));
        let legacy = format!("forma-online-v1\n{}", serde_json::to_string(&song("2")).unwrap());
        assert!(matches!(LastSession::parse(&legacy), Some(LastSession::Online(s, 0.0)) if s.id == "2"));
        assert!(LastSession::parse("forma-session-v2\n{}").is_none());
    }

    #[gpui::test]
    fn mixed_queue_restores_order_cursor_and_progress_without_playing(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, cx| {
            let queue = PlaybackQueue {
                itinerary: Default::default(),
                radio: Default::default(),
                manual: VecDeque::from([
                    QueuedTrack { id: 9, track: QueueTrack::Online(song("5")) },
                    QueuedTrack { id: 4, track: QueueTrack::Local("a.flac".into(), Some(43.5)) },
                ]),
                online: vec![song("1"), song("2"), song("1")],
                cursor: 2,
                played: HashSet::from([7]),
            };
            s.shuffle = true;
            let saved = LastSession::Online(song("1"), 67.5).encode().unwrap();
            s.last_checkpoint = LastSession::parse(&saved);
            s.restore_queue(serde_json::from_slice(&serde_json::to_vec(&queue).unwrap()).unwrap(), cx);
            assert_eq!(s.online_queue_pos, 2);
            assert_eq!(s.online_queue[1].id, "2");
            assert_eq!(s.online_resume_position, Some(67.5));
            assert_eq!(s.transport_duration(), 120.0);
            s.commit_seek(80.0, cx);
            assert_eq!(s.stage_position(), Some(80.0));
            assert!(matches!(s.last_checkpoint, Some(LastSession::Online(_, 80.0))));
            assert!(s.shuffle_played.contains(&7));
            assert!(s.active_online_request.is_none());
            assert!(!s.engine.snapshot().playing);
            assert_eq!(s.history_head(), None);
            assert!(matches!(s.manual_queue[0].track, QueueTrack::Online(ref item) if item.id == "5"));
            assert!(matches!(s.manual_queue[1].track, QueueTrack::Local(_, Some(43.5))));
            s.queue_track(QueueTrack::Online(song("6")), QueuePlacement::Tail, cx);
            assert_eq!(s.manual_queue[2].id, 10);
        });
    }

    #[gpui::test]
    fn history_requires_output_and_clear_survives_later_ticks(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, cx| {
            s.restore_online_session(song("1"), 15.0, cx);
            s.active_online_request = Some(1);
            let mut snap = s.engine.snapshot();
            snap.stream_ready = Some(1);
            snap.track = s.now_online.as_ref().unwrap().path.clone();
            s.record_output(&snap, cx);
            assert_eq!(s.history_head(), None);
            snap.first_output_at = Some(Instant::now());
            s.record_output(&snap, cx);
            let first = s.history_head().unwrap();
            s.record_output(&snap, cx);
            assert_eq!(s.history_head(), Some(first));
            s.playback_generation += 1;
            s.record_output(&snap, cx);
            assert_eq!(s.history_rows().len(), 2);
            assert_ne!(s.history_head(), Some(first));
            s.delete_history(first, cx);
            assert_eq!(s.history_rows().len(), 1);
            s.toggle_history(cx);
            s.playback_generation += 1;
            s.record_output(&snap, cx);
            assert_eq!(s.history_rows().len(), 1);
            s.toggle_history(cx);
            s.record_output(&snap, cx);
            assert_eq!(s.history_rows().len(), 2);
            s.clear_history(cx);
            s.record_output(&snap, cx);
            assert!(s.history_rows().is_empty());
        });
    }

    #[gpui::test]
    fn shuffle_exhausts_distinct_songs_before_wrapping(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, _| {
            s.shuffle = true;
            s.repeat = RepeatMode::Off;
            s.online_queue = vec![song("1"), song("2"), song("1"), song("3")];
            let second = s.next_shuffled(0, 4, true).unwrap();
            let third = s.next_automatic_index(second, 4).unwrap();
            assert_ne!(s.online_queue[second].id, "1");
            assert_ne!(s.online_queue[third].id, "1");
            assert_ne!(s.online_queue[second].id, s.online_queue[third].id);
            assert_eq!(s.next_automatic_index(third, 4), None);
            s.repeat = RepeatMode::All;
            let next = s.next_automatic_index(third, 4).unwrap();
            assert_ne!(s.online_queue[next].id, s.online_queue[third].id);
        });
    }
}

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

/// The scanner can resolve a path alias, but a filename alone cannot identify
/// a missing recording. Keep unresolved checkpoints available for relinking.
pub(super) fn resolve_local_resume(
    tracks: &[forma_library::Track],
    path: &std::path::Path,
    cue: Option<f64>,
    pos: f64,
    cancelled: impl Fn() -> bool,
) -> Option<(usize, f64)> {
    let pos = position(pos);
    let file = tracks.iter().find(|track| track.path == path).or_else(|| {
        let target = path.canonicalize().ok()?;
        tracks.iter().take_while(|_| !cancelled()).find(|track| {
            (cue.is_none() || cue_matches(cue, track.cue_start))
                && track.path.canonicalize().is_ok_and(|alias| alias == target)
        })
    })?;
    let mut first: Option<(usize, f64)> = None;
    let mut active: Option<(usize, f64)> = None;
    for (index, track) in tracks.iter().enumerate() {
        if cancelled() { return None; }
        if track.path != file.path { continue; }
        if cue_matches(cue, track.cue_start) {
            return Some((index, pos));
        }
        // A formerly whole-file checkpoint is absolute. The catalog is sorted
        // by album and track number, so choose by time even for unordered sheets.
        if cue.is_none() && let Some(start) = track.cue_start {
            if first.is_none_or(|(_, time)| start < time) {
                first = Some((index, start));
            }
            if start <= pos && active.is_none_or(|(_, time)| start > time) {
                active = Some((index, start));
            }
        }
    }
    let (index, start) = active.or(first)?;
    let relative = (pos - start).max(0.0);
    let track = &tracks[index];
    if track.cue_end.is_some_and(|end| pos >= end)
        || (track.duration > 0.0 && relative >= track.duration) {
        return None;
    }
    Some((index, relative))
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
        session.validated()
    }

    fn validated(self) -> Option<Self> {
        match self {
            Self::Local(path, pos, cue) if !path.as_os_str().is_empty() && cue.is_none_or(|s| s.is_finite() && s >= 0.0) => {
                Some(Self::Local(path, position(pos), cue))
            }
            Self::Online(song, pos) if !song.provider.is_empty() && !song.id.is_empty() => {
                Some(Self::Online(song, position(pos)))
            }
            _ => None,
        }
    }

    pub(super) fn same_track(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Local(a, _, start), Self::Local(b, _, other_start)) => {
                absolute_session_path(a) == absolute_session_path(b) && cue_matches(*start, *other_start)
            }
            (Self::Online(a, _), Self::Online(b, _)) => AppState::same_song(a, b),
            _ => false,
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
    // Stored in the same atomic replacement as the cursor, back stack and tail.
    // Older queues use last-session.txt exclusively.
    #[serde(default)]
    checkpoint: Option<LastSession>,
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
    pub(super) fn load() -> (Self, Option<LastSession>) {
        let mut queue: Self = read_profile(QUEUE_FILE);
        let text = last_session_path().and_then(|path| std::fs::read_to_string(path).ok());
        let resume = queue.recover_checkpoint(text.as_deref());
        (queue, resume)
    }

    fn recover_checkpoint(&mut self, text: Option<&str>) -> Option<LastSession> {
        // An explicit clear must survive even if the previous queue still exists.
        if text == Some("") { return None; }
        let progress = text.and_then(LastSession::parse);
        let Some(saved) = self.checkpoint.take().and_then(LastSession::validated) else {
            return progress;
        };
        // A crash between the two independent file replacements can leave the
        // progress file on either side of a track switch. Only apply a newer
        // position to its own file + CUE start or provider + song ID.
        Some(progress.filter(|update| update.same_track(&saved)).unwrap_or(saved))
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

    fn queue_snapshot(&self) -> PlaybackQueue {
        PlaybackQueue {
            checkpoint: self.last_checkpoint.clone(),
            itinerary: self.itinerary.clone(),
            radio: self.radio.clone(),
            manual: self.manual_queue.clone(),
            online: self.online_queue.clone(),
            cursor: self.online_queue_pos,
            played: self.shuffle_played.clone(),
        }
    }

    pub(super) fn save_queue(&self, wait: bool) {
        static WRITER: OrderedStateWriter = OrderedStateWriter::new();
        let Some(dir) = app_profile_dir() else { return };
        let queue = self.queue_snapshot();
        WRITER.write_with(dir.join(QUEUE_FILE), move || serde_json::to_string(&queue).ok(), wait);
    }

    pub(super) fn checkpoint_online_request(&mut self, song: netease::OnlineSong, resume: Option<f64>) {
        self.online_resume_position = resume.map(position);
        let checkpoint = LastSession::Online(song, self.online_resume_position.unwrap_or_default());
        checkpoint.save(false);
        self.last_checkpoint = Some(checkpoint);
        self.last_save = Instant::now();
    }

    pub(super) fn playback_checkpoint(&self, snapshot: &Snapshot) -> Option<LastSession> {
        // A failed open still exposes its path with zero frames. Preserve the
        // last successful position until the file can actually be loaded.
        if !self.snapshot_matches_track(snapshot)
            || (snapshot.playback_error.is_some() && snapshot.first_output_at.is_none()) {
            return None;
        }
        // The short visual timeout is independent of a real decoder seek. A
        // slow seek can still be in flight when the user pauses or exits.
        let pos = if let Some((target, _, serial)) = self.seek_intent
            && snapshot.completed_seek < serial {
            position(f64::from(target))
        } else if snapshot.ended {
            0.0
        } else {
            position(snapshot.position)
        };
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

    pub(super) fn finish_seek_checkpoint(&mut self, playback: &Snapshot) {
        if self.seek_intent.is_some_and(|(_, _, serial)| playback.completed_seek >= serial) {
            self.seek_intent = None;
            if playback.playback_error.is_none() {
                self.checkpoint_playback(playback);
            }
        }
    }

    fn session_for_exit(&self) -> Option<LastSession> {
        self.playback_checkpoint(&self.engine.snapshot()).or_else(|| self.last_checkpoint.clone())
    }

    pub(crate) fn flush_last_session(&mut self) {
        self.downloads.stop_for_exit();
        if let Some(checkpoint) = self.session_for_exit() {
            checkpoint.save(true);
            self.last_checkpoint = Some(checkpoint);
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

    #[test]
    fn queue_recovery_uses_only_progress_for_the_saved_recording() {
        let recover = |saved: LastSession, text: Option<&str>| {
            let mut queue = PlaybackQueue { checkpoint: Some(saved), ..Default::default() };
            queue.recover_checkpoint(text)
        };
        let saved = LastSession::Local("disc.flac".into(), 9., Some(100.));
        let sibling = LastSession::Local("disc.flac".into(), 62., Some(0.)).encode().unwrap();
        for text in [None, Some("forma-session-v2\n{"), Some(sibling.as_str())] {
            assert!(matches!(recover(saved.clone(), text), Some(LastSession::Local(_, 9., Some(100.)))));
        }
        assert!(recover(saved, Some("")).is_none());
        let original = LastSession::Online(song("42"), 13.);
        let mut other = song("42");
        other.provider = "qq".into();
        let stale = LastSession::Online(other, 55.).encode().unwrap();
        assert!(matches!(recover(original.clone(), Some(&stale)),
            Some(LastSession::Online(item, 13.)) if item.provider == "netease"));
        let current = LastSession::Online(song("42"), 22.).encode().unwrap();
        assert!(matches!(recover(original, Some(&current)), Some(LastSession::Online(_, 22.))));
    }

    #[gpui::test]
    fn refused_online_order_keeps_the_previous_session_and_exact_cursor(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            s.online_queue = vec![song("1"), song("2"), song("1")];
            s.online_queue_pos = 2;
            s.restore_online_session(song("1"), 41., cx);
            s.itinerary.scoped = true;
            s.itinerary.previous.push_back(QueueTrack::Online(song("2")));
            s.manual_queue.push_back(QueuedTrack { id: 8, track: QueueTrack::Online(song("7")) });
            s.shuffle = false;
            s.shuffle_played.insert(77);
            let before = serde_json::to_vec(&s.queue_snapshot()).unwrap();
            s.play_online_collection(&[song("4"), song("5")], true, cx);
            s.start_personal_fm(vec![song("3"), song("6")], 1, false, cx);
            assert!(s.online_play_error.is_some());
            assert_eq!(serde_json::to_vec(&s.queue_snapshot()).unwrap(), before);
            assert!(!s.shuffle);
            assert_eq!(s.online_resume_position, Some(41.));
            assert!(s.active_online_request.is_none());
        });
    }

    #[cfg(windows)]
    #[gpui::test]
    fn missing_files_and_unconfirmed_seeks_keep_the_saved_position(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            s.scan_rx = None;
            let mut track = crate::hub::native_preview::demo_track();
            track.path = dir.path().join("other").join("01.flac");
            track.cue_start = Some(77.);
            s.tracks = vec![track];
            let missing = dir.path().join("unmounted").join("01.flac");
            assert!(resolve_local_resume(&s.tracks, &missing, Some(77.), 19., || false).is_none());
            s.last_checkpoint = Some(LastSession::Local(missing, 19., Some(77.)));
            s.toggle_play_in(false, cx);
            assert_eq!(s.selected, None);
            assert_eq!(s.playback_generation, 0);

            s.selected = Some(0);
            let mut snap = s.engine.snapshot();
            snap.track.clone_from(&s.tracks[0].path);
            s.last_checkpoint = Some(LastSession::Local(snap.track.clone(), 19., Some(77.)));
            snap.playback_error = Some("unavailable".into());
            s.checkpoint_playback(&snap);
            assert!(matches!(s.last_checkpoint, Some(LastSession::Local(_, 19., Some(77.)))));
            snap.playback_error = None;
            snap.source = s.engine.current_source().wrapping_sub(1);
            assert!(s.playback_checkpoint(&snap).is_none());
            snap.source = s.engine.current_source();
            s.seek_intent = Some((37., Instant::now() - Duration::from_secs(2), 1));
            assert!(matches!(s.playback_checkpoint(&snap), Some(LastSession::Local(_, 37., Some(77.)))));
            snap.position = 36.875;
            snap.completed_seek = 1;
            s.finish_seek_checkpoint(&snap);
            assert!(s.seek_intent.is_none());
            assert!(matches!(s.last_checkpoint, Some(LastSession::Local(_, 36.875, Some(77.)))));
        });
    }

    #[gpui::test]
    fn mixed_queue_restores_order_cursor_and_progress_without_playing(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, cx| {
            let queue = PlaybackQueue {
                checkpoint: None,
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

    #[cfg(windows)]
    #[gpui::test]
    fn online_handoff_restores_mixed_queue_before_audio_or_after_cancel_and_failure(cx: &mut TestAppContext) {
        use crate::hub::native_preview::demo_track;
        use std::sync::mpsc;

        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        let a = dir.path().join("a.flac");
        let c = dir.path().join("c.flac");
        let saved = app.update(cx, |s, cx| {
            s.scan_rx = None;
            s.tracks = vec![demo_track()];
            s.tracks[0].path = a.clone();
            s.tracks[0].cue_start = None;
            s.selected = Some(0);
            s.last_checkpoint = Some(LastSession::Local(a.clone(), 23.5, None));
            s.itinerary.scoped = true;
            s.queue_track(QueueTrack::Online(song("b")), QueuePlacement::Next, cx);
            s.queue_track(QueueTrack::Local(c.clone(), Some(18.)), QueuePlacement::Tail, cx);
            let b_id = s.manual_queue[0].id;
            s.repeat = RepeatMode::All;
            s.itinerary.previous.push_back(QueueTrack::Online(song("z")));
            s.step_playback(-1, cx);
            assert_eq!(s.itinerary.previous.len(), 1);
            assert_eq!(s.manual_queue.len(), 2);
            s.itinerary.previous.clear();
            s.step_playback(1, cx);
            assert_eq!(s.manual_queue[0].id, b_id);
            assert_eq!(s.manual_queue.len(), 2);
            assert!(s.itinerary.previous.is_empty());
            assert!(matches!(s.session_for_exit(), Some(LastSession::Local(_, 23.5, None))));

            let (tx, _requests) = mpsc::channel();
            let (playback, _plays) = mpsc::channel();
            let (events, rx) = mpsc::channel();
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            s.sources.selection.relay = false;
            let snapshot = |s: &AppState| {
                assert!(s.history_head().is_none());
                (
                    s.session_for_exit().unwrap().encode().unwrap(),
                    serde_json::to_vec(&s.queue_snapshot()).unwrap(),
                )
            };
            s.step_playback(1, cx);
            let request = s.active_online_request.unwrap();
            let pending = snapshot(s);
            s.toggle_play_in(false, cx);
            assert!(s.active_online_request.is_none());
            assert_eq!(s.now_online.as_ref().unwrap().id.as_deref(), Some("b"));
            assert_eq!(snapshot(s), pending);
            s.toggle_play_in(false, cx);
            let retry = s.active_online_request.unwrap();
            assert_ne!(request, retry);
            for id in [request, retry] {
                events.send(netease::Evt::PlaybackError { request: id, message: "断开".into() }).unwrap();
                s.pump_netease(0., cx);
                assert_eq!(s.active_online_request, (id == request).then_some(retry));
                assert_eq!(snapshot(s), pending);
            }
            pending
        });

        let reopened = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        reopened.update(cx, |s, cx| {
            s.last_checkpoint = LastSession::parse(&saved.0);
            s.restore_queue(serde_json::from_slice(&saved.1).unwrap(), cx);
            assert_eq!(s.current_online_song().unwrap().id, "b");
            assert_eq!(s.online_resume_position, Some(0.));
            assert_eq!(s.itinerary.previous.len(), 1);
            assert!(matches!(&s.itinerary.previous[0], QueueTrack::Local(path, None) if path == &a));
            assert_eq!(s.manual_queue.len(), 1);
            assert!(matches!(&s.manual_queue[0].track, QueueTrack::Local(path, Some(18.)) if path == &c));
            assert!(!s.engine.snapshot().playing);
            assert!(s.active_online_request.is_none() && s.history_head().is_none());
        });
    }

    #[gpui::test]
    fn online_handoff_only_commits_an_alternate_after_stream_ready(cx: &mut TestAppContext) {
        use std::sync::mpsc;
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        let (tx, _requests) = mpsc::channel();
        let (playback, _plays) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            s.sources.selection.select("qq");
            let original = song("b");
            let mut alternate = original.clone();
            alternate.provider = "qq".into();
            s.online_queue = vec![original.clone(), song("x"), original.clone(), song("c")];
            s.online_queue_pos = 2;
            s.restore_online_session(original, 42.5, cx);

            s.toggle_play_in(false, cx);
            let first = s.active_online_request.unwrap();
            s.recover_online("断开".into(), None, cx);
            s.on_alternates(first, vec![alternate.clone()], cx);
            assert_eq!(s.pending_online.as_ref().unwrap().provider, "qq");
            let queue = s.queue_snapshot();
            assert_eq!(queue.cursor, 2);
            assert_eq!(queue.online[2].provider, "netease");
            assert!(matches!(s.session_for_exit(), Some(LastSession::Online(song, 42.5))
                if song.provider == "netease" && song.id == "b"));
            s.now_online = Some(AppState::paused_online_track(&alternate));
            s.toggle_play_in(false, cx);
            assert_eq!(s.now_online.as_ref().unwrap().provider.as_deref(), Some("netease"));
            assert_eq!(s.online_resume_position, Some(42.5));

            s.toggle_play_in(false, cx);
            s.recover_online("断开".into(), None, cx);
            assert_eq!(s.pending_online.as_ref().unwrap().provider, "qq");
            s.now_online = Some(AppState::paused_online_track(&alternate));
            let mut snap = s.engine.snapshot();
            snap.stream_ready = s.active_online_request;
            snap.track = PathBuf::new();
            snap.position = 42.5;
            s.update_online_stream(&snap, cx);
            assert!(s.pending_online.is_none());
            assert_eq!(s.online_queue[0].provider, "netease");
            assert_eq!(s.online_queue[2].provider, "qq");
            assert!(matches!(s.last_checkpoint, Some(LastSession::Online(ref song, 42.5))
                if song.provider == "qq"));
            assert!(s.history_head().is_none());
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

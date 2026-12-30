use super::*;
use gpui::TestAppContext;
use netease::{Evt, PlaybackControl, Req};
use std::sync::mpsc;

fn song(id: u32) -> OnlineSong {
    OnlineSong {
        provider: "netease".into(),
        id: id.to_string(),
        title: format!("漫游 {id}"),
        artist: "测试".into(),
        album: String::new(),
        album_id: None,
        duration: 150.,
        cover_url: None,
    }
}
fn batch(id: u32) -> Vec<OnlineSong> {
    (id..id + 3).map(song).collect()
}
struct Mock {
    requests: mpsc::Receiver<Req>,
    playback: mpsc::Receiver<PlaybackControl>,
    events: mpsc::Sender<Evt>,
}
impl Mock {
    fn attach(s: &mut AppState) -> Self {
        let (tx, requests) = mpsc::channel();
        let (playback, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        s.netease = Some(netease::Worker::fixture(tx, playback, rx));
        s.browsing_fm = true;
        s.online_songs = batch(1);
        s.online_home = Some(OnlineHome {
            fm: batch(1),
            daily: batch(3),
            ..Default::default()
        });
        s.repeat = RepeatMode::Off;
        Self {
            requests,
            playback: commands,
            events,
        }
    }
    fn fm_request(&self) -> Option<u64> {
        self.requests.try_iter().find_map(|r| match r {
            Req::MoreFm { request } => Some(request),
            _ => None,
        })
    }
    fn next_play(&self, id: u32) -> netease::PlaybackRequest {
        let play = self
            .playback
            .try_iter()
            .find_map(|req| match req {
                PlaybackControl::Play(play) => Some(play),
                _ => None,
            })
            .expect("expected playback");
        assert_eq!(play.song.id, id.to_string());
        play
    }
    fn reply(
        &self,
        s: &mut AppState,
        request: u64,
        result: Result<Vec<OnlineSong>, String>,
        cx: &mut Context<AppState>,
    ) {
        self.events.send(Evt::MoreFm { request, result }).unwrap();
        s.pump_netease(0., cx);
    }
}
fn finish(s: &mut AppState, cx: &mut Context<AppState>) {
    let song = s.pending_online.clone().unwrap();
    let mut snap = s.engine.snapshot();
    snap.track = PathBuf::from(format!("mock-{}", song.id));
    snap.stream_ready = Some(s.active_online_request.unwrap());
    s.now_online = Some(NowPlaying {
        title: song.title,
        artist: song.artist,
        path: snap.track.clone(),
        preview: false,
        provider: Some(song.provider),
        id: Some(song.id),
    });
    snap.playing = true;
    snap.ended = false;
    s.update_online_stream(&snap, cx);
    s.advance_playback(&snap, cx);
    snap.playing = false;
    snap.ended = true;
    s.advance_playback(&snap, cx);
    s.snap = snap;
}

#[cfg(target_os = "windows")]
#[gpui::test]
fn paused_during_batch_gap_waits_for_play_to_continue(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_browsed_online(song(3), cx);
        m.next_play(3);
        let request = m.fm_request().unwrap();
        finish(s, cx);
        assert!(s.fm.waiting());
        let ended = s.snap.clone();
        s.apply_system_media_command(crate::media_controls::MediaCommand::Pause, cx);
        assert!(!s.fm.waiting());
        m.reply(s, request, Ok(batch(4)), cx);
        assert!(!s.fm_tick(Instant::now(), cx));
        assert!(m.playback.try_recv().is_err());
        s.snap = ended;
        // The mock stream only exists in the injected end-of-batch snapshot.
        s.toggle_from_snapshot(false, false, cx);
        m.next_play(4);
    });
}

#[gpui::test]
fn failed_audio_is_skipped_but_an_outage_does_not_spin(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_online_collection(&batch(1), false, cx);
        for id in 1..=4 {
            let play = m.next_play(id);
            if id == 2 {
                m.reply(s, m.fm_request().unwrap(), Ok(batch(4)), cx);
            }
            m.events
                .send(Evt::PlaybackError {
                    request: play.request,
                    message: "unavailable".into(),
                })
                .unwrap();
            s.pump_netease(0., cx);
            assert_eq!(s.fm_tick(Instant::now(), cx), id < 4);
        }
        assert!(!s.fm.waiting());
        assert!(
            m.playback
                .try_iter()
                .all(|p| matches!(p, PlaybackControl::Cancel))
        );
        s.step_queue(1, cx);
        m.next_play(5);
        finish(s, cx);
        assert_eq!(s.fm.skipped, 0);
        m.next_play(6);
    });
}

#[gpui::test]
fn restarting_uses_latest_page_and_rejects_old_response(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_browsed_online(song(3), cx);
        m.next_play(3);
        m.reply(s, m.fm_request().unwrap(), Ok(batch(4)), cx);
        s.play_browsed_online(song(6), cx);
        m.next_play(6);
        let old = m.fm_request().unwrap();
        s.play_online_collection(&s.online_songs.clone(), false, cx);
        m.next_play(4);
        finish(s, cx);
        m.next_play(5);
        let current = m.fm_request().unwrap();
        m.reply(s, old, Ok(batch(90)), cx);
        assert!(s.fm.pending_until.is_some());
        m.reply(s, current, Ok(batch(7)), cx);
        finish(s, cx);
        m.next_play(6);
        finish(s, cx);
        m.next_play(7);
    });
}

#[gpui::test]
fn late_fourth_track_resumes_once_then_plays_across_batches(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.repeat = RepeatMode::All;
        s.play_online_collection(&batch(1), false, cx);
        m.next_play(1);
        assert!(m.fm_request().is_none());
        finish(s, cx);
        m.next_play(2);
        let request = m.fm_request().unwrap();
        finish(s, cx);
        let third = m.next_play(3);
        assert!(third.next_source.borrow().is_none());
        finish(s, cx);
        assert!(s.fm.waiting());
        assert!(m.playback.try_recv().is_err());
        assert!(m.fm_request().is_none());
        m.reply(
            s,
            request,
            Ok([2, 3, 4, 4, 5, 6].into_iter().map(song).collect()),
            cx,
        );
        assert_eq!(third.next_source.borrow().as_ref().unwrap().id, "4");
        assert!(s.fm_tick(Instant::now(), cx));
        assert!(!s.fm_tick(Instant::now(), cx));
        m.next_play(4);
        assert_eq!(s.manual_queue.len(), 2);
        finish(s, cx);
        m.next_play(5);
        let request = m.fm_request().unwrap();
        m.reply(s, request, Ok(batch(7)), cx);
        finish(s, cx);
        m.next_play(6);
        finish(s, cx);
        m.next_play(7);
        assert_eq!(s.manual_queue.len(), 2);
    });
}

#[gpui::test]
fn rapid_skips_share_request_and_stale_fm_cannot_take_over_daily(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_browsed_online(song(3), cx);
        m.next_play(3);
        let old = m.fm_request().unwrap();
        for _ in 0..5 {
            s.step_queue(1, cx);
        }
        assert!(m.fm_request().is_none());
        s.queue_track(QueueTrack::Online(song(50)), QueuePlacement::Next, cx);
        m.reply(s, old, Ok(batch(4)), cx);
        s.fm_tick(Instant::now(), cx);
        m.next_play(50);
        finish(s, cx);
        m.next_play(4);
        finish(s, cx);
        m.next_play(5);
        let request = m.fm_request().unwrap();
        s.play_online(song(3), cx);
        m.next_play(3);
        assert!(!s.personal_fm_active());
        m.reply(s, request, Ok(batch(7)), cx);
        assert!(!s.fm_tick(Instant::now(), cx));
        assert!(s.manual_queue.is_empty());
        finish(s, cx);
        m.next_play(4);
        assert!(m.fm_request().is_none());
    });
}

#[gpui::test]
fn repeat_one_does_not_prefetch_or_consume_an_online_insertion(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.browsing_fm = false;
        s.play_online(song(1), cx);
        m.next_play(1);
        s.queue_track(QueueTrack::Online(song(9)), QueuePlacement::Next, cx);
        assert_eq!(s.online_prefetch_target(&song(1)).unwrap().id, "9");
        s.repeat = RepeatMode::One;
        s.refresh_playback_successor();
        assert!(s.online_prefetch_target(&song(1)).is_none());
        finish(s, cx);
        m.next_play(1);
        assert_eq!(s.manual_queue.len(), 3);
        s.step_playback(1, cx);
        m.next_play(9);
        assert_eq!(s.manual_queue.len(), 2);
    });
}

#[gpui::test]
fn repeat_and_sleep_take_priority_over_fm(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_browsed_online(song(3), cx);
        m.next_play(3);
        let request = m.fm_request().unwrap();
        s.repeat = RepeatMode::One;
        finish(s, cx);
        m.next_play(3);
        s.repeat = RepeatMode::Off;
        s.set_stop_at(Some(listening_tools::StopAt::Track), cx);
        finish(s, cx);
        m.reply(s, request, Ok(batch(4)), cx);
        assert!(!s.fm_tick(Instant::now(), cx));
        assert!(m.playback.try_recv().is_err());
        assert_eq!(s.manual_queue.len(), 3);
    });
}

#[gpui::test]
fn duplicate_and_failed_batches_retry_with_a_limit_and_manual_recovery(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_browsed_online(song(3), cx);
        m.next_play(3);
        finish(s, cx);
        for i in 0..=BACKOFF.len() {
            let request = m.fm_request().unwrap();
            let result = if i == 0 {
                Ok(batch(1))
            } else {
                Err("offline".into())
            };
            m.reply(s, request, result, cx);
            s.fm_tick(Instant::now(), cx);
            assert!(m.fm_request().is_none());
            assert!(m.playback.try_recv().is_err());
            s.fm_tick(Instant::now() + Duration::from_secs(20), cx);
        }
        assert!(!s.fm.waiting());
        assert!(m.fm_request().is_none());
        s.step_queue(1, cx);
        let request = m.fm_request().unwrap();
        m.reply(s, request, Ok(batch(4)), cx);
        s.fm_tick(Instant::now(), cx);
        m.next_play(4);
        assert_eq!(s.fm.failures, 0);
    });
}

#[gpui::test]
fn lost_fm_request_expires_and_late_response_cannot_replace_retry(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_browsed_online(song(3), cx);
        m.next_play(3);
        let old = m.fm_request().unwrap();
        finish(s, cx);
        let deadline = s.fm.pending_until.unwrap();
        assert!(s.fm_tick(deadline, cx));
        assert!(s.fm.pending_until.is_none());
        assert!(m.fm_request().is_none());
        m.reply(s, old, Ok(batch(70)), cx);
        assert!(s.manual_queue.is_empty());
        assert!(s.fm_tick(s.fm.retry.unwrap(), cx));
        let new = m.fm_request().unwrap();
        assert_ne!(old, new);
        m.reply(s, old, Ok(batch(80)), cx);
        m.reply(s, new, Ok(batch(4)), cx);
        assert!(s.fm_tick(Instant::now(), cx));
        m.next_play(4);
        assert_eq!(s.manual_queue.len(), 2);
        assert_eq!(s.fm.failures, 0);
        assert!(!s.fm_tick(Instant::now(), cx));
    });
}

#[gpui::test]
fn natural_endurance_preserves_order_and_bounds_across_400_batches(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    let m = app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_online_collection(&batch(1), false, cx);
        m
    });
    for first in (1..=1200).step_by(3) {
        app.update(cx, |s, cx| {
            m.next_play(first);
            finish(s, cx);
            m.next_play(first + 1);
            let request = m.fm_request().unwrap();
            finish(s, cx);
            m.next_play(first + 2);
            let late = first % 2 == 1;
            if late {
                finish(s, cx);
                assert!(s.fm.waiting());
            }
            let mut incoming = batch(first + 3);
            incoming.insert(0, song(first + 2));
            m.reply(s, request, Ok(incoming), cx);
            if late {
                assert!(s.fm_tick(Instant::now(), cx));
            } else {
                finish(s, cx);
            }
            assert!(m.fm_request().is_none());
            assert_eq!(s.manual_queue.len(), 2);
            assert!(s.itinerary.previous.len() <= HISTORY);
            assert!(s.online_songs.len() <= HISTORY);
        });
        cx.run_until_parked();
    }
    m.next_play(1201);
}

#[gpui::test]
fn long_session_keeps_recent_history_and_short_tail(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    app.update(cx, |s, cx| {
        let m = Mock::attach(s);
        s.play_online_collection(&batch(1), false, cx);
        for id in 1..=105 {
            m.next_play(id);
            if id % 3 == 2 {
                let request = m.fm_request().unwrap();
                m.reply(s, request, Ok(batch(id + 2)), cx);
            }
            assert!(m.fm_request().is_none());
            assert!(s.manual_queue.len() <= 4);
            assert!(s.itinerary.previous.len() <= HISTORY);
            assert!(s.online_songs.len() <= HISTORY);
            s.step_queue(1, cx);
        }
        m.next_play(106);
        s.step_queue(-1, cx);
        m.next_play(105);
        s.step_queue(1, cx);
        m.next_play(106);
    });
}

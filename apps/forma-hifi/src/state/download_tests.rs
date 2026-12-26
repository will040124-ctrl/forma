use super::*;
use crate::catalog::fixture;
use crate::netease::{Evt, OnlineSong, PlaybackControl, Req};
use forma_audio::decode::tests_support::write_wav;
use std::path::Path;

fn single(id: &str) -> OnlineSong {
    fixture("netease", id, "天光", "海岸公路", 2.)
}

fn album_copy(root: &Path) -> PathBuf {
    let album = root.join("网易云专辑/33");
    std::fs::create_dir_all(&album).unwrap();
    let file = album.join("001 - 天光.wav");
    write_wav(&file, 44100, 2.);
    std::fs::write(
        album.join("forma-album.json"),
        serde_json::json!({
            "id":"33", "name":"第一班车", "artist":"海岸公路", "published":null,
            "tracks":[{"id":"92", "title":"天光", "artist":"海岸公路", "file":"001 - 天光.wav"}]
        })
        .to_string(),
    )
    .unwrap();
    file
}

#[gpui::test]
fn download_queue_retains_the_next_distinct_item_after_failure(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _commands) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.download_online_track(single("1"), cx);
        s.download_online_track(single("1"), cx);
        s.download_online_track(single("2"), cx);
        let Req::Download(job) = requests.try_recv().unwrap() else {
            panic!("missing first task");
        };
        assert_eq!(job.spec.target.id(), "1");
        assert!(requests.try_recv().is_err());
        events
            .send(Evt::Download(crate::downloads::Notice::Finished(
                job.run,
                Err("请求超时".into()),
            )))
            .unwrap();
        s.pump_netease(0., cx);
        assert!(
            matches!(requests.try_recv(),Ok(Req::Download(job)) if job.spec.target.id()=="2"),
            "second song should start exactly once"
        );
    });
}

#[gpui::test]
fn download_album_copy_plays_without_an_online_request_or_a_queue_change(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let file = album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, _requests) = mpsc::channel();
    let (play, commands) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.tracks = forma_library::scan_catalog(tmp.path());
        assert_eq!(s.tracks.len(), 1);
        s.rebuild_local_shelves();
        let song = single("92");
        s.online_queue = vec![single("91"), song.clone(), single("93")];
        s.online_queue_pos = 1;
        assert!(s.send_play_from(song, Some(0.25), false, cx));
        assert!(
            commands
                .try_iter()
                .all(|c| matches!(c, PlaybackControl::Cancel)),
            "downloaded tracks must not contact the playback service"
        );
        assert_eq!(s.now_online.as_ref().map(|s| &s.path), Some(&file));
        assert_eq!(s.online_queue.len(), 3);
        assert_eq!(s.online_queue_pos, 1);
        assert_eq!(s.online_queue[1].provider, "netease");
        assert_eq!(s.online_resume_position, Some(0.25));
        let mut snap=s.engine.snapshot();
        for _ in 0..200 {
            if snap.stream_ready==s.active_online_request && snap.position>=0.22 {break;}
            std::thread::sleep(Duration::from_millis(10));
            snap=s.engine.snapshot();
        }
        assert_eq!(snap.stream_ready,s.active_online_request);
        assert!(snap.position>=0.22,"resume position {}",snap.position);
        s.update_online_stream(&snap,cx);
        assert!(s.snapshot_matches_track(&snap));
        assert!(s.pending_online.is_none());
        assert!(matches!(s.playback_checkpoint(&snap),Some(LastSession::Online(saved,_)) if saved.id=="92"));
        s.step_playback(1,cx);
        assert!(commands.try_iter().any(|c|matches!(c,PlaybackControl::Play(r) if r.song.id=="93")));
    });
}

#[gpui::test]
fn download_copy_keeps_an_online_favorite_playable_after_source_removal(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.tracks = forma_library::scan_catalog(tmp.path());
        s.rebuild_local_shelves();
        s.toggle_saved_song(single("92"), cx);
        s.sources.selection.remove_active();
        let page = s.studio_selection();
        assert_eq!(page.saved.len(), 1);
        assert_eq!(page.saved_unavailable, 0);
        assert_eq!(page.queue(studio::Section::Saved, 0).len(), 1);
        assert_eq!(s.playlist_store.favorites.len(), 0);
    });
}

#[gpui::test]
fn download_copy_is_scoped_to_its_provider_and_missing_files_fall_back(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let file = album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, _requests) = mpsc::channel();
    let (play, commands) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s,cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.tracks = forma_library::scan_catalog(tmp.path());
        s.rebuild_local_shelves();
        s.sources.selection.select("qq");
        let mut wrong = single("92");
        wrong.provider = "qq".to_owned();
        for song in [wrong,single("91")] {
            assert!(s.send_play(song.clone(),false,cx));
            assert!(matches!(commands.try_recv(),Ok(PlaybackControl::Play(r)) if AppState::same_song(&r.song,&song)));
        }
        std::fs::remove_file(file).unwrap();
        assert!(s.send_play(single("92"),false,cx));
        assert!(matches!(commands.try_recv(),Ok(PlaybackControl::Play(r)) if r.song.provider=="netease" && r.song.id=="92"));
    });
}

use crate::downloads::{Action, Notice, Phase};

#[gpui::test]
fn download_batches_skip_finished_local_or_unavailable_favorites(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _commands) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.scan_rx = None;
        s.tracks = forma_library::scan_catalog(tmp.path());
        s.rebuild_local_shelves();
        s.toggle_saved_song(single("92"), cx);
        let other = fixture("netease", "95", "云海", "张三", 180.);
        s.toggle_saved_song(other, cx);
        s.toggle_saved_song(fixture("qq", "99", "明天", "小舟", 175.), cx);
        s.download_saved(cx);
        assert_eq!(s.saved_online().len(), 3);
        assert_eq!(s.downloads.tasks.len(), 1);
        assert!(matches!(requests.try_recv(),Ok(Req::Download(job)) if job.spec.target.id()=="95"));
        s.download_saved(cx);
        assert_eq!(s.downloads.tasks.len(), 1);
    });
}

#[gpui::test]
fn download_pause_on_unmounted_library_or_source_disconnect(cx: &mut gpui::TestAppContext) {
    use crate::music_sources::Disconnect;
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _commands) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.scan_rx = None;
        for id in ["1", "2"] {
            s.download_online_track(single(id), cx);
        }
        let Req::Download(first) = requests.try_recv().unwrap() else {
            panic!()
        };
        let id = s.downloads.tasks[0].id;
        s.library_dirs = vec![tmp.path().join("other")];
        s.library_dir = s.library_dirs[0].clone();
        s.rescan_library(cx);
        assert_eq!(*first.stop.borrow(), Some(crate::downloads::Action::Pause));
        events
            .send(Evt::Download(Notice::Finished(
                first.run,
                Err("停止".into()),
            )))
            .unwrap();
        s.pump_netease(0., cx);
        assert!(
            s.downloads
                .tasks
                .iter()
                .all(|t| matches!(t.phase, Phase::Paused))
        );
        s.control_download(id, Action::Resume, cx);
        assert!(s.downloads.active.is_empty() && requests.try_recv().is_err());
        s.library_dirs.push(tmp.path().into());
        s.control_download(id, Action::Resume, cx);
        let Req::Download(second) = requests.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(second.spec.root, tmp.path());
        s.sources.confirm = Some(Disconnect::Remove);
        s.disconnect_source(Disconnect::Remove, cx);
        assert_eq!(*second.stop.borrow(), Some(crate::downloads::Action::Pause));
    });
}

#[gpui::test]
fn download_lost_worker_marks_active_failed_and_does_not_consume_queue(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _commands) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.download_online_track(single("1"), cx);
        s.download_online_track(single("2"), cx);
        assert!(matches!(requests.try_recv(), Ok(Req::Download(_))));
        drop(events);
        s.pump_netease(0., cx);
        assert!(s.downloads.active.is_empty());
        assert!(matches!(s.downloads.tasks[0].phase, Phase::Failed(_)));
        assert!(matches!(s.downloads.tasks[1].phase, Phase::Paused));
        assert!(requests.try_recv().is_err());
    });
}
#[gpui::test]
fn download_preference_favors_network_only_when_source_is_still_added(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let path = album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, _requests) = mpsc::channel();
    let (play, commands) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.scan_rx = None;
        s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
        s.tracks = forma_library::scan_catalog(tmp.path());
        s.rebuild_local_shelves();
        s.downloads.set_prefer_local(false).unwrap();
        assert!(s.send_play(single("92"), false, cx));
        assert!(matches!(commands.try_recv(), Ok(PlaybackControl::Play(_))));
        s.sources.selection.remove_active();
        assert!(s.send_play(single("92"), false, cx));
        assert!(s.playing_download);
        assert!(
            commands
                .try_iter()
                .all(|c| matches!(c, PlaybackControl::Cancel))
        );
        s.cancel_online_request();
        std::fs::remove_file(path).unwrap();
        assert!(!s.send_play(single("92"), false, cx));
        assert!(
            commands
                .try_iter()
                .all(|c| matches!(c, PlaybackControl::Cancel))
        );
    });
}

#[gpui::test]
fn download_local_failure_before_first_frame_retries_original_once(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, _requests) = mpsc::channel();
    let (play, commands) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.sources.selection.relay = false;
        s.scan_rx = None;
        s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
        s.tracks = forma_library::scan_catalog(tmp.path());
        s.rebuild_local_shelves();
        s.online_queue = vec![single("92")];
        assert!(s.send_play_from(single("92"), Some(0.35), false, cx));
        s.interrupted_stream(None, cx);
        assert!(matches!(commands.try_recv(),Ok(PlaybackControl::Play(r)) if r.song.id=="92"));
        assert!(!s.playing_download);
        assert_eq!(s.online_resume_position, Some(0.35));
        s.pending_online = None;
        s.interrupted_stream(None, cx);
        assert!(
            commands
                .try_iter()
                .all(|c| matches!(c, PlaybackControl::Cancel))
        );
    });
}

#[gpui::test]
fn download_copy_uses_the_same_heart_as_the_saved_platform_track(cx: &mut gpui::TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    album_copy(root.path());
    let app = cx.new(|cx| AppState::new(cx, root.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.tracks = forma_library::scan_catalog(root.path());
        s.rebuild_local_shelves();
        let mut other = single("92");
        other.provider = "qq".into();
        s.toggle_saved_song(other, cx);
        assert!(!s.is_local_track_favorite(0));
        s.toggle_saved_song(single("92"), cx);
        assert!(s.is_local_track_favorite(0));
        assert!(s.playlist_store.favorites.is_empty());
        s.toggle_local_favorite(0, cx);
        assert!(!s.saved_song(Some("netease"), "92"));
        assert!(s.saved_song(Some("qq"), "92"));
        s.toggle_local_favorite(0, cx);
        assert!(s.saved_song(Some("netease"), "92"));
        assert!(s.playlist_store.favorites.is_empty());
        assert_eq!(s.studio_selection().saved_version_count(), 2);
    });
}

#[gpui::test]
fn download_missing_favorite_can_be_downloaded_again_without_waiting_for_scan(
    cx: &mut gpui::TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let file = album_copy(root.path());
    let app = cx.new(|cx| AppState::new(cx, root.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.tracks = forma_library::scan_catalog(root.path());
        s.rebuild_local_shelves();
        s.toggle_saved_song(single("92"), cx);
        s.download_saved(cx);
        assert!(requests.try_recv().is_err());
        std::fs::remove_file(&file).unwrap();
        s.download_saved(cx);
        assert!(matches!(requests.try_recv(),Ok(Req::Download(job))if job.spec.target.id()=="92"));
    });
}

#[gpui::test]
fn download_removed_provider_is_not_prefetched_or_reopened_after_rescan(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, _requests) = mpsc::channel();
    let (play, commands) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        let mut other = single("11");
        other.provider = "qq".into();
        s.sources.selection.select("qq");
        s.sources.selection.remove_active();
        s.online_queue = vec![single("91"), other.clone()];
        s.online_queue_pos = 0;
        assert!(s.online_prefetch_target(&single("91")).is_none());
        assert!(!s.send_play(other, false, cx));
        assert!(commands.try_recv().is_err());
    });
}

#[gpui::test]
fn download_search_badges_track_exact_versions_and_cancelled_jobs(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    album_copy(tmp.path());
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _commands) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.tracks = forma_library::scan_catalog(tmp.path());
        s.rebuild_local_shelves();
        assert_eq!(s.download_badge(&single("92")), Some("已下载"));
        assert_eq!(s.download_badge(&single("21")), None);
        s.download_online_track(single("21"), cx);
        let Req::Download(job) = requests.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(s.download_badge(&single("21")), Some("下载中"));
        s.download_online_track(single("22"), cx);
        assert_eq!(s.download_badge(&single("22")), Some("已排队"));
        let id = s.downloads.tasks[1].id;
        s.control_download(id, Action::Pause, cx);
        assert_eq!(s.download_badge(&single("22")), Some("已暂停"));
        let id = s.downloads.tasks[0].id;
        s.control_download(id, Action::Cancel, cx);
        events
            .send(Evt::Download(Notice::Finished(
                job.run,
                Err("stopped".into()),
            )))
            .unwrap();
        s.pump_netease(0., cx);
        assert_eq!(s.download_badge(&single("21")), None);
    });
}

#[gpui::test]
fn download_chooses_another_local_copy_before_contacting_the_provider(
    cx: &mut gpui::TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let album = album_copy(root.path());
    let dir = netease::download_root(root.path(), "netease", "单曲");
    std::fs::create_dir_all(&dir).unwrap();
    let second = dir.join("高清版本.wav");
    write_wav(&second, 96000, 2.);
    crate::offline::write_receipt(&second, "netease", "92", netease::Quality::Hires).unwrap();
    let app = cx.new(|cx| AppState::new(cx, root.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
        s.tracks = forma_library::scan_catalog(root.path());
        s.rebuild_local_shelves();
        s.sources.selection.remove_active();
        assert_eq!(
            s.tracks[s.present_download(&single("92")).unwrap()].path,
            second
        );
        std::fs::remove_file(&second).unwrap();
        assert!(s.send_play(single("92"), false, cx));
        assert_eq!(s.now_online.as_ref().unwrap().path, album);
    });
}

#[gpui::test]
fn download_filters_use_the_same_tracks_as_offline_play_all(cx: &mut gpui::TestAppContext) {
    use crate::downloads::Filter;
    let root = tempfile::tempdir().unwrap();
    album_copy(root.path());
    let dir = netease::download_root(root.path(), "qq", "单曲");
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("旧单曲.wav");
    write_wav(&old, 44100, 2.);
    let app = cx.new(|cx| AppState::new(cx, root.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.tracks = forma_library::scan_catalog(root.path());
        s.rebuild_local_shelves();
        s.toggle_saved_song(single("92"), cx);
        assert_eq!(s.offline_entries().len(), 2);
        s.downloads.filter = Filter::Provider("qq");
        assert_eq!(s.offline_entries().len(), 1);
        assert_eq!(s.tracks[s.offline_entries()[0].index].path, old);
        s.downloads.filter = Filter::Unlinked;
        assert_eq!(s.offline_entries().len(), 1);
        assert!(s.offline_entries()[0].id.is_none());
        s.downloads.filter = Filter::Favorites;
        assert_eq!(s.offline_entries().len(), 1);
        assert_eq!(s.offline_entries()[0].id.as_deref(), Some("92"));
    });
}

#[gpui::test]
fn download_two_cached_favorites_reach_the_live_catalog_and_stay_playable_after_restart(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let library = tmp.path().join("音乐");
    let ledger = tmp.path().join("downloads-v1.json");
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(cache.join("audio")).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let omni = Arc::new(folia_omni::Omni::new(cache.clone(), "forma-batch-test".into()).unwrap());
    let q = omni.resolve_audio_quality("qq", netease::Quality::High);
    let songs = [
        fixture("qq", "morning", "天亮之前", "海岛", 3.),
        fixture("qq", "evening", "月光之后", "海岛", 3.),
    ];
    for song in &songs {
        write_wav(
            &cache
                .join("audio")
                .join(format!("qq-{}-{}.wav", song.id, q.id())),
            44100,
            3.,
        );
    }
    let app = cx.new(|cx| AppState::new(cx, library.clone()));
    let (tx, requests) = mpsc::channel();
    let (play, commands) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    let visual = cx.add_empty_window();
    visual.update(|window, cx| {
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, play, rx));
            s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            s.sources.selection.select("qq");
            s.online_quality = q;
            s.downloads = crate::downloads::Manager::open(Some(ledger.clone()));
            for song in &songs {
                s.toggle_saved_song(song.clone(), cx);
            }
            s.download_saved(cx);
            assert_eq!(s.downloads.tasks.len(), 2);
            for _ in 0..2 {
                let Req::Download(job) = requests.try_recv().unwrap() else {
                    panic!()
                };
                runtime.block_on(netease::run_fixture_download(
                    omni.clone(),
                    job,
                    events.clone(),
                ));
                s.pump_netease(0., cx);
            }
            assert!(s.downloads.active.is_empty());
            assert!(
                s.downloads
                    .tasks
                    .iter()
                    .all(|t| matches!(t.phase, Phase::Done(_)))
            );
            // Both completions arrived before the first catalog response was read.
            // The real scanner must absorb both writes without a manual rescan.
            for _ in 0..250 {
                s.poll_catalogue(window, cx);
                if s.scan_rx.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            assert_eq!(s.offline.items.len(), 2);
            assert_eq!(s.tracks.len(), 2);
            assert!(
                s.studio_selection()
                    .saved
                    .iter()
                    .all(|row| row.reason.starts_with("已下载"))
            );
            s.downloads = crate::downloads::Manager::open(Some(ledger));
            assert_eq!(s.downloads.tasks.len(), 2);
            s.clear_download_history(cx);
            assert!(s.downloads.tasks.is_empty());
            s.sources.selection.remove_active();
            for song in &songs {
                assert!(s.present_download(song).is_some());
                assert!(s.send_play(song.clone(), false, cx));
                assert!(s.playing_download);
            }
            assert!(
                commands
                    .try_iter()
                    .all(|cmd| matches!(cmd, PlaybackControl::Cancel))
            );
        })
    });
}

fn offline_queue(s: &mut AppState, root: &Path) {
    s.scan_rx = None;
    s.engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    album_copy(root);
    let dir = netease::download_root(root, "netease", "单曲");
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("first.wav");
    write_wav(&first, 44100, 2.);
    crate::offline::write_receipt(&first, "netease", "91", netease::Quality::Lossless).unwrap();
    s.tracks = forma_library::scan_catalog(root);
    s.rebuild_local_shelves();
    s.sources.selection.remove_active();
    s.online_queue = vec![single("91"), single("99"), single("92")];
    s.online_queue_pos = 0;
    s.repeat = RepeatMode::Off;
    s.shuffle = false;
}

#[gpui::test]
fn download_gap_preserves_the_original_positions_when_skipping(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        offline_queue(s, tmp.path());
        assert_eq!(s.next_automatic_index(0, 3), Some(2));
        assert_eq!(s.next_automatic_index(2, 3), None);
        s.step_playback(1, cx);
        assert_eq!(s.online_queue_pos, 2);
        assert!(s.playing_download);
        s.step_playback(-1, cx);
        assert_eq!(s.online_queue_pos, 0);
        s.play_queued_online(&single("99"), cx);
        assert_eq!(s.online_queue_pos, 0);
        s.repeat = RepeatMode::All;
        assert_eq!(s.next_automatic_index(2, 3), Some(0));
        s.repeat = RepeatMode::Off;
        s.shuffle = true;
        let next = s.next_automatic_index(0, 3);
        assert_eq!(next, Some(2));
        assert_eq!(s.next_automatic_index(2, 3), None);
        assert_eq!(s.online_queue[1].id, "99");
        s.shuffle = false;
        let path = s.tracks[s.present_download(&single("92")).unwrap()]
            .path
            .clone();
        s.engine.command(Command::Stop);
        std::fs::remove_file(path).unwrap();
        assert_eq!(s.next_automatic_index(0, 3), None);
        s.shuffle = true;
        s.shuffle_played.clear();
        let generation = s.playback_generation;
        s.step_playback(1, cx);
        assert_eq!(
            s.playback_generation, generation,
            "a missing shuffle target cannot restart this song"
        );
        s.shuffle = false;
        s.step_playback(1, cx);
        assert_eq!(s.online_queue_pos, 0);
        s.sources.selection.select("netease");
        assert_eq!(s.next_automatic_index(0, 3), Some(1));
        s.step_playback(1, cx);
        assert_eq!(
            s.online_queue_pos, 0,
            "worker refused a newly available song"
        );
    });
}

#[gpui::test]
fn download_gap_manual_queue_skips_and_keeps_unavailable_entries(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        offline_queue(s, tmp.path());
        s.materialize_tail();
        let unlinked = s.manual_queue[0].id;
        assert_eq!(s.manual_queue.len(), 2);
        s.step_playback(1, cx);
        assert_eq!(s.online_queue_pos, 2);
        assert_eq!(s.manual_queue.len(), 1);
        assert_eq!(s.manual_queue[0].id, unlinked);
        assert_eq!(s.itinerary.previous.len(), 1);
        s.step_playback(-1, cx);
        assert_eq!(s.online_queue_pos, 0);
        assert_eq!(s.manual_queue.len(), 2);
        assert_eq!(s.manual_queue[1].id, unlinked);
        s.step_playback(1, cx);
        s.step_playback(1, cx);
        assert_eq!(s.online_queue_pos, 2);
        assert_eq!(s.manual_queue[0].id, unlinked);
    });
}

#[gpui::test]
fn download_gap_explicit_selection_cannot_move_the_cursor_on_failure(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        offline_queue(s, tmp.path());
        assert!(s.send_play(single("91"), false, cx));
        let request = s.active_online_request;
        s.play_queued_online(&single("99"), cx);
        assert_eq!(s.online_queue_pos, 0);
        assert_eq!(s.active_online_request, request);
        s.play_online(single("99"), cx);
        assert_eq!(s.online_queue.len(), 3);
        s.play_online_collection(&[single("99"), single("92")], false, cx);
        assert_eq!(s.online_queue_pos, 1);
        assert_eq!(s.online_queue[1].id, "92");
        assert_ne!(s.active_online_request, request);
        s.play_online_collection(&[single("99")], false, cx);
        assert_eq!(s.online_queue.len(), 2);
        assert_eq!(s.online_queue_pos, 1);
    });
}

#[gpui::test]
fn download_gap_previous_skips_missing_songs_and_preserves_their_order(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        offline_queue(s, tmp.path());
        s.online_queue_pos = 2;
        s.materialize_tail();
        s.step_playback(-1, cx);
        assert_eq!(s.online_queue_pos, 0);
        assert!(s.itinerary.previous.is_empty());
        assert_eq!(s.manual_queue.len(), 2);
        for (entry, id) in s.manual_queue.iter().zip(["99", "92"]) {
            assert!(matches!(&entry.track, QueueTrack::Online(song) if song.id==id));
        }
        s.step_playback(1, cx);
        assert_eq!(s.online_queue_pos, 2);
        assert_eq!(s.manual_queue.len(), 1);
    });
}

#[gpui::test]
fn download_gap_scoped_repeat_retains_missing_without_blocking_the_cycle(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        offline_queue(s, tmp.path());
        s.materialize_tail();
        let missing = s.manual_queue[0].id;
        s.repeat = RepeatMode::All;
        for expected in [2, 0, 2, 0, 2] {
            s.step_playback(1, cx);
            assert_eq!(s.online_queue_pos, expected);
            assert_eq!(s.manual_queue.iter().filter(|q| q.id == missing).count(), 1);
            assert_eq!(s.manual_queue.len() + s.itinerary.previous.len(), 2);
        }
    });
}

#[gpui::test]
fn download_gap_sleep_timer_stops_at_an_unavailable_album_neighbor(cx: &mut gpui::TestAppContext) {
    use super::listening_tools::StopAt;
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        offline_queue(s, tmp.path());
        s.online_queue[0].album_id = Some("1".into());
        s.online_queue[1].album_id = Some("1".into());
        s.online_queue[2].album_id = Some("2".into());
        s.materialize_tail();
        s.set_stop_at(Some(StopAt::Album), cx);
        assert!(s.sleep_at_boundary(cx));
        assert_eq!(s.online_queue_pos, 0);
        assert_eq!(s.manual_queue.len(), 2);
        assert_eq!(s.listening.stop, None);
        assert!(s.active_online_request.is_none());
    });
}

#[gpui::test]
fn download_exit_requests_a_durable_pause_before_the_profile_closes(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, _| {
        s.scan_rx = None;
        let ledger = tmp.path().join("downloads-v1.json");
        s.downloads = crate::downloads::Manager::open(Some(ledger.clone()));
        s.downloads
            .add(vec![crate::downloads::Spec {
                quality: netease::Quality::High,
                root: tmp.path().into(),
                target: crate::downloads::Target::Single(single("120")),
            }])
            .unwrap();
        let job = s.downloads.start().unwrap();
        let mut stop = job.stop.clone();
        let responder = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(stop.changed())
                .unwrap();
            assert_eq!(*stop.borrow(), Some(crate::downloads::Action::Pause));
            job.closed.send(Err("stopped".into())).unwrap();
        });
        s.flush_last_session();
        responder.join().unwrap();
        assert!(s.downloads.active.is_empty());
        assert_eq!(*job.stop.borrow(), Some(crate::downloads::Action::Pause));
        let after = crate::downloads::Manager::open(Some(ledger));
        assert!(matches!(
            after.tasks[0].phase,
            crate::downloads::Phase::Paused
        ));
    });
}

#[gpui::test]
fn download_parallel_dispatch_refills_slot_and_honors_lowered_limit(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    let (tx, requests) = mpsc::channel();
    let (play, _commands) = mpsc::channel();
    let (events, rx) = mpsc::channel();
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.netease = Some(netease::Worker::fixture(tx, play, rx));
        s.downloads
            .configure(crate::downloads::Options {
                parallel: 2,
                ..Default::default()
            })
            .unwrap();
        for id in ["1", "2", "3", "4"] {
            s.download_online_track(single(id), cx);
        }
        let next = || {
            let Req::Download(job) = requests.try_recv().unwrap() else {
                panic!()
            };
            job
        };
        let a = next();
        let b = next();
        assert!(requests.try_recv().is_err());
        s.downloads.reorder(4, 3).unwrap();
        let failed = |run| {
            events
                .send(Evt::Download(Notice::Finished(run, Err("failed".into()))))
                .unwrap()
        };
        failed(b.run);
        s.pump_netease(0., cx);
        let c = next();
        assert_eq!(c.spec.target.id(), "4");
        assert_eq!(*a.stop.borrow(), None);
        s.downloads.configure(Default::default()).unwrap();
        failed(c.run);
        s.pump_netease(0., cx);
        assert!(requests.try_recv().is_err());
        failed(a.run);
        s.pump_netease(0., cx);
        assert_eq!(next().spec.target.id(), "3");
        assert!(requests.try_recv().is_err());
    });
}

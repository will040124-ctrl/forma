use super::*;
use crate::catalog::fixture;
use std::sync::mpsc;

fn sample(id: u32) -> OnlineSong {
    let provider = if id % 2 == 0 { "netease" } else { "qq" };
    fixture(
        provider,
        &id.to_string(),
        &format!("冬日第{id}章"),
        &format!("歌手{}", id % 4),
        153.,
    )
}
#[test]
fn mixes_are_stable_diverse_and_weight_actual_listening() {
    let mut taste = Taste::default();
    let k = key("冬日", "风");
    let old = taste.score(&k, "", 32).0;
    taste.credit(k.clone(), "jazz", 8);
    assert!(taste.score(&k, "jazz", 32).0 > old);
    taste.recent.insert(k.clone());
    assert!(taste.score(&k, "jazz", 32).0 < old);
    let rank = || {
        order(
            (0..30)
                .chain(0..6)
                .map(|i| (100, Pick::from_online(&sample(i))))
                .collect(),
            24,
        )
    };
    let picks = rank();
    assert_eq!(
        picks.iter().map(Pick::key).collect::<HashSet<_>>().len(),
        24
    );
    assert_eq!(
        picks.iter().map(Pick::key).collect::<Vec<_>>(),
        rank().iter().map(Pick::key).collect::<Vec<_>>()
    );
    assert_ne!(picks[0].provider(), picks[1].provider());
    assert_ne!(picks[0].artist, picks[1].artist);
}
#[gpui::test]
fn partial_pages_keep_refilling_and_stale_batches_never_retake_playback(
    cx: &mut gpui::TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().into()));
    let (tx, requests) = mpsc::channel();
    let (playback, _plays) = mpsc::channel();
    let (_events, rx) = mpsc::channel();
    state.update(cx, |s, cx| {
        s.sources.selection.select("netease");
        s.sources.selection.select("qq");
        s.netease = Some(netease::Worker::fixture(tx, playback, rx));
        s.fetch_discovery(Purpose::Start, cx);
        let serial = s.studio.serial;
        let page = || Page {
            songs: (0..3).map(sample).collect(),
            missing: vec!["kugou".into()],
            editorial: Vec::new(),
        };
        s.cancel_discovery(cx);
        s.deliver_discovery(serial, Purpose::Start, page(), cx);
        assert!(!s.personal_fm_active());
        s.fetch_discovery(Purpose::Start, cx);
        let paused = s.studio.serial;
        s.toggle_play_in(false, cx);
        s.deliver_discovery(paused, Purpose::Start, page(), cx);
        assert!(!s.personal_fm_active());
        s.fetch_discovery(Purpose::Start, cx);
        s.deliver_discovery(s.studio.serial, Purpose::Start, page(), cx);
        assert!(s.mixed_fm());
        assert_eq!(s.manual_queue.len(), 2);
        let tail = requests
            .try_iter()
            .find_map(|req| {
                if let netease::Req::Discover {
                    serial,
                    mode: Purpose::Tail,
                    ..
                } = req
                {
                    Some(serial)
                } else {
                    None
                }
            })
            .unwrap();
        let mut common = sample(0);
        common.provider = "qq".into();
        let mut refill = page();
        refill
            .songs
            .extend([sample(5), common, sample(6), sample(7)]);
        s.deliver_discovery(tail, Purpose::Tail, refill, cx);
        assert_eq!(s.manual_queue.len(), 5);
        s.deliver_discovery(tail, Purpose::Tail, page(), cx);
        assert_eq!(s.manual_queue.len(), 5);
        s.leave_scope();
        s.deliver_discovery(tail, Purpose::Tail, page(), cx);
        assert!(s.manual_queue.is_empty() && !s.personal_fm_active());
        s.fetch_discovery(Purpose::Start, cx);
        s.send_play(sample(13), false, cx);
        s.deliver_discovery(s.studio.serial, Purpose::Start, page(), cx);
        assert!(!s.mixed_fm());
        assert_eq!(s.pending_online.as_ref().unwrap().id, "13");
    });
}

#[gpui::test]
fn saved_versions_round_trip_without_rewriting_likes_or_pending_queue(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        let mut local = crate::hub::native_preview::demo_track();
        local.artist = "山 / 川".into();
        local.title = "月光".into();
        local.duration = 201.;
        s.tracks = vec![local];
        s.rebuild_local_shelves();
        s.sources.selection.select("qq");
        let preferred = fixture("qq", "7", "月光", "川 / 山", 202.);
        let other = fixture("netease", "7", "月光", "山 / 川", 200.);
        let live = fixture("netease", "8", "月光 (Live)", "山 / 川", 201.);
        s.toggle_saved_song(live.clone(), cx);
        s.toggle_saved_song(preferred.clone(), cx);
        s.toggle_saved_song(other.clone(), cx);
        s.toggle_local_favorite(0, cx);
        let original = s.studio_selection();
        assert_eq!(original.saved_version_count(), 4);
        assert_eq!(original.saved.len(), 2);
        assert_eq!(original.saved[0].local, Some(0));
        assert_eq!(original.saved_versions[&0].len(), 3);
        assert_eq!(original.saved[1].title, live.title);
        assert_eq!(Taste::read(s, &original.saved).artists.values().sum::<i32>(), 10);
        s.studio.expanded_saved = Some(0);
        let entry = s.queued(QueueTrack::Online(live.clone()));
        s.manual_queue.push_back(entry);
        let track = QueueTrack::Online(preferred.clone());
        s.toggle_preferred_version(track.clone(), cx);
        let selected = s.studio_selection();
        assert_eq!(s.studio.expanded_saved, Some(0));
        assert_eq!(selected.saved[0].provider(), "qq");
        assert!(matches!(selected.queue(Section::Saved, 0).as_slice(),
            [QueueTrack::Online(a), QueueTrack::Online(b)] if a.provider == "qq" && b.id == live.id));
        assert!(matches!(selected.queue_from_version(0, 1).as_slice(),
            [QueueTrack::Local(..), QueueTrack::Online(b)] if b.id == live.id));
        assert!(selected.queue_from_version(0, 9).is_empty());
        assert_eq!(s.saved_online().len(), 3);
        assert!(s.is_local_track_favorite(0));
        assert_eq!(s.manual_queue.len(), 1);
        assert!(matches!(&s.manual_queue[0].track, QueueTrack::Online(song) if song.id == live.id));
        s.toggle_preferred_version(track.clone(), cx);
        assert_eq!(s.studio_selection().saved[0].local, Some(0));
        s.toggle_preferred_version(track.clone(), cx);
        s.sources.selection.remove_active();
        s.studio.reset_sources();
        let removed = s.studio_selection();
        assert_eq!(removed.saved[0].local, Some(0));
        assert!(removed.queue_from_version(0, 2).is_empty());
        assert!(s.is_preferred_version(&track));
        s.sources.selection.select("qq");
        s.studio.reset_sources();
        assert_eq!(s.studio_selection().saved[0].provider(), "qq");
        s.toggle_saved_song(preferred, cx);
        assert_eq!(s.studio_selection().saved_version_count(), 3);
        assert!(s.saved_song(Some("netease"), "7"));
        assert!(s.is_local_track_favorite(0));
        assert_eq!(s.studio_selection().saved[0].local, Some(0));
    });
}

#[gpui::test]
fn ambiguous_saved_tracks_stay_separate_and_unavailable_sources_are_skipped(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        for song in [
            fixture("netease", "a", "灯", "甲", 180.),
            fixture("netease", "b", "灯", "甲", 181.9),
            fixture("netease", "c", "灯", "甲", 183.8),
            fixture("netease", "d", "灯", "甲", 0.),
            fixture("netease", "e", "灯", "甲", 0.),
            fixture("netease", "f", "灯", "未知歌手", 180.),
            fixture("netease", "g", "灯", "未知歌手", 180.),
            fixture("netease", "h", "灯 (伴奏)", "甲", 180.),
            fixture("qq", "i", "云", "甲", 180.),
        ] {
            s.toggle_saved_song(song, cx);
        }
        let page = s.studio_selection();
        assert_eq!(page.saved.len(), 8);
        assert_eq!(page.saved_unavailable, 1);
        assert!(!page.saved[0].available);
        assert_eq!(page.queue(Section::Saved, 0).len(), 7);
        assert!(
            page.queue(Section::Saved, 0)
                .iter()
                .all(|t| matches!(t, QueueTrack::Online(song) if song.provider == "netease"))
        );
        assert_eq!(page.saved_version_count(), 9);
        assert_eq!(page.saved_versions[&6].len(), 2);
        assert_eq!(page.queue_from_version(6, 1).len(), 2);
    });
}

#[gpui::test]
fn cue_siblings_are_separate_even_when_an_online_copy_matches_both(cx: &mut gpui::TestAppContext) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        let mut first = crate::hub::native_preview::demo_track();
        first.cue_start = Some(0.);
        let mut second = first.clone();
        second.cue_start = Some(first.duration);
        s.toggle_saved_song(
            fixture("netease", "1", &first.title, &first.artist, first.duration),
            cx,
        );
        s.tracks = vec![first, second];
        s.rebuild_local_shelves();
        s.toggle_local_favorite(0, cx);
        s.toggle_local_favorite(1, cx);
        let page = s.studio_selection();
        assert_eq!(page.saved.len(), 2);
        assert_eq!(page.saved_version_count(), 3);
        assert!(matches!(page.queue(Section::Saved, 0).as_slice(),
            [QueueTrack::Local(_, Some(a)), QueueTrack::Local(_, Some(b))] if a != b));
    });
}

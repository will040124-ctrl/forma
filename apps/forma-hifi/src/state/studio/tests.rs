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

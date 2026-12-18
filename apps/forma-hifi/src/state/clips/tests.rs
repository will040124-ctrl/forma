use super::*;
use crate::{
    hub::native_preview::demo_track,
    lyrics_page::{LoadedLine, LyricStage, LyricStyle},
};
use gpui::TestAppContext;

fn library(s: &mut AppState, root: &std::path::Path) {
    s.scan_rx = None;
    s.netease = None;
    s.engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
    let audio = root.join("source.wav");
    forma_audio::decode::tests_support::write_wav(&audio, 44100, 8.);
    let mut t = demo_track();
    t.path = audio.clone();
    t.duration = 4.;
    t.cue_start = Some(0.);
    t.cue_end = Some(4.);
    let mut b = t.clone();
    b.cue_start = Some(4.);
    b.cue_end = Some(8.);
    s.clips.db = Collection::open(Some(root.join("test.json")));
    s.tracks = vec![t, b];
    s.selected = Some(0);
    s.lyric = Some(LyricStage::new(LoadedLyrics {
        word_timed: false,
        lines: (0..4)
            .map(|i| LoadedLine {
                start: f64::from(i),
                end: f64::from(i) + 0.8,
                text: i.to_string(),
                ..Default::default()
            })
            .collect(),
    }));
}

#[gpui::test]
fn reverse_line_range_respects_offsets_reopens_and_keeps_queue(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
    app.update(cx, |s, cx| {
        library(s, dir.path());
        s.begin_clips(cx);
        let d = s.clips.draft.as_mut().unwrap();
        let source = s.lyric.as_ref().unwrap().lyrics.clone();
        d.pick_line(&source, 2, 0.2);
        d.pick_line(&source, 1, 0.2);
        assert!((d.a - 1.2).abs() < 1e-6 && (d.b - 3.).abs() < 1e-6);
        d.move_edge(false, 3.6);
        assert!((d.a - 2.75).abs() < 1e-6);
        d.set_range(2.8, 1.);
        d.name.update(cx, |f, cx| f.set_value("副歌", cx));
        d.note.update(cx, |f, cx| f.set_value("吉他", cx));
        d.scene = Some(SavedScene::new(
            LyricStyle::Coast,
            LyricStyle::Coast.paired_backdrop(),
            111,
        ));
        s.save_clip(cx);
        s.clips.db = Collection::open(Some(dir.path().join("test.json")));
        assert_eq!(s.clip_hits("").len(), 1);
        assert_eq!(s.clip_hits("吉他")[0].1, "副歌");
        assert_eq!(s.clip_hits("海风电车").len(), 1);
        s.begin_clips(cx);
        assert_eq!(s.clips.draft.as_ref().unwrap().markers, vec![(0, 1., 2.8)]);
        s.clips.reveal_marker(0);
        assert!(s.clips.library && s.clips.selected == 0);
        s.lyric = None;
        s.selected = Some(1);
        s.itinerary.scoped = true;
        s.manual_queue.push_back(QueuedTrack {
            id: 116,
            track: QueueTrack::Local(s.tracks[1].path.clone(), Some(4.)),
        });
        assert!(s.listen_saved(0, Listen::Loop, cx));
        assert_eq!(s.selected, Some(0));
        assert_eq!((s.listening.a, s.listening.b), (Some(1.), Some(2.8)));
        assert_eq!(s.lyric_style, LyricStyle::Coast);
        assert!(s.clips.scene_for(s.playback_generation + 1).is_none());
        s.apply_track_visual();
        assert_eq!(s.lyric_style, LyricStyle::Coast);
        assert!(s.listen_saved(0, Listen::Lead, cx));
        assert_eq!(s.playhead.value(), 0.);
        assert_eq!(s.manual_queue.front().unwrap().id, 116);
        assert!(s.listening.b.is_none());
        s.set_stop_at(Some(StopAt::Track), cx);
        assert!(!s.listen_saved(0, Listen::Loop, cx));
        s.engine.command(Command::Stop);
    })
}

#[gpui::test]
fn file_move_preserves_clip_timing_and_cue_identity(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
    app.update(cx, |s, cx| {
        library(s, dir.path());
        s.begin_clips(cx);
        s.save_clip(cx);
        let old = s.tracks[0].path.clone();
        let new = dir.path().join("moved.wav");
        let before = s.clips.db.items[0].clone();
        std::fs::rename(&old, &new).unwrap();
        for t in &mut s.tracks { t.path.clone_from(&new); }
        assert!(s.clips.relink_file(&old, &[&s.tracks[1]]).is_err());
        assert_eq!(s.clips.db.items[0].source.path, old);
        s.clips.relink_file(&old, &[&s.tracks[0], &s.tracks[1]]).unwrap();
        let clips = Collection::open(Some(dir.path().join("test.json")));
        let after = &clips.items[0];
        assert!(after.source.current(&s.tracks[0]));
        assert_eq!((after.a, after.b), (before.a, before.b));
        assert_eq!(after.name, before.name);
        assert_eq!(after.note, before.note);
    });
}

#[gpui::test]
fn relink_and_deletion_require_confirmation(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, dir.path().into()));
    app.update(cx, |s, cx| {
        library(s, dir.path());
        s.begin_clips(cx);
        s.save_clip(cx);
        s.selected = Some(1);
        s.tracks[0].path = dir.path().join("missing.wav");
        assert!(!s.listen_saved(0, Listen::Start, cx));
        assert_eq!(s.selected, Some(1));
        s.clip_action(Action::Relink, cx);
        assert!(s.clips.draft.is_none());
        s.clip_action(Action::Relink, cx);
        assert_eq!(s.clips.db.items[0].source.cue_start, Some(0.));
        assert_eq!(s.clips.draft.as_ref().unwrap().source.cue_start, Some(4.));
        s.save_clip(cx);
        assert_eq!(s.clips.db.items[0].source.cue_start, Some(4.));
        s.clip_action(Action::Delete, cx);
        assert_eq!(s.clips.db.items.len(), 1);
        s.clip_action(Action::Delete, cx);
        assert!(s.clips.db.items.is_empty());
        assert!(s.tracks[1].path.exists());
    })
}

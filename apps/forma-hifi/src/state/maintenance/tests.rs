use super::*;
use forma_audio::decode::tests_support::write_wav;
use forma_library::{PlaylistStore, TrackKey as Key};
use gpui::TestAppContext;
use std::fs;

fn scan(
    root: &Path,
    previous: Option<CatalogIndex>,
) -> (Vec<Track>, Option<CatalogIndex>, ScanReport) {
    CatalogIndex::scan_with_report(&[root.to_owned()], previous, || false).unwrap()
}

#[test]
fn cached_audio_still_picks_up_changed_cue_sheets_and_overlapping_roots() {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Red");
    fs::create_dir_all(&album).unwrap();
    let wav = album.join("disc.wav");
    write_wav(&wav, 44100, 5.);
    let sheet = |sec: u8| {
        fs::write(album.join("album.cue"),format!("FILE \"disc.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"First\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Second\"\n    INDEX 01 00:0{sec}:00\n")).unwrap()
    };
    sheet(2);
    let (tracks, index, first) = scan(dir.path(), None);
    assert_eq!(tracks.len(), 2);
    assert_eq!(first.read, 1);
    sheet(3);
    let (tracks, index, next) =
        CatalogIndex::scan_with_report(&[dir.path().into(), album.clone()], index, || false)
            .unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[1].cue_start, Some(3.));
    assert_eq!((next.read, next.reused), (0, 1));
    fs::rename(&wav, dir.path().join("the-disc.wav")).unwrap();
    let (tracks, _, report) = scan(dir.path(), index);
    assert_eq!(report.missing.len(), 1);
    assert_eq!(report.missing[0].cues_ms, vec![0, 3000]);
    assert!(validate_pair(&report.missing[0], &[&tracks[0]]).is_err());
}

#[gpui::test]
fn moved_recording_survives_another_scan_and_relinks_favorites_history_and_queue(
    cx: &mut TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("recordings");
    let profile = tmp.path().join("data");
    fs::create_dir_all(&root).unwrap();
    let old = root.join("A - Test Artist - First.wav");
    let new = root.join("B - Test Artist - First.wav");
    write_wav(&old, 48000, 4.);
    let (original, index, first) = scan(&root, None);
    assert_eq!((first.read, first.reused), (1, 0));
    let (_, unchanged, reuse) = scan(
        &root,
        Some(
            serde_json::from_slice(&serde_json::to_vec(index.as_ref().unwrap()).unwrap()).unwrap(),
        ),
    );
    assert_eq!((reuse.read, reuse.reused), (0, 1));
    assert!(unchanged.is_none());
    let app = cx.new(|cx| AppState::new(cx, root.clone()));
    app.update(cx, |s,cx|{
        s.scan_rx=None;
        s.maintenance=Maintenance::load(Some(profile.clone()));
        s.tracks=original;
        s.selected=Some(0);
        s.index_listening_catalog();
        let mut snap=s.engine.snapshot();
        snap.track=old.clone();
        snap.first_output_at=Some(Instant::now());
        s.record_output(&snap,cx);
        let key=Key::from_track(&s.tracks[0]);
        let id=s.playlist_store.create_playlist("保留");
        s.playlist_store.add_track(&id,key.clone());
        s.playlist_store.toggle_favorite(key);
        s.queue_track(QueueTrack::Local(old.clone(),None),QueuePlacement::Next,cx);
        s.last_checkpoint=Some(LastSession::Local(old.clone(),1.25,None));
        fs::rename(&old,&new).unwrap();
        let (tracks,index,second)=scan(&root,index);
        s.selected=None;
        s.tracks=tracks;
        s.index_listening_catalog();
        s.maintenance.update(second,&s.tracks);
        assert_eq!(s.maintenance.missing.len(),1);
        let (_,_,third)=scan(&root,index);
        s.maintenance=Maintenance::load(Some(profile.clone()));
        s.maintenance.update(third,&s.tracks);
        assert_eq!(s.maintenance.missing[0].path,old);
        let before=fs::read(&new).unwrap();
        s.repair_file(&old,&new).unwrap();
        let store=PlaylistStore::load(&profile.join("playlists.json"));
        assert!(store.is_favorite(&Key::new(&new,None)));
        assert!(store.playlists[0].tracks[0].matches_track(&s.tracks[0]));
        assert!(matches!(&s.manual_queue.front().unwrap().track,QueueTrack::Local(path,None) if path==&new));
        assert!(matches!(&s.last_checkpoint,Some(LastSession::Local(path,position,None)) if path==&new && *position==1.25));
        assert_eq!(s.listening_stats()[0].count,1);
        assert!(Maintenance::load(Some(profile.clone())).missing.is_empty());
        assert_eq!(fs::read(&new).unwrap(),before);
        assert!(!old.exists());
    });
}

#[test]
fn ambiguity_does_not_choose_between_versions_and_a_returning_drive_clears_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let old = tmp.path().join("song.wav");
    write_wav(&old, 44100, 2.);
    let (initial, index, _) = scan(tmp.path(), None);
    fs::create_dir_all(tmp.path().join("edition")).unwrap();
    fs::rename(&old, tmp.path().join("edition/song.wav")).unwrap();
    let (mut tracks, _, report) = scan(tmp.path(), index);
    let item = &report.missing[0];
    assert_eq!(suggest(item, &tracks), Some(tracks[0].path.clone()));
    let mut another = tracks[0].clone();
    another.path = tmp.path().join("alternate/song.wav");
    tracks.push(another);
    assert_eq!(suggest(item, &tracks), None);
    let mut ui = Maintenance::default();
    ui.update(report, &tracks);
    assert_eq!(ui.missing.len(), 1);
    ui.update(Default::default(), &initial);
    assert!(ui.missing.is_empty());
}

use super::*;
use crate::hub::native_preview::demo_track;
use gpui::TestAppContext;
use std::{fs, path::Path};

fn library(s: &mut AppState, dir: &Path) {
    s.scan_rx = None;
    s.album_info.root = Some(dir.join("profile"));
    let mut t = demo_track();
    t.album = "暮色".into();
    t.album_artist = Some("星垂".into());
    t.online_album_id = None;
    t.genre = None;
    t.published = None;
    t.path = dir.join("song.wav");
    let mut other = t.clone();
    other.album_artist = Some("落霞".into());
    other.path = dir.join("other.wav");
    s.tracks = vec![t, other];
    s.refresh_local_metadata();
}

#[test]
fn untagged_collections_follow_the_performers_without_splitting_compilations() {
    let track = |artist: &str, dir: &str| {
        let mut t = demo_track();
        t.artist = artist.to_string();
        t.album = "Best of".into();
        t.path = Path::new(dir).join(format!("{artist}.flac"));
        t
    };
    let albums = hub::album_groups(&[
        track("A", "mix"),
        track("B", "mix"),
        track("A", "a"),
        track("C", "c"),
    ]);
    assert_eq!(albums.len(), 3);
    assert_eq!(albums[0].indices, [0, 1]);
    assert_ne!(albums[0].info_key, albums[1].info_key);
    assert_ne!(albums[1].info_key, albums[2].info_key);
    let moved = hub::album_groups(&[track("B", "new"), track("A", "new")]);
    assert_eq!(albums[0].info_key, moved[0].info_key);
}

#[test]
fn reject_invalid_fields_and_unsafe_image_names() {
    for year in ["201", "0", "-999", "199a", "10000"] {
        assert!(
            Data {
                year: year.into(),
                ..Data::default()
            }
            .validate()
            .is_err()
        );
    }
    for year in ["", "1963", "2024"] {
        assert!(
            Data {
                year: year.into(),
                ..Data::default()
            }
            .validate()
            .is_ok()
        );
    }
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("album-info-v1.json"),
        br#"{"a":{"art":"../unsafe"}}"#,
    )
    .unwrap();
    assert!(store::load(root.path()).is_err());
}

#[test]
fn suggestions_skip_disagreement_and_keep_source_intact() {
    let root = tempfile::tempdir().unwrap();
    let mut paths = Vec::new();
    let mut bytes = Vec::new();
    for (i, year) in [2020, 2022].into_iter().enumerate() {
        let path = root.path().join(format!("song-{i}.wav"));
        forma_audio::decode::tests_support::write_wav(&path, 44100, 0.5);
        forma_library::write_track_tags(
            &path,
            &forma_library::TrackTagPatch {
                year: Some(year),
                genre: Some("Ambient".into()),
                ..Default::default()
            },
        )
        .unwrap();
        bytes.push(fs::read(&path).unwrap());
        paths.push(path);
    }
    image::RgbImage::new(4, 6)
        .save(root.path().join("front.jpg"))
        .unwrap();
    let result = store::suggest(paths.clone(), true);
    assert!(result.ambiguous);
    assert_eq!(result.fields.year, "");
    assert_eq!(result.fields.genre, "Ambient");
    assert!(result.picture.is_some());
    for (path, before) in paths.iter().zip(bytes) {
        assert_eq!(fs::read(path).unwrap(), before);
    }
}

#[gpui::test]
fn save_art_and_metadata_move_reload_and_restore(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
    let image = root.path().join("art.png");
    image::RgbImage::new(20, 24).save(&image).unwrap();
    app.update(cx, |s, cx| {
        library(s, root.path());
        s.open_album_info(cx);
        s.filter_album_info("星垂", cx);
        let Some(Sheet::Browse { matches, .. }) = &s.album_info.sheet else {
            panic!()
        };
        assert_eq!(&**matches, &[0]);
        s.edit_album_info(0, cx);
        let e = s.album_info.editor_mut().unwrap();
        for (input, text) in e.fields.iter().zip(["1962", "Jazz", "Blue Note"]) {
            input.update(cx, |i, cx| i.set_value(text, cx));
        }
        e.replace_picture(Some(Picture::load(&image).unwrap()), cx);
        s.save_album_info(cx);
    });
    cx.run_until_parked();
    fs::remove_file(image).unwrap();
    app.update(cx, |s, cx| {
        assert!(!s.album_info_open());
        let rows = store::load(&root.path().join("profile")).unwrap();
        assert_eq!(rows.len(), 1);
        s.album_info.rows = Arc::new(rows);
        s.tracks[0].path = root.path().join("moved.wav");
        assert_eq!(s.effective_genre(0), Some("Jazz"));
        assert_eq!(s.effective_genre(1), None);
        assert!(s.tracks[0].genre.is_none());
        let mut parts = Vec::new();
        s.append_album_info(&s.album_shelf[0], &mut parts);
        assert_eq!(parts, ["1962", "Jazz", "Blue Note"]);
        let path = s.album_art_override(0).unwrap();
        assert!(forma_library::file_cover_rgba(&path, 256).is_some());
        s.edit_album_info(0, cx);
        s.reset_album_info(cx);
        s.save_album_info(cx);
    });
    cx.run_until_parked();
    app.update(cx, |s, _| {
        assert!(s.album_info.rows.is_empty());
        assert!(s.album_art_override(0).is_none());
        assert!(s.effective_genre(0).is_none());
    });
}

#[gpui::test]
fn cancelled_edit_does_not_accept_late_suggestions(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
    app.update(cx, |s, cx| {
        library(s, root.path());
        s.edit_album_info(0, cx);
        s.read_album_info(cx);
        s.close_album_info(cx);
        s.edit_album_info(1, cx);
        assert!(!s.album_info.editor().unwrap().busy);
    });
    cx.run_until_parked();
    app.update(cx, |s, cx| {
        let e = s.album_info.editor().unwrap();
        assert_eq!(e.status, "仅保存到 Forma，不修改音频文件");
        assert_eq!(e.read(cx), Data::default());
        assert!(!root.path().join("profile").exists());
    });
}

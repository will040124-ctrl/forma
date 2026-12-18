use super::*;
use forma_audio::decode::tests_support::write_wav;
use std::fs;

fn key(path: &str, cue_us: Option<u64>) -> Key {
    Key {
        path: path.into(),
        cue_us,
    }
}

#[test]
fn merge_split_and_relink_preserve_distinct_cue_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("versions.json");
    let a = key("original.flac", None);
    let b = key("disc.flac", Some(0));
    let c = key("disc.flac", Some(123_000_000));
    let mut book = Book::default();
    let ab = [a.clone(), b.clone()];
    let bc = [b.clone(), c.clone()];
    assert_eq!(book.relation(&ab), Relation::Unknown);
    book.classify(&ab, Relation::Same);
    book.prefer(&b);
    book.set_offset(&ab, -140);
    book.classify(&bc, Relation::Different);
    assert_eq!(book.suggested(&a), Some(&b));
    assert_eq!(book.suggested(&c), None);
    assert_eq!(book.offset(&[b.clone(), a.clone()]), 140);
    book.save(&path).unwrap();
    let mut book = Book::read(&path).unwrap();
    assert_eq!(book.relation(&bc), Relation::Different);
    book.classify(&bc, Relation::Same);
    assert_eq!(book.suggested(&c), Some(&b));
    book.classify(&bc, Relation::Different);
    assert_eq!(book.suggested(&c), None);
    assert_eq!(book.relation(&ab), Relation::Same);
    assert!(book.relink(Path::new("disc.flac"), Path::new("moved.flac")));
    let b2 = key("moved.flac", Some(0));
    let c2 = key("moved.flac", Some(123_000_000));
    assert_eq!(book.suggested(&a), Some(&b2));
    assert_eq!(book.offset(&[a, b2.clone()]), -140);
    assert_eq!(book.relation(&[b2, c2]), Relation::Different);
}

#[test]
fn comparison_clamps_both_ends_preserving_signed_offset() {
    let w = WindowPair::new([20., 18.], 100., 1000, 5.).unwrap();
    assert_eq!(
        w,
        WindowPair {
            begins: [12., 13.],
            duration: 5.
        }
    );
    let w = WindowPair::new([4., 18.], 0., -500, 5.).unwrap();
    assert_eq!(
        w,
        WindowPair {
            begins: [0.5, 0.],
            duration: 3.5
        }
    );
    assert!(WindowPair::new([0., 18.], 0., 0, 5.).is_none());
    assert!(WindowPair::new([30., 0.5], 0., 500, 5.).is_none());
    assert!(WindowPair::new([30., f64::NAN], 0., 500, 5.).is_none());
}

#[test]
fn matching_measures_the_chosen_cue_interval_without_modifying_samples() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("disc.wav");
    write_wav(&path, 44100, 3.);
    let mut original = fs::read(&path).unwrap();
    for sample in original[44 + 44100 * 4..].chunks_exact_mut(2) {
        let value = i16::from_le_bytes([sample[0], sample[1]]) / 2;
        sample.copy_from_slice(&value.to_le_bytes());
    }
    fs::write(&path, &original).unwrap();
    let keys = [
        Key {
            path: path.clone(),
            cue_us: None,
        },
        Key {
            path: path.clone(),
            cue_us: Some(1_000_000),
        },
    ];
    let pair = WindowPair::new([1., 1.], 0., 0, 1.).unwrap();
    let levels = measurement::measure(keys.clone(), pair, &AtomicBool::new(false)).unwrap();
    assert!((levels.db[0] + 6.02).abs() < 0.1, "{levels:?}");
    assert_eq!(levels.db[1], 0.);
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(measurement::measure(keys, pair, &AtomicBool::new(true)).is_err());
    assert!(Levels::from_lufs([-80., -9.]).is_err());
}

#[cfg(windows)]
#[gpui::test]
fn comparison_ui_switches_only_requested_tracks_and_releases_the_loop(
    cx: &mut gpui::TestAppContext,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = cx.new(|cx| AppState::new(cx, tmp.path().to_owned()));
    app.update(cx, |s, cx| {
        s.scan_rx = None;
        s.engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
        s.vw = 1180.;
        s.vh = 650.;
        s.tracks = (0..3)
            .map(|i| {
                let mut track = crate::hub::native_preview::demo_track();
                track.path = tmp.path().join(format!("version-{i}.wav"));
                track.duration = 2.;
                write_wav(&track.path, 44100, 2.);
                track
            })
            .collect();
        s.refresh_local_metadata();
        s.open_versions(cx);
        assert_eq!(s.version_indices(), Some([0, 1]));
        let _ = s.render_versions(cx);
        s.choose_side(1, 2, cx);
        let keys = s.versions.pair().unwrap();
        assert_eq!(s.preferred_version(0), 0);
        s.versions.book.classify(&keys, Relation::Same);
        s.versions.book.prefer(&keys[1]);
        assert_eq!(s.preferred_version(0), 2);
        s.adjust_comparison(Adjustment::Offset(Some(100)), cx);
        let w = s.version_window().unwrap();
        assert_eq!(w.begins, [0., 0.1]);
        s.versions.levels = Some(Levels::from_lufs([-9., -14.]).unwrap());
        s.audition_side(0, cx);
        assert_eq!(s.selected, Some(0));
        assert_eq!(s.listening.a, Some(0.));
        s.audition_side(1, cx);
        assert_eq!(s.selected, Some(2));
        assert_eq!(s.listening.a, Some(0.1));
        assert_eq!(s.listening.b, Some(2.));
        s.vw = 410.;
        s.vh = 320.;
        s.versions.group = None;
        let _ = s.render_versions(cx);
        s.close_versions(cx);
        assert!(!s.versions_open());
        assert!(!s.listening.blocks_next());
        assert!(s.versions.levels.is_none());
        s.play_index(0, cx);
        assert_eq!(s.selected, Some(2));
        s.versions.book.classify(&keys, Relation::Different);
        assert_eq!(s.preferred_version(0), 0);
    });
}

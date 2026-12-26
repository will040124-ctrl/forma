use super::*;
use crate::catalog::fixture;
use forma_audio::decode::tests_support::write_wav;

fn sample(id: &str) -> OnlineSong {
    fixture("netease", id, "夜曲", "甲", 2.)
}

fn store(root: &Path, id: &str, path: &Path) -> Result<Completion, String> {
    stage_single(
        root,
        &sample(id),
        path,
        Quality::High,
        None,
        Some("[00:00.00]第一行"),
    )?
    .publish()
}

#[test]
fn download_single_does_not_adopt_or_overwrite_a_colliding_file() {
    let d = tempfile::tempdir().unwrap();
    let source = d.path().join("input.wav");
    write_wav(&source, 44100, 2.);
    let dir = download_root(d.path(), "netease", "单曲");
    fs::create_dir_all(&dir).unwrap();
    let user = dir.join("甲 - 夜曲.wav");
    fs::write(&user, b"user data").unwrap();
    fs::write(user.with_extension("lrc"), "user lyrics").unwrap();
    assert_eq!(store(d.path(), "1", &source).unwrap().count, 1);
    store(d.path(), "1", &source).unwrap();
    store(d.path(), "2", &source).unwrap();
    assert_eq!(fs::read(&user).unwrap(), b"user data");
    assert_eq!(
        fs::read_to_string(user.with_extension("lrc")).unwrap(),
        "user lyrics"
    );
    let tracks = forma_library::scan_catalog(&dir);
    let index = crate::offline::Index::build(&tracks);
    assert_eq!(index.items.len(), 2);
    for id in ["1", "2"] {
        let item = index
            .lookup(&sample(id))
            .expect("need exact per-version receipt");
        let path = &tracks[item.index].path;
        assert_ne!(*path, user);
        assert_eq!(
            fs::read_to_string(path.with_extension("lrc")).unwrap(),
            "[00:00.00]第一行"
        );
        assert_eq!(item.quality, Some(Quality::High));
    }
    assert_ne!(
        index.lookup(&sample("1")).unwrap().index,
        index.lookup(&sample("2")).unwrap().index
    );
}

#[test]
fn download_single_rejects_a_preview_and_corrupt_audio_without_publishing() {
    let d = tempfile::tempdir().unwrap();
    for file in ["net-preview.wav", "unplayable.wav", "format.bin"] {
        let source = d.path().join(file);
        if file == "unplayable.wav" {
            fs::write(&source, b"invalid").unwrap();
        } else {
            write_wav(&source, 44100, 2.);
        }
        assert!(store(d.path(), "7", &source).is_err());
    }
    let dir = download_root(d.path(), "netease", "单曲");
    assert!(!dir.exists() || fs::read_dir(&dir).unwrap().next().is_none());
}

#[test]
fn download_single_aborted_before_publication_leaves_no_catalog_entry() {
    let d = tempfile::tempdir().unwrap();
    let source = d.path().join("song.wav");
    write_wav(&source, 44100, 2.);
    let dir = download_root(d.path(), "netease", "单曲");
    let staging = stage_single(d.path(), &sample("8"), &source, Quality::High, None, None).unwrap();
    assert!(forma_library::scan_catalog(&dir).is_empty());
    drop(staging);
    assert!(fs::read_dir(&dir).unwrap().next().is_none());
}

#[test]
fn download_single_loses_its_identity_when_replaced_with_a_different_recording() {
    let d = tempfile::tempdir().unwrap();
    let source = d.path().join("audio.wav");
    write_wav(&source, 44100, 2.);
    store(d.path(), "9", &source).unwrap();
    let dir = download_root(d.path(), "netease", "单曲");
    let before = forma_library::scan_catalog(&dir);
    assert!(
        crate::offline::Index::build(&before)
            .lookup(&sample("9"))
            .is_some()
    );
    write_wav(&before[0].path, 44100, 3.);
    let after = forma_library::scan_catalog(&dir);
    let index = crate::offline::Index::build(&after);
    assert!(index.lookup(&sample("9")).is_none());
    assert_eq!(index.items.len(), 1);
}

#[test]
fn download_album_recognizes_partial_manifests_and_refuses_unknown_releases() {
    let tmp = tempfile::tempdir().unwrap();
    let album = tmp.path().join("33");
    fs::create_dir_all(&album).unwrap();
    let path = album.join("001.wav");
    write_wav(&path, 44100, 2.);
    let manifest = album.join("forma-album.json");
    let json = serde_json::json!({"id":"33","name":"电影","artist":"甲","published":null,
        "tracks":[{"file":"001.wav","id":"1","title":"序","artist":"甲"}]});
    fs::write(&manifest, json.to_string()).unwrap();
    let tracks = vec![sample("1"), sample("2")];
    let existing = read_existing(&album, "33", &tracks).unwrap();
    assert!(existing.contains_key("1"));
    assert!(!existing.contains_key("2"));
    assert!(read_existing(&album, "44", &tracks).is_err());
    assert!(read_existing(&album, "33", &tracks[1..]).is_err());
    let mut malformed = json;
    malformed["tracks"][0]["file"] = serde_json::json!("../outside.wav");
    fs::write(&manifest, malformed.to_string()).unwrap();
    assert!(read_existing(&album, "33", &tracks).is_err());
    assert!(path.is_file());
}

#[test]
fn download_reports_actual_bytes_and_sanitizes_cache_errors() {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let file = tempfile::NamedTempFile::new().unwrap();
            fs::write(file.path(), b"test").unwrap();
            let data = folia_core::Download::new(file.reopen().unwrap(), Some(4));
            data.publish(2);
            let input = AudioInput {
                path: file.path().into(),
                download: Some(data.clone()),
            };
            let mut points = Vec::new();
            wait_for_audio(&input, |n, total| {
                points.push((n, total));
                if n == 2 {
                    data.publish(4);
                    data.finish(Ok(()));
                }
            })
            .await
            .unwrap();
            assert_eq!(points, vec![(2, Some(4)), (4, Some(4))]);
            let bad = folia_core::Download::new(file.reopen().unwrap(), None);
            bad.finish(Err("URL https://example.invalid?token=secret".into()));
            let input = AudioInput {
                path: file.path().into(),
                download: Some(bad),
            };
            let error = wait_for_audio(&input, |_, _| {}).await.unwrap_err();
            assert!(!error.contains("secret") && !error.is_empty());
        });
}

#[test]
fn download_single_concurrent_destination_change_does_not_leave_new_sidecars() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source.wav");
    write_wav(&source, 44100, 2.);
    let pending = stage_single(
        temp.path(),
        &sample("22"),
        &source,
        Quality::High,
        None,
        Some("lyrics"),
    )
    .unwrap();
    let file = download_root(temp.path(), "netease", "单曲").join("甲 - 夜曲.wav");
    fs::write(&file, b"original").unwrap();
    assert!(pending.publish().is_err());
    assert_eq!(fs::read(&file).unwrap(), b"original");
    assert!(!receipt_path(&file).exists());
    assert!(!file.with_extension("lrc").exists());
}

#[test]
fn download_album_retries_extend_existing_tracks_and_honor_external_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let album = tmp.path().join("33");
    let first = staging(tmp.path()).unwrap();
    write_wav(&first.path().join("one.wav"), 44100, 2.);
    let mut manifest = AlbumManifest {
        id: "33".into(),
        name: "蔚蓝".into(),
        artist: "甲".into(),
        published: None,
        tracks: vec![AlbumEntry {
            id: "1".into(),
            file: "one.wav".into(),
            title: "序".into(),
            artist: "甲".into(),
        }],
    };
    publish_album(&album, first, None, &manifest).unwrap();
    let baseline = manifest_bytes(&album).unwrap();
    let first_bytes = fs::read(album.join("one.wav")).unwrap();
    fs::write(album.join("notes.txt"), "user").unwrap();
    manifest.tracks.push(AlbumEntry {
        id: "2".into(),
        file: "two.wav".into(),
        title: "终".into(),
        artist: "乙".into(),
    });
    let second = staging(tmp.path()).unwrap();
    write_wav(&second.path().join("two.wav"), 44100, 2.);
    publish_album(&album, second, Some(&baseline), &manifest).unwrap();
    assert_eq!(fs::read(album.join("one.wav")).unwrap(), first_bytes);
    assert_eq!(fs::read(album.join("notes.txt")).unwrap(), b"user");
    assert_eq!(
        read_existing(&album, "33", &[sample("1"), sample("2")])
            .unwrap()
            .len(),
        2
    );
    let next = staging(tmp.path()).unwrap();
    write_wav(&next.path().join("other.wav"), 44100, 2.);
    assert!(publish_album(&album, next, Some(&baseline), &manifest).is_err());
    assert!(!album.join("other.wav").exists());
}

#[test]
fn download_cached_audio_uses_the_real_worker_and_cancellation_ticket() {
    use crate::downloads::{Action, Manager, Notice, Spec, Target};
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path().join("library");
            let cache = temp.path().join("cache");
            fs::create_dir_all(cache.join("audio")).unwrap();
            let omni = Arc::new(Omni::new(cache.clone(), "forma-offline-test".into()).unwrap());
            // A mid without a numeric song id short circuits the QQ lyric resolver
            // before network I/O. Only a synthetic local cache entry is consumed.
            let song = fixture("qq", "offlineqa", "夜曲", "甲", 2.);
            let quality = omni.resolve_audio_quality("qq", Quality::High);
            let from = cache
                .join("audio")
                .join(format!("qq-offlineqa-{}.wav", quality.id()));
            write_wav(&from, 44100, 2.);
            let (tx, rx) = mpsc::channel();
            let mut queue = Manager::default();
            queue
                .add(vec![Spec {
                    target: Target::Single(song.clone()),
                    root: dir.clone(),
                    quality,
                }])
                .unwrap();
            let first = queue.start().unwrap();
            let id = queue.active.first().unwrap().id;
            queue.control(id, Action::Pause).unwrap();
            run(omni.clone(), first, tx.clone()).await;
            let Evt::Download(Notice::Finished(n, result)) = rx.try_recv().unwrap() else {
                panic!()
            };
            assert!(result.is_err());
            queue.finish(n, result).unwrap();
            assert!(!dir.exists());
            queue.control(id, Action::Resume).unwrap();
            let again = queue.start().unwrap();
            run(omni, again, tx).await;
            let mut bytes = 0;
            let mut count = 0;
            for event in rx.try_iter() {
                match event {
                    Evt::Download(Notice::Progress(run, p)) => {
                        bytes = bytes.max(p.received);
                        assert!(queue.update(run, p));
                    }
                    Evt::Download(Notice::Finished(n, done)) => {
                        let completion = done.unwrap();
                        assert_eq!(completion.quality, Some(quality));
                        count += completion.count;
                        assert!(queue.finish(n, Ok(completion)).unwrap());
                    }
                    _ => panic!(),
                }
            }
            assert_eq!(count, 1);
            assert_eq!(bytes, from.metadata().unwrap().len());
            let tracks = forma_library::scan_catalog(&dir);
            assert_eq!(tracks.len(), 1);
            assert!(
                crate::offline::Index::build(&tracks)
                    .lookup(&song)
                    .is_some()
            );
        });
}

#[test]
fn download_new_album_checks_receipts_and_old_manifests_remain_playable() {
    let tmp = tempfile::tempdir().unwrap();
    let root = download_root(tmp.path(), "qq", "专辑");
    let dest = root.join("33");
    fs::create_dir_all(&dest).unwrap();
    let path = dest.join("song.wav");
    write_wav(&path, 44100, 2.);
    let s = fixture("qq", "123", "夜曲", "甲", 2.);
    let json = serde_json::json!({"id":"qq:33","name":"海","artist":"甲","published":null,
        "tracks":[{"file":"song.wav","id":"123","title":"夜曲","artist":"甲"}]});
    fs::write(dest.join(MANIFEST), json.to_string()).unwrap();
    let index = || crate::offline::Index::build(&forma_library::scan_catalog(tmp.path()));
    assert!(index().lookup(&s).is_some());
    write_receipt(&path, "qq", "123", Quality::Lossless).unwrap();
    assert_eq!(index().lookup(&s).unwrap().quality, Some(Quality::Lossless));
    write_wav(&path, 48000, 2.);
    assert!(index().lookup(&s).is_none());
    assert!(read_existing(&dest, "qq:33", &[s]).is_err());
}

#[test]
fn download_checkpoint_cannot_import_unpublished_bytes_or_a_seek_hole() {
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), b"ABCD....IJKL").unwrap();
    let data = folia_core::Download::new(file.reopen().unwrap(), Some(12));
    data.publish(4);
    data.publish_range(8, 12);
    let mut out = [0; 12];
    assert_eq!(data.read_prefix_at(1, &mut out).unwrap(), 3);
    assert_eq!(&out[..3], b"BCD");
    assert_eq!(data.read_prefix_at(8, &mut out).unwrap(), 0);
    data.finish(Err("early end".into()));
    assert_eq!(data.read_prefix_at(0, &mut out).unwrap(), 4);
    assert_eq!(&out[..4], b"ABCD");
    assert!(data.reader(Default::default()).read(&mut out).is_err());
}

#[test]
fn download_nested_templates_disable_sidecars_and_tags_and_are_indexed() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("audio.wav");
    write_wav(&source, 44100, 2.);
    let mut song = sample("7");
    song.artist = "CON".to_owned();
    song.album = "../NUL".to_owned();
    let output = Output {
        template: None,
        naming: Naming::TitleArtist,
        folder: Folder::ArtistAlbum,
        cover: false,
        lyrics: false,
        tags: false,
    };
    stage_single_with(
        tmp.path(),
        &song,
        &source,
        Quality::High,
        Some(b"bad image"),
        Some("lyrics"),
        output,
    )
    .unwrap()
    .publish()
    .unwrap();
    let root = download_root(tmp.path(), "netease", "单曲");
    let path = root.join("_CON").join("_NUL").join("夜曲 - CON.wav");
    assert_eq!(fs::read(&path).unwrap(), fs::read(&source).unwrap());
    assert!(!path.with_extension("lrc").exists());
    assert!(!path.with_extension("jpg").exists());
    let tracks = forma_library::scan_catalog(&root);
    let index = crate::offline::Index::build(&tracks);
    let item = index.lookup(&song).unwrap();
    assert!(!index.duplicate(item));
    store(tmp.path(), "7", &source).unwrap();
    let tracks = forma_library::scan_catalog(&root);
    let index = crate::offline::Index::build(&tracks);
    assert_eq!(index.items.len(), 2);
    assert!(index.items.iter().all(|item| index.duplicate(item)));
}

#[test]
fn download_metadata_off_preserves_original_audio_and_saves_external_cover() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("audio.wav");
    write_wav(&source, 44100, 2.);
    let mut cover = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(16, 16)
        .write_to(&mut cover, image::ImageFormat::Png)
        .unwrap();
    let output = Output {
        tags: false,
        ..Default::default()
    };
    stage_single_with(
        tmp.path(),
        &sample("33"),
        &source,
        Quality::High,
        Some(cover.get_ref()),
        Some("lyrics"),
        output,
    )
    .unwrap()
    .publish()
    .unwrap();
    let path = download_root(tmp.path(), "netease", "单曲").join("甲 - 夜曲.wav");
    assert_eq!(fs::read(&path).unwrap(), fs::read(&source).unwrap());
    assert_eq!(
        fs::read_to_string(path.with_extension("lrc")).unwrap(),
        "lyrics"
    );
    assert!(image::open(path.with_extension("jpg")).is_ok());
}

#[test]
fn download_custom_template_sanitizes_metadata_and_cannot_escape_the_library() {
    let root = tempfile::tempdir().unwrap();
    let mut song = sample("3");
    song.artist = "猫/{album}".into();
    song.album = "..".into();
    let custom = |template: &str| Output {
        template: Some(template.into()),
        ..Default::default()
    };
    for bad in [
        "../{title}",
        "/{id}",
        "x//{title}",
        "a/b/c/{id}",
        "D:/{id}",
        "{title}/{who}",
        "x/{artist}",
        "{title}{bad}",
        "x/{title}}",
        "x/{title}\\..",
        "  /{id}",
    ] {
        assert!(
            output_dir(root.path(), &song, &custom(bad)).is_err(),
            "{bad}"
        );
    }
    let output = custom("{album}/{artist}/{title} [{source}-{id}]");
    let dir = output_dir(root.path(), &song, &output).unwrap();
    assert_eq!(
        dir,
        download_root(root.path(), "netease", "单曲")
            .join("未知")
            .join("猫_{album}")
    );
    assert_eq!(file_stem(&song, &output), "夜曲 [netease-3]");
}

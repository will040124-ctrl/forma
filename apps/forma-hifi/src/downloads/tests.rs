use super::*;
use crate::catalog::fixture;

fn spec(root: &Path, id: &str) -> Spec {
    let mut song = fixture("netease", id, "微光", "木星", 2.);
    song.cover_url = Some("https://example.invalid/private?token=test-secret".into());
    Spec {
        root: root.into(),
        target: Target::Single(song),
        quality: Quality::Lossless,
    }
}

#[test]
fn downloads_fifo_deduplicates_and_ignores_stale_completions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Manager::default();
    let single = spec(tmp.path(), "1");
    let another = spec(tmp.path(), "2");
    assert_eq!(
        m.add(vec![single.clone(), single.clone(), another])
            .unwrap(),
        2
    );
    let first = m.start().unwrap();
    assert_eq!(first.spec.target.id(), "1");
    assert!(m.start().is_none());
    assert_eq!(m.add(vec![single]).unwrap(), 0);
    assert!(m.finish(first.run, Err("请求超时".into())).unwrap());
    let second = m.start().unwrap();
    assert_eq!(second.spec.target.id(), "2");
    assert!(!m.finish(first.run, Err("迟到".into())).unwrap());
    assert_eq!(m.active.first().unwrap().run, second.run);
    assert!(matches!(&m.tasks[0].phase,Phase::Failed(reason) if reason=="请求超时"));
}

#[test]
fn downloads_pause_waits_for_ack_and_retry_has_a_new_run() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Manager::default();
    m.add(vec![spec(tmp.path(), "5"), spec(tmp.path(), "6")])
        .unwrap();
    let first = m.start().unwrap();
    let id = m.tasks[0].id;
    m.control(id, Action::Pause).unwrap();
    assert_eq!(*first.stop.borrow(), Some(Action::Pause));
    assert!(m.start().is_none());
    m.control(m.tasks[1].id, Action::Cancel).unwrap();
    m.finish(first.run, Err("网络中断".into())).unwrap();
    assert!(matches!(m.tasks[0].phase, Phase::Paused));
    assert!(matches!(m.tasks[1].phase, Phase::Cancelled));
    assert!(m.start().is_none());
    m.control(id, Action::Resume).unwrap();
    let again = m.start().unwrap();
    assert_ne!(first.run, again.run);
    assert!(!m.update(first.run, Progress::default()));
    m.control(id, Action::Cancel).unwrap();
    let ok = Completion {
        count: 1,
        bytes: 100,
        ..Default::default()
    };
    m.finish(again.run, Ok(ok)).unwrap();
    assert!(
        matches!(m.tasks[0].phase, Phase::Done(_)),
        "atomic publish already won the race"
    );
    m.batch(Batch::Clear, |_| true).unwrap();
    assert!(m.tasks.is_empty());
}

#[test]
fn downloads_restart_pauses_the_queue_and_persists_no_signed_artwork() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("downloads.json");
    let open = || Manager::open(Some(file.clone()));
    let mut m = open();
    m.add(vec![spec(tmp.path(), "7"), spec(tmp.path(), "8")])
        .unwrap();
    let _work = m.start().unwrap();
    m.set_prefer_local(false).unwrap();
    let data = std::fs::read_to_string(&file).unwrap();
    assert!(!data.contains("secret") && !data.contains("https://"));
    let mut m = open();
    assert_eq!(m.tasks.len(), 2);
    assert!(m.tasks.iter().all(|j| matches!(j.phase, Phase::Paused)));
    assert!(!m.prefer_local);
    assert!(m.start().is_none());
    m.batch(Batch::Resume, |_| true).unwrap();
    assert_eq!(m.start().unwrap().spec.target.id(), "7");
}

#[test]
fn downloads_never_overwrite_an_unreadable_history_or_dispatch_an_unsaved_job() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("downloads.json");
    for original in ["{", r#"{"version":2,"tasks":[],"prefer_local":true}"#] {
        std::fs::write(&path, original).unwrap();
        let mut m = Manager::open(Some(path.clone()));
        assert!(m.add(vec![spec(tmp.path(), "11")]).is_err());
        assert!(m.start().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    }
    let parent = tmp.path().join("blocked");
    let mut m = Manager::open(Some(parent.join("data.json")));
    std::fs::write(parent, "file").unwrap();
    assert!(m.add(vec![spec(tmp.path(), "9")]).is_err());
    assert!(m.start().is_none());
    assert!(m.tasks.is_empty());
}

#[test]
fn downloads_parallel_refills_out_of_order_and_pauses_only_matching_workers() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Manager::default();
    m.configure(Options {
        parallel: 2,
        ..Default::default()
    })
    .unwrap();
    m.add(
        (1..=5)
            .map(|id| spec(tmp.path(), &id.to_string()))
            .collect(),
    )
    .unwrap();
    let first = m.start().unwrap();
    let second = m.start().unwrap();
    assert!(m.start().is_none());
    m.reorder(5, 3).unwrap();
    assert_eq!(
        m.tasks.iter().map(|t| t.id).collect::<Vec<_>>(),
        [1, 2, 5, 3, 4]
    );
    m.reorder(2, 4).unwrap();
    assert_eq!(m.tasks[1].id, 2);
    m.finish(second.run, Err("timeout".into())).unwrap();
    let third = m.start().unwrap();
    assert_eq!(third.spec.target.id(), "5");
    assert!(!m.update(second.run, Progress::default()));
    assert!(m.update(
        first.run,
        Progress {
            received: 80,
            ..Default::default()
        }
    ));
    assert_eq!(m.running(5).unwrap().progress.received, 0);
    m.pause_matching(|spec| spec.target.id() != "1").unwrap();
    assert_eq!(*first.stop.borrow(), None);
    assert_eq!(*third.stop.borrow(), Some(Action::Pause));
    m.finish(third.run, Err("paused".into())).unwrap();
    assert!(
        m.tasks[2..]
            .iter()
            .all(|t| matches!(t.phase, Phase::Paused))
    );
    assert!(m.start().is_none());
    m.control(1, Action::Cancel).unwrap();
    assert_eq!(*first.stop.borrow(), Some(Action::Cancel));
}

#[test]
fn downloads_restart_preserves_order_and_output_snapshot_but_uses_live_speed() {
    let tmp = tempfile::tempdir().unwrap();
    let open = || Manager::open(Some(tmp.path().join("downloads-v1.json")));
    let mut m = open();
    m.add(vec![spec(tmp.path(), "1")]).unwrap();
    let options = Options {
        parallel: 3,
        kib: 512,
        output: Output {
            template: Some("{artist}/{title}".into()),
            naming: Naming::TitleArtist,
            folder: Folder::ArtistAlbum,
            lyrics: false,
            cover: false,
            tags: false,
        },
    };
    m.configure(options.clone()).unwrap();
    m.add(vec![spec(tmp.path(), "2")]).unwrap();
    m.reorder(2, 1).unwrap();
    assert!(
        m.configure(Options {
            parallel: 100,
            ..options.clone()
        })
        .is_err()
    );
    let mut m = open();
    assert_eq!(m.options, options);
    m.batch(Batch::Resume, |_| true).unwrap();
    let new = m.start().unwrap();
    assert_eq!(new.output, options.output);
    assert_eq!(new.spec.target.id(), "2");
    let old = m.start().unwrap();
    assert_eq!(old.output, Output::default());
    assert!(std::sync::Arc::ptr_eq(&new.rate, &old.rate));
    assert_eq!(new.spec.estimate(None), Some(250_000));
}

#[test]
fn downloads_check_all_albums_skips_queued_duplicates_singles_and_paused() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Manager::default();
    let album = |id: &str| Spec {
        target: Target::Album {
            provider: "netease".into(),
            id: id.into(),
            title: "电影".into(),
            artist: "甲".into(),
        },
        ..spec(tmp.path(), id)
    };
    m.add(vec![
        album("1"),
        album("2"),
        album("3"),
        spec(tmp.path(), "4"),
    ])
    .unwrap();
    for _ in 0..4 {
        let job = m.start().unwrap();
        m.finish(job.run, Ok(Completion::default())).unwrap();
    }
    m.add(vec![album("1"), album("3")]).unwrap();
    m.control(6, Action::Pause).unwrap();
    assert_eq!(m.batch(Batch::CheckAlbums, |_| true).unwrap(), 1);
    assert_eq!(m.batch(Batch::CheckAlbums, |_| true).unwrap(), 0);
    assert!(matches!(m.tasks[5].phase, Phase::Paused));
    assert_eq!(m.start().unwrap().spec.target.id(), "2");
}

#[test]
fn downloads_reads_preview_ledger_without_output_or_options() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("downloads-v1.json");
    let data = serde_json::json!({
        "version": 1, "prefer_local": false, "tasks":[
            {"id": 8, "spec":spec(tmp.path(), "3"), "phase":"Queued"}
        ]
    });
    std::fs::write(&file, serde_json::to_vec(&data).unwrap()).unwrap();
    let manager = Manager::open(Some(file));
    assert_eq!(manager.options, Options::default());
    assert_eq!(manager.tasks[0].output, Output::default());
    assert!(matches!(manager.tasks[0].phase, Phase::Paused));
}

#[test]
fn download_search_combines_fields_source_status_and_review() {
    let tmp = tempfile::tempdir().unwrap();
    let mut manager = Manager::default();
    let mut one = spec(tmp.path(), "81");
    if let Target::Single(song) = &mut one.target {
        song.album = "After Glow".into();
    }
    manager.add(vec![one, spec(tmp.path(), "82")]).unwrap();
    let work = manager.start().unwrap();
    assert_eq!(manager.status(&manager.tasks[0]), Status::Active);
    assert_eq!(manager.status(&manager.tasks[1]), Status::Queued);
    manager.scope.query = "木星 glow 81".into();
    manager.scope.status = Status::Active;
    assert!(manager.in_scope(&manager.tasks[0]));
    assert!(!manager.in_scope(&manager.tasks[1]));
    manager.scope.provider = Some("qq");
    assert!(!manager.in_scope(&manager.tasks[0]));
    manager.scope.provider = Some("netease");
    manager.view = View::Attention;
    assert!(!manager.in_scope(&manager.tasks[0]));
    manager.finish(work.run, Err("timeout".into())).unwrap();
    manager.scope.status = Status::Failed;
    assert!(manager.in_scope(&manager.tasks[0]));
    manager.view = View::Local;
    assert!(!manager.in_scope(&manager.tasks[0]));
}

#[test]
fn download_batch_pause_waits_for_ack_and_only_changes_selected_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let mut manager = Manager::default();
    manager
        .configure(Options {
            parallel: 2,
            ..Default::default()
        })
        .unwrap();
    manager
        .add((1..=4).map(|n| spec(tmp.path(), &n.to_string())).collect())
        .unwrap();
    let first = manager.start().unwrap();
    let second = manager.start().unwrap();
    assert_eq!(manager.batch(Batch::Pause, |t| t.id % 2 == 1).unwrap(), 2);
    assert_eq!(*first.stop.borrow(), Some(Action::Pause));
    assert_eq!(*second.stop.borrow(), None);
    assert_eq!(manager.batch(Batch::Pause, |t| t.id % 2 == 1).unwrap(), 0);
    assert_eq!(manager.status(&manager.tasks[0]), Status::Active);
    assert_eq!(manager.status(&manager.tasks[2]), Status::Paused);
    assert_eq!(manager.status(&manager.tasks[3]), Status::Queued);
    manager.finish(first.run, Err("paused".into())).unwrap();
    assert_eq!(manager.batch(Batch::Resume, |t| t.id == 3).unwrap(), 1);
    assert_eq!(manager.status(&manager.tasks[0]), Status::Paused);
    assert_eq!(manager.status(&manager.tasks[2]), Status::Queued);
}

#[test]
fn download_batch_retry_respects_newer_records_pending_work_and_preview_only_results() {
    let tmp = tempfile::tempdir().unwrap();
    let mut manager = Manager::default();
    manager
        .add((1..=6).map(|n| spec(tmp.path(), &n.to_string())).collect())
        .unwrap();
    for n in 1..=6 {
        let work = manager.start().unwrap();
        let result = match n {
            1 => Ok(Completion {
                previews: 1,
                ..Default::default()
            }),
            2 => Err("平台仅提供试听，已跳过".to_owned()),
            3 => Ok(Completion {
                failed: 1,
                ..Default::default()
            }),
            _ => Err("timeout".to_owned()),
        };
        manager.finish(work.run, result).unwrap();
    }
    manager
        .add(vec![
            spec(tmp.path(), "4"),
            spec(tmp.path(), "5"),
            spec(tmp.path(), "6"),
        ])
        .unwrap();
    let completed = manager.start().unwrap();
    manager
        .finish(completed.run, Ok(Completion::default()))
        .unwrap();
    manager.control(8, Action::Pause).unwrap();
    manager.control(9, Action::Cancel).unwrap();
    assert_eq!(manager.batch(Batch::Retry, |_| true).unwrap(), 1);
    assert_eq!(manager.start().unwrap().spec.target.id(), "3");
    assert_eq!(manager.batch(Batch::Clear, |task| task.id == 7).unwrap(), 1);
    assert!(!manager.tasks.iter().any(|task| task.id == 7));
    assert!(manager.tasks.iter().any(|task| task.id == 9));
    assert_eq!(manager.status(&manager.tasks[0]), Status::Partial);
    assert_eq!(manager.status(&manager.tasks[1]), Status::Failed);
}

#[test]
fn download_batch_rolls_back_queue_edits_when_the_ledger_cannot_be_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let mut manager = Manager::default();
    manager
        .add(vec![spec(tmp.path(), "1"), spec(tmp.path(), "2")])
        .unwrap();
    manager.batch(Batch::Pause, |_| true).unwrap();
    let blocked = tmp.path().join("not-a-directory");
    std::fs::write(&blocked, b"kept").unwrap();
    manager.path = Some(blocked.join("downloads.json"));
    assert!(manager.batch(Batch::Resume, |_| true).is_err());
    assert!(
        manager
            .tasks
            .iter()
            .all(|task| matches!(task.phase, Phase::Paused))
    );
    assert!(manager.start().is_none());
    assert_eq!(std::fs::read(blocked).unwrap(), b"kept");
}

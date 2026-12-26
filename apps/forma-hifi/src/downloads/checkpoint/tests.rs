//! Checkpoint records are derived UI state. A bad one must not poison the
//! task list, redirect cleanup, or claim progress for a different task.
use super::*;
use crate::catalog::fixture;
use crate::downloads::{Completion, Manager, Phase, Spec, Target};

fn task(root: &Path, album: bool) -> (Manager, Slot) {
    let path = root.join("downloads-v1.json");
    let mut queue = Manager::open(Some(path.clone()));
    let target = if album {
        Target::Album {
            provider: "qq".into(),
            id: "qa".into(),
            title: "月光".into(),
            artist: "Forma".into(),
        }
    } else {
        Target::Single(fixture("qq", "qa", "月光", "Forma", 20.))
    };
    queue
        .add(vec![Spec {
            root: root.join("music"),
            target,
            quality: Quality::Lossless,
        }])
        .unwrap();
    let slot = Slot::for_task(Some(&path), &queue.tasks[0]).unwrap();
    fs::create_dir_all(&slot.dir).unwrap();
    (queue, slot)
}

fn note(slot: &Slot, part: usize, parts: usize) {
    let r: Record = serde_json::from_value(serde_json::json!({
        "entity":{"key":vec![9u8;32],"tag":"\"v1\"","total":5000},
        "saved":{"bytes":1024,"total":5000,"part":part,"parts":parts,"quality":"high"},
        "sha256":vec![0u8;32]
    }))
    .unwrap();
    fs::write(slot.file("part"), vec![0u8; 1500]).unwrap();
    slot.commit(&r).unwrap();
}

#[test]
fn download_checkpoint_ignores_malformed_records_and_bounds_the_read() {
    let temp = tempfile::tempdir().unwrap();
    let (mut q, slot) = task(temp.path(), false);
    let id = q.tasks[0].id;
    let file = temp.path().join("downloads-v1.json");
    let reopened = || Manager::open(Some(file.clone()));
    note(&slot, 1, 1);
    let open = reopened();
    assert_eq!(
        open.tasks[0].saved.as_ref().unwrap().bytes,
        1024,
        "ignore an uncommitted tail"
    );
    assert!(!fs::read_to_string(&file).unwrap().contains("saved"));
    note(&slot, 3, 9);
    assert!(
        reopened().tasks[0].saved.is_none(),
        "a single cannot claim an album prefix"
    );
    note(&slot, 1, 1);
    fs::write(slot.file("part"), b"short").unwrap();
    assert!(slot.summary().is_none());
    note(&slot, 1, 1);
    let other = slot.dir.join("unrelated.flac");
    fs::write(&other, b"not a checkpoint").unwrap();
    let mut extra: serde_json::Value =
        serde_json::from_slice(&fs::read(slot.file("json")).unwrap()).unwrap();
    extra["path"] = serde_json::json!(other);
    fs::write(slot.file("json"), extra.to_string()).unwrap();
    assert!(slot.summary().is_none());
    fs::write(slot.file("json"), vec![b' '; MAX_RECORD as usize + 1]).unwrap();
    assert!(reopened().tasks[0].saved.is_none());
    q.control(id, Action::Cancel).unwrap();
    assert_eq!(fs::read(other).unwrap(), b"not a checkpoint");
    assert!(!slot.file("json").exists() && !slot.file("part").exists());
}

#[test]
fn download_checkpoint_survives_a_partial_album_until_an_actual_retry() {
    let temp = tempfile::tempdir().unwrap();
    let (mut q, slot) = task(temp.path(), true);
    let job = q.start().unwrap();
    note(&slot, 3, 4);
    q.finish(
        job.run,
        Ok(Completion {
            count: 3,
            failed: 1,
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(matches!(q.tasks[0].phase, Phase::Done(_)));
    q.batch(crate::downloads::Batch::Clear, |_| true).unwrap();
    let mut reopened = Manager::open(Some(temp.path().join("downloads-v1.json")));
    let stored = reopened.tasks[0]
        .saved
        .as_ref()
        .expect("failed album song should be resumable");
    assert_eq!((stored.part, stored.parts, stored.bytes), (3, 4, 1024));
    reopened
        .control(reopened.tasks[0].id, Action::Resume)
        .unwrap();
    let job = reopened.start().unwrap();
    reopened
        .finish(
            job.run,
            Ok(Completion {
                count: 4,
                ..Default::default()
            }),
        )
        .unwrap();
    assert!(reopened.tasks[0].saved.is_none());
    assert!(!slot.file("part").exists());
}

#[test]
fn download_checkpoint_survives_failed_ledger_writes_and_is_scoped_to_one_task() {
    let temp = tempfile::tempdir().unwrap();
    let (mut q, slot) = task(temp.path(), false);
    note(&slot, 1, 1);
    let mut other = q.tasks[0].clone();
    other.spec.root = temp.path().join("another-library");
    let other = Slot::for_task(q.path.as_deref(), &other).unwrap();
    assert!(other.summary().is_none());
    note(&other, 1, 1);
    let id = q.tasks[0].id;
    q.unreadable = true;
    assert!(q.control(id, Action::Cancel).is_err());
    assert!(slot.summary().is_some());
    q.unreadable = false;
    q.control(id, Action::Cancel).unwrap();
    assert!(slot.summary().is_none());
    assert!(other.summary().is_some());
    assert!(Slot::for_task(None, &q.tasks[0]).is_none());
}

#[test]
fn download_checkpoint_clear_only_for_the_song_that_finished() {
    let temp = tempfile::tempdir().unwrap();
    let (_q, slot) = task(temp.path(), true);
    note(&slot, 3, 4);
    assert!(slot.prefix(1, 4).is_none());
    assert!(slot.prefix(3, 5).is_none());
    assert_eq!(slot.prefix(3, 4).unwrap().0, Quality::High);
    let (_stop, control) = watch::channel(None);
    for part in [1, 3] {
        let (tx, rx) = mpsc::channel();
        tx.send(Update::Clear(part)).unwrap();
        drop(tx);
        record(slot.clone(), rx, control.clone());
        assert_eq!(slot.summary().is_some(), part == 1);
    }
}

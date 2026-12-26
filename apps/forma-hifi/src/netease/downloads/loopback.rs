//! Exercises the real progressive HTTP writer with one synthetic FLAC,
//! the local plugin runner, and an isolated profile. There is no public URL.
//! Test with FORMA_DOWNLOAD_FLAC pointing at a 150+ KiB lossless file.
mod resume;
use super::*;
use crate::catalog::fixture;
use crate::downloads::{Action, Manager, Notice, Phase, Spec, Target};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::{sleep, timeout};

const PREFIX: usize = 96 * 1024;

#[test]
#[ignore = "requires a local FLAC fixture, an ephemeral loopback port and a separate process"]
fn download_loopback_shares_playback_and_cleans_cancelled_partials() {
    let path = PathBuf::from(std::env::var_os("FORMA_DOWNLOAD_FLAC").unwrap());
    let sample = fs::read(&path).unwrap();
    let duration = forma_audio::probe(&path).unwrap().duration;
    assert!(duration > 1. && sample.len() > PREFIX);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            for share in [true, false] {
                timeout(
                    Duration::from_secs(15),
                    exercise(sample.clone(), duration, share),
                )
                .await
                .expect("loopback timed out");
            }
        });
}

async fn exercise(sample: Vec<u8>, duration: f64, share: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("music");
    let cache = tmp.path().join("cache");
    let profile = tmp.path().join("profile");
    let addr = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/tone.flac", addr.local_addr().unwrap());
    let (resume, go) = tokio::sync::oneshot::channel();
    let len = sample.len();
    let server = tokio::spawn(async move {
        let (mut socket, _) = addr.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") && request.len() < 8192 {
            request.push(socket.read_u8().await.unwrap());
        }
        assert!(request.starts_with(b"GET /tone.flac "));
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        socket.write_all(&sample[..PREFIX]).await.unwrap();
        let _ = go.await;
        if share {
            socket.write_all(&sample[PREFIX..]).await.unwrap();
        }
    });
    let omni = Arc::new(Omni::new(cache.clone(), "forma-loopback-test".into()).unwrap());
    omni.restore_sources(folia_store::Store::at(&profile), profile)
        .unwrap();
    omni.set_custom_source_only(true).unwrap();
    let script = tmp.path().join("tone.js");
    let js = r#"/**
 * @name Forma Loopback Test
 * @version 1
 */
lx.on('request', async () => 'LOCAL_AUDIO_URL');
lx.send('inited', {sources:{tx:{type:'music',actions:['musicUrl'],qualitys:['flac']}}});
"#;
    fs::write(&script, js.replace("LOCAL_AUDIO_URL", &url)).unwrap();
    let settings = omni.import_source(&script).unwrap();
    omni.enable_source(&settings.scripts[0].id, true).unwrap();
    // Only a synthetic mid, with no remote metadata or lyrics identifier.
    let song = fixture("qq", "offlineqa", "试音", "Forma", duration);
    let (tx, rx) = mpsc::channel();
    let mut m = Manager::open(Some(tmp.path().join("downloads-v1.json")));
    m.add(vec![Spec {
        root: root.clone(),
        target: Target::Single(song.clone()),
        quality: Quality::Lossless,
    }])
    .unwrap();
    m.configure(crate::downloads::Options {
        kib: 128,
        ..Default::default()
    })
    .unwrap();
    let job = m.start().unwrap();
    let started = tokio::time::Instant::now();
    let id = m.active.first().unwrap().id;
    let worker = tokio::spawn(run(omni.clone(), job, tx.clone()));
    loop {
        match rx.try_recv() {
            Ok(Evt::Download(Notice::Progress(n, p))) => {
                let complete_prefix = p.received == PREFIX as u64;
                if complete_prefix {
                    assert_eq!(p.total, Some(len as u64));
                }
                m.update(n, p);
                if complete_prefix {
                    break;
                }
            }
            Ok(Evt::Download(Notice::Finished(_, result))) => {
                panic!("ended before pause {result:?}")
            }
            _ => sleep(Duration::from_millis(10)).await,
        }
    }
    // The local server sent 96 KiB immediately. The writer must actually
    // meter the bytes rather than delaying the UI or file publication.
    assert!(started.elapsed() >= Duration::from_millis(700));
    let playing = if share {
        let (input, lease) = omni
            .prepare_scoped_track_audio(&song.as_track(), Quality::Lossless)
            .await
            .unwrap();
        assert!(lease.is_some());
        let engine = forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
        engine.command(forma_audio::Command::PlayStream {
            input: crate::online_audio::stream_input(input.clone()),
            duration_hint: duration,
            request: 101,
        });
        Some((input, lease, engine))
    } else {
        None
    };
    m.control(id, if share { Action::Pause } else { Action::Cancel })
        .unwrap();
    worker.await.unwrap();
    for event in rx.try_iter() {
        if let Evt::Download(Notice::Finished(run, result)) = event {
            assert!(result.is_err());
            assert!(m.finish(run, result).unwrap());
        }
    }
    assert!(m.active.is_empty());
    assert!(!root.exists());
    if let Some((input, _lease, engine)) = playing {
        assert!(matches!(m.tasks[0].phase, Phase::Paused));
        // Keep the sender stalled longer than the writer's lease hand-off grace.
        sleep(Duration::from_millis(430)).await;
        let progress = input.download.as_ref().unwrap().progress();
        assert_eq!(progress, (PREFIX as u64, false, None));
        resume.send(()).unwrap();
        server.await.unwrap();
        wait_for_audio(&input, |_, _| {}).await.unwrap();
        while engine.snapshot().stream_ready != Some(101) {
            sleep(Duration::from_millis(12)).await;
        }
        assert!(engine.take_stream_failure().is_none());
        engine.command(forma_audio::Command::Stop);
        m.control(id, Action::Resume).unwrap();
        run(omni, m.start().unwrap(), tx).await;
        for event in rx.try_iter() {
            if let Evt::Download(Notice::Finished(run, result)) = event {
                assert_eq!(result.as_ref().unwrap().count, 1);
                m.finish(run, result).unwrap();
            }
        }
        assert!(matches!(m.tasks[0].phase, Phase::Done(_)));
        let files = forma_library::scan_catalog(&root);
        assert_eq!(files.len(), 1);
        assert!(crate::offline::Index::build(&files).lookup(&song).is_some());
        println!(
            "shared transfer · {PREFIX}/{len} bytes · playback decoded after pause · one library track after resume"
        );
    } else {
        assert!(matches!(m.tasks[0].phase, Phase::Cancelled));
        while fs::read_dir(cache.join("audio")).unwrap().next().is_some() {
            sleep(Duration::from_millis(20)).await;
        }
        assert!(!root.exists());
        resume.send(()).unwrap();
        server.await.unwrap();
        println!("cancelled transfer · {PREFIX}/{len} bytes · no partials or library files");
    }
}

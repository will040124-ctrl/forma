//! Local origin for testing pauses, process restarts and conditional requests.
mod process;
use super::*;
use tokio::net::TcpStream;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Reply {
    Range,
    Retry,
    UncommittedTail,
    PlayWhileResuming,
    Invalidated,
    NewVersion,
    Refused,
    WrongRange,
    WrongTag,
    WeakTag,
    NoRange,
    WrongTotal,
    DuplicateTag,
    Corrupt,
    Cancel,
}

async fn request(listener: &TcpListener) -> (TcpStream, String) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut data = vec![];
    while !data.ends_with(b"\r\n\r\n") && data.len() < 8192 {
        data.push(socket.read_u8().await.unwrap());
    }
    let request = String::from_utf8(data).unwrap().to_ascii_lowercase();
    assert!(request.starts_with("get /tone.flac?"));
    assert!(request.contains("accept-encoding: identity"));
    (socket, request)
}

async fn reply(socket: &mut TcpStream, status: &str, extra: &str, bytes: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
        bytes.len()
    );
    socket.write_all(head.as_bytes()).await.unwrap();
    let _ = socket.write_all(bytes).await;
}

fn player(tmp: &Path, address: &str, suffix: &str) -> Arc<Omni> {
    let profile = tmp.join("profile");
    let omni = Arc::new(Omni::new(tmp.join(suffix), "forma-local-resume".into()).unwrap());
    omni.restore_sources(folia_store::Store::at(&profile), profile)
        .unwrap();
    omni.set_custom_source_only(true).unwrap();
    if suffix == "cache-a" {
        let script = tmp.join("tone.js");
        let js = r#"/**
 * @name Forma Resume QA
 * @version 1
 */
lx.on('request', async () => 'LOCAL_AUDIO_URL');
lx.send('inited', {sources:{tx:{type:'music',actions:['musicUrl'],qualitys:['flac']}}});
"#;
        fs::write(&script, js.replace("LOCAL_AUDIO_URL", address)).unwrap();
        let list = omni.import_source(&script).unwrap();
        omni.enable_source(&list.scripts[0].id, true).unwrap();
    }
    omni
}

async fn paused(
    tmp: &Path,
    sample: &[u8],
    listener: &TcpListener,
    address: &str,
    mode: Reply,
    duration: f64,
) -> u64 {
    let omni = player(tmp, address, "cache-a");
    let song = fixture("qq", "resumeqa", "试音", "Forma", duration);
    let mut m = Manager::open(Some(tmp.join("downloads-v1.json")));
    m.add(vec![Spec {
        root: tmp.join("music"),
        target: Target::Single(song),
        quality: Quality::Lossless,
    }])
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let task = tokio::spawn(run(omni, m.start().unwrap(), tx));
    let id = m.tasks[0].id;
    let (mut socket, head) = request(listener).await;
    assert!(!head.contains("range:"));
    let weak = if mode == Reply::WeakTag { "W/" } else { "" };
    let ranges = if mode == Reply::NoRange {
        "Accept-Ranges: none\r\n"
    } else {
        ""
    };
    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: audio/flac\r\n{ranges}ETag: {weak}\"v1\"\r\nConnection: close\r\n\r\n",sample.len()).as_bytes()).await.unwrap();
    socket.write_all(&sample[..PREFIX]).await.unwrap();
    loop {
        match rx.try_recv() {
            Ok(Evt::Download(Notice::Progress(n, p))) => {
                let enough = p.received == PREFIX as u64;
                m.update(n, p);
                if enough {
                    break;
                }
            }
            Ok(Evt::Download(Notice::Finished(_, r))) => panic!("premature finish {r:?}"),
            _ => sleep(Duration::from_millis(10)).await,
        }
    }
    if mode == Reply::Retry {
        socket.shutdown().await.unwrap();
        let (mut retry, head) = request(listener).await;
        assert!(head.contains(&format!("range: bytes={PREFIX}-{}\r\n", sample.len() - 1)));
        reply(&mut retry, "416 Range Not Satisfiable", "", &[]).await;
    } else {
        m.control(id, Action::Pause).unwrap();
    }
    task.await.unwrap();
    for e in rx.try_iter() {
        if let Evt::Download(Notice::Finished(n, r)) = e {
            assert!(r.is_err());
            m.finish(n, r).unwrap();
        }
    }
    if mode == Reply::Retry {
        assert!(matches!(m.tasks[0].phase, Phase::Failed(_)));
    } else {
        assert!(matches!(m.tasks[0].phase, Phase::Paused));
    }
    assert!(!tmp.join("music").exists());
    // The old client has to let go: keeping its connection open is not a restart.
    let mut tail = vec![];
    socket.read_to_end(&mut tail).await.unwrap();
    id
}

async fn scenario(mut sample: Vec<u8>, duration: f64, mode: Reply) {
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!(
        "http://{}/tone.flac?token=SECRET_TOKEN",
        server.local_addr().unwrap()
    );
    let id = paused(tmp, &sample, &server, &address, mode, duration).await;
    let store = tmp.join("download-parts-v1");
    let files = || {
        fs::read_dir(&store)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect::<Vec<_>>()
    };
    for p in files() {
        assert!(
            !fs::read(&p)
                .unwrap()
                .windows(12)
                .any(|s| s == b"SECRET_TOKEN")
        );
    }
    if matches!(mode, Reply::Corrupt | Reply::UncommittedTail) {
        let part = files()
            .into_iter()
            .find(|p| p.extension().is_some_and(|ext| ext == "part"))
            .unwrap();
        let mut data = fs::read(&part).unwrap();
        if mode == Reply::Corrupt {
            data[30] ^= 1;
        } else {
            data.extend_from_slice(b"unexpected trailing bytes");
        }
        fs::write(&part, data).unwrap();
    }
    let mut m = Manager::open(Some(tmp.join("downloads-v1.json")));
    if mode == Reply::Retry {
        assert!(matches!(m.tasks[0].phase, Phase::Failed(_)));
    } else {
        assert!(matches!(m.tasks[0].phase, Phase::Paused));
    }
    if mode == Reply::Cancel {
        assert!(!files().is_empty());
        m.control(id, Action::Cancel).unwrap();
        assert!(files().is_empty());
        println!("resume scenario {mode:?} saved prefix removed");
        return;
    }
    let omni = player(tmp, &address, "cache-b");
    m.control(id, Action::Resume).unwrap();
    let (tx, rx) = mpsc::channel();
    let task = tokio::spawn(run(omni.clone(), m.start().unwrap(), tx));
    let (mut socket, head) = request(&server).await;
    let range = !matches!(mode, Reply::WeakTag | Reply::Corrupt | Reply::NoRange);
    let len = sample.len();
    if range {
        assert!(
            head.contains(&format!("range: bytes={PREFIX}-{}\r\n", len - 1)),
            "missing or incorrect Range in {mode:?}"
        );
        assert!(head.contains("if-range: \"v1\"\r\n"));
    } else {
        assert!(!head.contains("range:"));
    }
    let append = matches!(
        mode,
        Reply::Range | Reply::PlayWhileResuming | Reply::UncommittedTail | Reply::Retry
    );
    if mode == Reply::Invalidated {
        let header =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n");
        socket.write_all(header.as_bytes()).await.unwrap();
        socket.write_all(&sample[..16000]).await.unwrap();
        sleep(Duration::from_millis(275)).await;
        socket.shutdown().await.unwrap();
        task.await.unwrap();
        for event in rx.try_iter() {
            if let Evt::Download(Notice::Finished(run, r)) = event {
                assert!(r.is_err());
                m.finish(run, r).unwrap();
            }
        }
        assert!(matches!(m.tasks[0].phase, Phase::Failed(_)));
        assert!(m.tasks[0].saved.is_none() && files().is_empty());
        assert!(!tmp.join("music").exists());
        println!("resume scenario {mode:?} · failed replacement cannot retain the obsolete prefix");
        return;
    }
    if append {
        let headers = format!(
            "ETag: \"v1\"\r\nContent-Range: bytes {PREFIX}-{}/{len}\r\n",
            len - 1
        );
        if mode == Reply::PlayWhileResuming {
            let response = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
                len - PREFIX
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            let song = fixture("qq", "resumeqa", "试音", "Forma", duration);
            let (playing, lease) = omni
                .prepare_scoped_track_audio(&song.as_track(), Quality::Lossless)
                .await
                .unwrap();
            assert_eq!(lease.as_ref().unwrap().resumed_bytes(), PREFIX as u64);
            let data = playing.download.as_ref().unwrap();
            assert_eq!(data.progress(), (PREFIX as u64, false, None));
            let mut head = [0u8; 4096];
            data.reader(Default::default())
                .read_exact(&mut head)
                .unwrap();
            assert!(sample[..head.len()] == head);
            assert!(
                timeout(Duration::from_millis(150), server.accept())
                    .await
                    .is_err()
            );
            socket.write_all(&sample[PREFIX..]).await.unwrap();
            wait_for_audio(&playing, |_, _| {}).await.unwrap();
        } else {
            reply(
                &mut socket,
                "206 Partial Content",
                &headers,
                &sample[PREFIX..],
            )
            .await;
        }
    } else {
        if matches!(
            mode,
            Reply::WrongRange
                | Reply::Refused
                | Reply::WrongTag
                | Reply::WrongTotal
                | Reply::DuplicateTag
        ) {
            if mode == Reply::Refused {
                reply(
                    &mut socket,
                    "416 Range Not Satisfiable",
                    &format!("Content-Range: bytes */{len}\r\n"),
                    &[],
                )
                .await;
            } else {
                let start = if mode == Reply::WrongRange {
                    PREFIX + 1
                } else {
                    PREFIX
                };
                let tag = if mode == Reply::WrongTag { "v2" } else { "v1" };
                let total = if mode == Reply::WrongTotal {
                    len + 1
                } else {
                    len
                };
                let extra = if mode == Reply::DuplicateTag {
                    "ETag: \"v1\"\r\n"
                } else {
                    ""
                };
                let h = format!(
                    "{extra}ETag: \"{tag}\"\r\nContent-Range: bytes {start}-{}/{total}\r\n",
                    len - 1
                );
                reply(&mut socket, "206 Partial Content", &h, &sample[start..]).await;
            }
            drop(socket);
            let (fresh, head) = request(&server).await;
            assert!(
                !head.contains("range:"),
                "fallback must fetch a fresh representation"
            );
            socket = fresh;
        }
        // Vary the fixture's encoder name without changing any of its frames.
        // Equal durations and file sizes must never justify reusing an old prefix.
        let encoder = sample
            .windows(4)
            .position(|w| w == b"Lavf")
            .expect("use an FFmpeg FLAC");
        sample[encoder] = b'X';
        reply(&mut socket, "200 OK", "ETag: \"v2\"\r\n", &sample).await;
    }
    drop(socket);
    task.await.unwrap();
    for event in rx.try_iter() {
        if let Evt::Download(Notice::Finished(n, r)) = event {
            assert!(r.is_ok(), "failed {mode:?} {r:?}");
            m.finish(n, r).unwrap();
        }
    }
    assert!(matches!(m.tasks[0].phase, Phase::Done(_)));
    assert!(files().is_empty(), "stale resume files after {mode:?}");
    let output = fs::read_dir(tmp.join("cache-b/audio"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "flac"))
        .unwrap();
    assert!(
        fs::read(output).unwrap() == sample,
        "incorrect bytes for {mode:?}"
    );
    assert_eq!(forma_library::scan_catalog(&tmp.join("music")).len(), 1);
    let received = if append { len - PREFIX } else { len };
    println!(
        "resume scenario {mode:?} · requested range={range} · accepted {received}/{len} bytes · original audio verified"
    );
}

#[test]
#[ignore = "requires a local FLAC fixture and an ephemeral loopback port"]
fn download_loopback_resume_after_restart() {
    let sample = PathBuf::from(std::env::var_os("FORMA_DOWNLOAD_FLAC").unwrap());
    let duration = forma_audio::probe(&sample).unwrap().duration;
    let data = fs::read(sample).unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            for mode in [
                Reply::Range,
                Reply::Retry,
                Reply::PlayWhileResuming,
                Reply::UncommittedTail,
                Reply::Invalidated,
                Reply::NewVersion,
                Reply::Refused,
                Reply::WrongRange,
                Reply::WrongTag,
                Reply::WeakTag,
                Reply::DuplicateTag,
                Reply::WrongTotal,
                Reply::NoRange,
                Reply::Corrupt,
                Reply::Cancel,
            ] {
                timeout(
                    Duration::from_secs(10),
                    scenario(data.clone(), duration, mode),
                )
                .await
                .unwrap_or_else(|_| panic!("timed out in {mode:?}"));
            }
        });
}

// No decoder needed. A failed attempt can leave fewer bytes than its
// playback prefix. The recorded total must still be the original HTTP size.
#[test]
fn download_interruption_preserves_bytes_before_the_first_playback_frame() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            timeout(Duration::from_secs(8), interrupt_small_prefix())
                .await
                .expect("interruption probe timed out");
        });
}

async fn interrupt_small_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!(
        "http://{}/tone.flac?token=SECRET_TOKEN",
        listener.local_addr().unwrap()
    );
    let omni = player(tmp, &address, "cache-a");
    let ledger = tmp.join("downloads-v1.json");
    let mut m = Manager::open(Some(ledger.clone()));
    let song = fixture("qq", "interruptionqa", "断网", "Forma", 30.);
    m.add(vec![Spec {
        root: tmp.join("library"),
        target: Target::Single(song),
        quality: Quality::Lossless,
    }])
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let task = tokio::spawn(run(omni, m.start().unwrap(), tx));
    let (mut socket, _) = request(&listener).await;
    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 300000\r\nContent-Type: audio/flac\r\nETag: \"first\"\r\nConnection: close\r\n\r\n").await.unwrap();
    socket.write_all(&vec![55u8; 8192]).await.unwrap();
    socket.shutdown().await.unwrap();
    let (mut retry, head) = request(&listener).await;
    assert!(head.contains("range: bytes=8192-299999"));
    reply(&mut retry, "416 Range Not Satisfiable", "", &[]).await;
    task.await.unwrap();
    for msg in rx.try_iter() {
        if let Evt::Download(Notice::Finished(n, r)) = msg {
            assert!(r.is_err());
            m.finish(n, r).unwrap();
        }
    }
    let mut recovered = Manager::open(Some(ledger));
    let entry = &recovered.tasks[0];
    assert!(matches!(entry.phase, Phase::Failed(_)));
    let saved = entry
        .saved
        .as_ref()
        .expect("the interrupted 8 KiB prefix should survive a restart");
    assert_eq!((saved.bytes, saved.total), (8192, 300000));
    assert!(!tmp.join("library").exists());
    recovered.control(entry.id, Action::Forget).unwrap();
    assert_eq!(
        fs::read_dir(tmp.join("download-parts-v1")).unwrap().count(),
        0
    );
}

//! Start a new copy of this test executable on every leg. The only shared
//! state is the isolated profile on disk. Each child gets a fresh audio cache.
use super::*;

const FIRST: usize = 8192;
const MIB: usize = 1024 * 1024;
fn second_pause(n: usize) -> usize {
    if n >= 8 * MIB {
        n - n / 3
    } else {
        FIRST + PREFIX
    }
}
const CHILD: &str = "FORMA_TEST_RESUME_STEP";

async fn client(step: usize, origin: &str, duration: f64, next: usize) {
    let tmp = std::env::current_dir().unwrap();
    assert_eq!(fs::read_to_string(tmp.join("test-origin")).unwrap(), origin);
    let omni = player(&tmp, origin, ["cache-a", "cache-b", "cache-c"][step]);
    let mut queue = Manager::open(Some(tmp.join("downloads-v1.json")));
    if step == 0 {
        let song = fixture("qq", "coldqa", "冷启动", "Forma", duration);
        queue
            .add(vec![Spec {
                target: Target::Single(song),
                root: tmp.join("music"),
                quality: Quality::Lossless,
            }])
            .unwrap();
    } else {
        let prev = &queue.tasks[0];
        assert!(matches!(prev.phase, Phase::Paused));
        assert_eq!(
            prev.saved.as_ref().unwrap().bytes,
            [0, FIRST, next][step] as u64
        );
        queue.control(prev.id, Action::Resume).unwrap();
    }
    let (tx, rx) = mpsc::channel();
    let worker = tokio::spawn(run(omni, queue.start().unwrap(), tx));
    let mut seen_rate = None;
    loop {
        match rx.try_recv() {
            Ok(Evt::Download(Notice::Progress(run, p))) => {
                if step > 0 && p.label == "续传中" && p.rate.is_some() {
                    seen_rate = p.rate;
                }
                let received = p.received as usize;
                queue.update(run, p);
                if step != 2 && received == [FIRST, next][step] {
                    if step == 0 {
                        queue = tokio::task::spawn_blocking(move || {
                            queue.stop_for_exit();
                            queue
                        })
                        .await
                        .unwrap();
                        assert!(queue.active.is_empty());
                        break;
                    }
                    assert!(seen_rate.is_some_and(|r| r > 0));
                    queue.control(queue.tasks[0].id, Action::Pause).unwrap();
                }
            }
            Ok(Evt::Download(Notice::Finished(run, r))) => {
                assert_eq!(r.is_ok(), step == 2, "unexpected result {r:?}");
                assert!(queue.finish(run, r).unwrap());
                break;
            }
            Err(mpsc::TryRecvError::Disconnected) => panic!("no completion notice"),
            _ => sleep(Duration::from_millis(10)).await,
        }
    }
    worker.await.unwrap();
    if step < 2 {
        assert!(matches!(queue.tasks[0].phase, Phase::Paused));
        assert_eq!(
            queue.tasks[0].saved.as_ref().unwrap().bytes,
            [FIRST, next][step] as u64
        );
        assert!(!tmp.join("music").exists());
    } else {
        assert!(matches!(queue.tasks[0].phase, Phase::Done(_)));
    }
    println!(
        "cold client pid={} step={} rate={seen_rate:?}",
        std::process::id(),
        step + 1
    );
}

// Observe the live sidecar from a second process before requesting any
// pause. Check both the size-triggered and the time-triggered disk writes.
async fn verify_live_prefix(tmp: &Path, bytes: &[u8]) {
    use crate::downloads::checkpoint::Slot;
    use sha2::{Digest, Sha256};
    let ledger = tmp.join("downloads-v1.json");
    let mut seen = None;
    for _ in 0..160 {
        let manager = Manager::open(Some(ledger.clone()));
        if let Some(task) = manager.tasks.first()
            && let Some(slot) = Slot::for_task(Some(&ledger), task)
            && let Some((_, prefix)) = slot.prefix(1, 1)
        {
            seen = Some(prefix.bytes);
            if prefix.bytes == bytes.len() as u64 {
                assert!(fs::read(&prefix.file).unwrap() == bytes);
                let digest: [u8; 32] = Sha256::digest(bytes).into();
                assert_eq!(prefix.sha256, digest);
                assert!(!tmp.join("music").exists());
                println!(
                    "live checkpoint {} bytes · content and digest verified",
                    bytes.len()
                );
                return;
            }
        }
        sleep(Duration::from_millis(35)).await;
    }
    panic!("expected {} durable bytes, saw {seen:?}", bytes.len());
}

async fn process_roundtrip(bytes: &[u8]) {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!(
        "http://{}/tone.flac?signature=process",
        server.local_addr().unwrap()
    );
    fs::write(tmp.join("test-origin"), &address).unwrap();
    let n = bytes.len();
    let next = second_pause(n);
    assert!(n > next);
    for (step, (start, end)) in [(0, FIRST), (FIRST, next), (next, n)]
        .into_iter()
        .enumerate()
    {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .current_dir(tmp)
            .args([
                "--ignored",
                "--nocapture",
                "--test-threads=1",
                "download_loopback_process_restart",
            ])
            .env(CHILD, step.to_string())
            .env("FORMA_TEST_RESUME_ORIGIN", &address);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            child.creation_flags(0x08000000);
        }
        let mut job = tokio::task::spawn_blocking(move || child.output().unwrap());
        let (mut socket, head) = tokio::select! {
            req = request(&server) => req,
            status = &mut job => panic!("child did not send GET {status:?}"),
        };
        let status = if start == 0 {
            assert!(!head.contains("range:"));
            "200 OK\r\n".to_owned()
        } else {
            assert!(
                head.contains(&format!("range: bytes={start}-{}\r\n", n - 1)),
                "step {step} missing range"
            );
            assert!(head.contains("if-range: \"cold\"\r\n"));
            format!(
                "206 Partial Content\r\nContent-Range: bytes {start}-{}/{n}\r\n",
                n - 1
            )
        };
        let headers = format!(
            "HTTP/1.1 {status}Content-Type: audio/flac\r\nETag: \"cold\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            n - start
        );
        socket.write_all(headers.as_bytes()).await.unwrap();
        if step == 1 && n >= 8 * MIB {
            let a = 3 * MIB;
            let b = a + MIB / 4;
            socket.write_all(&bytes[start..a]).await.unwrap();
            verify_live_prefix(tmp, &bytes[..a]).await;
            socket.write_all(&bytes[a..b]).await.unwrap();
            verify_live_prefix(tmp, &bytes[..b]).await;
            socket.write_all(&bytes[b..end]).await.unwrap();
        } else if step == 1 {
            socket
                .write_all(&bytes[start..start + 16384])
                .await
                .unwrap();
            sleep(Duration::from_millis(1050)).await;
            socket.write_all(&bytes[start + 16384..end]).await.unwrap();
        } else {
            socket.write_all(&bytes[start..end]).await.unwrap();
        }
        let output = job.await.unwrap();
        assert!(output.status.success(), "step {step} {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("1 passed"));
        let result = stdout
            .lines()
            .find(|line| line.contains("cold client pid="))
            .unwrap();
        println!("{result} · bytes {start}..{end}");
        if step < 2 {
            let cache = tmp.join(["cache-a", "cache-b"][step]).join("audio");
            assert_eq!(
                fs::read_dir(cache).unwrap().count(),
                0,
                "leftover playback file after process {step}"
            );
        }
    }
    assert_eq!(
        fs::read_dir(tmp.join("download-parts-v1")).unwrap().count(),
        0
    );
    let output = fs::read_dir(tmp.join("cache-c/audio"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(fs::read(output).unwrap() == bytes);
    assert_eq!(forma_library::scan_catalog(&tmp.join("music")).len(), 1);
    println!(
        "cold restart verified · three distinct processes · {n} bytes total · no duplicate ranges or scratch audio"
    );
}

#[test]
#[ignore = "requires an isolated process, localhost and a generated FLAC file"]
fn download_loopback_process_restart() {
    let sample = PathBuf::from(std::env::var_os("FORMA_DOWNLOAD_FLAC").unwrap());
    let duration = forma_audio::probe(&sample).unwrap().duration;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            if let Ok(step) = std::env::var(CHILD) {
                let origin = std::env::var("FORMA_TEST_RESUME_ORIGIN").unwrap();
                assert!(origin.starts_with("http://127.0.0.1:"));
                timeout(
                    Duration::from_secs(20),
                    client(
                        step.parse().unwrap(),
                        &origin,
                        duration,
                        second_pause(sample.metadata().unwrap().len() as usize),
                    ),
                )
                .await
                .unwrap();
            } else {
                timeout(
                    Duration::from_secs(60),
                    process_roundtrip(&fs::read(sample).unwrap()),
                )
                .await
                .unwrap();
            }
        })
}

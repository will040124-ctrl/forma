use super::*;

#[test]
#[ignore = "anonymous network smoke test with no keyring or music files"]
fn aggregate_and_radio() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let omni =
            Arc::new(Omni::new(dir.path().to_owned(), "forma-mix-ephemeral".into()).unwrap());
        let providers = crate::music_sources::CATALOG
            .map(|a| a.id.to_owned())
            .to_vec();
        let (tx, rx) = mpsc::channel();
        let mut results = crate::catalog::Results::default();
        results.providers = providers.clone();
        combine::search(omni.clone(), tx, providers.clone(), 1, "夜曲".into()).await;
        let mut count = 0;
        for event in rx.try_iter() {
            let Evt::Search {
                generation,
                provider,
                levels,
                results: batch,
            } = event
            else {
                panic!()
            };
            assert_eq!(generation, 1);
            let size = batch.as_ref().map_or(0, Vec::len);
            count += size;
            println!(
                "{} search = {} / {} qualities",
                provider,
                size,
                levels.len()
            );
            assert!(results.accept(provider, levels, batch, "夜曲"));
        }
        assert!(results.finished());
        println!("{} versions · {} groups", count, results.groups.len());
        let chosen = results.chosen();
        let mut ids = HashSet::new();
        for round in 0..2 {
            let page = fetch(omni.clone(), providers.clone(), round, Purpose::Update).await;
            println!("public themes {:?}", page.editorial);
            let previous = ids.len();
            for s in &page.songs {
                assert!(providers.contains(&s.provider));
                ids.insert(crate::catalog::identity(s));
            }
            for id in &providers {
                println!(
                    "{} radio {} = {}",
                    id,
                    round,
                    page.songs.iter().filter(|s| &s.provider == id).count()
                );
            }
            println!("fresh songs {}", ids.len() - previous);
        }
        assert!(!chosen.is_empty(), "no searches completed");
        assert!(!ids.is_empty(), "no anonymous recommendations");
    });
}

// Use the same scoped stream and decoder as the player, with an empty
// provider session and a disposable cache. No speakers, saved URLs or keys.
#[test]
#[ignore = "public catalog/cover/short audio decode, no login, network required"]
fn anonymous_playback() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let omni =
            Arc::new(Omni::new(dir.path().to_owned(), "forma-media-ephemeral".into()).unwrap());
        let mut tasks = tokio::task::JoinSet::new();
        for a in crate::music_sources::CATALOG {
            let id = a.id;
            let omni = omni.clone();
            tasks.spawn(async move {
                let title =
                    std::env::var("FORMA_CATALOG_SAMPLE").unwrap_or_else(|_| "夜曲".to_owned());
                let rows = match combine::from_provider(&omni, id, &title, 6).await {
                    Ok(rows) => rows,
                    Err(error) => {
                        println!("{id} search {error}");
                        return false;
                    }
                };
                let cover = match rows.iter().find_map(|s| s.cover_url.as_deref()) {
                    Some(url) => timeout(Duration::from_secs(7), async {
                        let c = omni.fetch_cover(url, 64).await.ok()?;
                        crate::visual::load_cover_file(&c, 64)
                    })
                    .await
                    .is_ok_and(|result| result.is_some()),
                    None => false,
                };
                let mut last = "empty";
                for row in rows.iter().take(3) {
                    let track = row.as_track();
                    match timeout(
                        Duration::from_secs(12),
                        omni.prepare_scoped_track_audio(&track, AudioQuality::Standard),
                    )
                    .await
                    {
                        Err(_) => {
                            last = "timeout";
                            break;
                        }
                        Ok(Err(error)) => {
                            last = issue(&error);
                            continue;
                        }
                        Ok(Ok((input, _lease))) => {
                            let preview = input
                                .path
                                .file_stem()
                                .is_some_and(|s| s.to_string_lossy().ends_with("-preview"));
                            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let stop = cancel.clone();
                            let download = input.download.clone();
                            let mut decode = tokio::task::spawn_blocking(move || {
                                let input = crate::online_audio::stream_input(input);
                                let Ok(mut decoder) = forma_audio::Decoder::open_input(
                                    &input.path,
                                    input.open_source,
                                    cancel,
                                ) else {
                                    return "format";
                                };
                                let mut samples = Vec::new();
                                for _ in 0..6 {
                                    if decoder.next_chunk(&mut samples).is_err() {
                                        return "decode";
                                    }
                                    if !samples.is_empty() && samples.iter().all(|v| v.is_finite())
                                    {
                                        return "ok";
                                    }
                                }
                                "empty"
                            });
                            match timeout(Duration::from_secs(16), &mut decode).await {
                                Ok(Ok("ok")) => {
                                    println!("{id} cover={cover} decode=ok preview={preview}");
                                    return true;
                                }
                                Ok(Ok(reason)) => last = reason,
                                Ok(Err(_)) => last = "worker",
                                Err(_) => {
                                    stop.store(true, std::sync::atomic::Ordering::Release);
                                    last = "buffering timeout";
                                    let _ = decode.await;
                                }
                            }
                            if download.is_some_and(|d| d.progress().2.is_some()) {
                                last = "transfer";
                            }
                            break;
                        }
                    }
                }
                println!("{id} cover={cover} decode={last}");
                false
            });
        }
        let mut decoded = 0;
        while let Some(done) = tasks.join_next().await {
            decoded += usize::from(done.unwrap());
        }
        println!("decoded platforms {decoded}");
        assert!(
            decoded > 0,
            "no anonymous playable results in this environment"
        );
    });
    drop(rt);
    dir.close().unwrap();
}

// Run only by explicit request. Keep account details, URLs, and service
// responses out of test output. All media and ledgers use temporary folders.
#[test]
#[ignore = "requires FORMA_CHECK_SAVED_ACCOUNTS, network and an interactive user profile"]
fn saved_account_download_matrix() {
    use crate::downloads::{Manager, Notice, Spec, Target};
    assert_eq!(
        std::env::var("FORMA_CHECK_SAVED_ACCOUNTS").as_deref(),
        Ok("1")
    );
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let omni = Arc::new(Omni::new(dir.path().join("cache"), "forma-hifi".into()).unwrap());
        let mut verified = 0;
        for provider in crate::music_sources::CATALOG {
            let id = provider.id;
            let result = timeout(Duration::from_secs(65), async {
                match omni.restore_session(id) {
                    Ok(true) => (),
                    Ok(false) => return "未保存登录".to_owned(),
                    Err(e) => return issue(&e).to_owned(),
                }
                match omni.account(id).await {
                    Ok(Some(_)) => (),
                    Ok(None) => return "登录已失效".to_owned(),
                    Err(e) => return issue(&e).to_owned(),
                }
                let Ok(rows) = combine::from_provider(&omni, id, "夜曲", 3).await else {
                    return "已登录，搜索失败".to_owned();
                };
                let folder = dir.path().join(id);
                std::fs::create_dir_all(&folder).unwrap();
                let mut m = Manager::open(Some(folder.join("downloads.json")));
                let mut reason = String::from("没有结果");
                for song in rows.into_iter().take(3) {
                    let root = folder.join("music");
                    m.add(vec![Spec {
                        root: root.clone(),
                        target: Target::Single(song.clone()),
                        quality: Quality::Standard,
                    }])
                    .unwrap();
                    let Some(job) = m.start() else { continue };
                    let (tx, rx) = mpsc::channel();
                    super::super::downloads::run(omni.clone(), job, tx).await;
                    for event in rx.try_iter() {
                        if let Evt::Download(Notice::Finished(run, result)) = event {
                            reason = match &result {
                                Err(error) if error.contains("试听") => "仅试听",
                                Err(error) if error.contains("会员") => "需要会员",
                                _ => "未通过整曲校验",
                            }
                            .to_owned();
                            m.finish(run, result).unwrap();
                        }
                    }
                    let files = forma_library::scan_catalog(&root);
                    if crate::offline::Index::build(&files).lookup(&song).is_some() {
                        verified += 1;
                        return "已登录，整曲入库并关联成功".to_owned();
                    }
                }
                format!("已登录，{reason}")
            })
            .await
            .unwrap_or_else(|_| "验证超时".to_owned());
            println!("{id} · {result}");
        }
        println!("verified downloads {verified}/5");
    });
}

//! Resolve and transfer on the network runtime. Only a blocking staging job
//! may outlive cancellation. Final publication is always guarded by the caller.
use super::*;
use crate::downloads::checkpoint::{self, Capture, Slot, Update};
use crate::downloads::{Action, Notice, Progress, Spec, Target, Work};
use tokio::sync::watch;
use tokio::time::{Instant, timeout};

const CANCELLED: &str = "任务已停止";
const INTERRUPTED: &str = "下载任务中断，请重试";
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(30);

pub(in crate::netease) async fn run(omni: Arc<Omni>, mut job: Work, tx: mpsc::Sender<Evt>) {
    let run = job.run;
    let closed = job.closed;
    let messages = tx.clone();
    let (capture, rx) = mpsc::channel();
    let writer = job.slot.clone().map(|slot| {
        let stop = job.stop.clone();
        tokio::task::spawn_blocking(move || checkpoint::record(slot, rx, stop))
    });
    let (result, lease) = tokio::spawn(async move {
        let mut transfer = Transfer {
            omni: &omni,
            tx: &messages,
            run,
            quality: job.spec.quality,
            output: job.output,
            rate: job.rate,
            stop: job.stop.clone(),
            slot: job.slot,
            capture,
            lease: None,
        };
        let result = if let Err(e) = transfer.check() {
            Err(e)
        } else {
            tokio::select! {
                biased;
                _ = job.stop.changed() => Err(CANCELLED.into()),
                result = transfer.execute(&job.spec) => result,
            }
        };
        (result, transfer.lease)
    })
    .await
    .unwrap_or_else(|_| (Err(INTERRUPTED.into()), None));
    // A pause is acknowledged only after the last verified prefix is durable.
    // No old writer can race a later cancel, retry or new task.
    if let Some(writer) = writer {
        let _ = writer.await;
    }
    if let Some(lease) = lease {
        // Wait through the playback handoff only when this job was the last
        // user. Bound shutdown if a cache move or a disk write has stalled.
        let _ = timeout(Duration::from_millis(850), lease.release()).await;
    }
    let _ = closed.send(result.clone());
    let _ = tx.send(Evt::Download(Notice::Finished(run, result)));
}

// Sample the live connection only. The first event can include a large
// restored prefix or bytes from an already running playback transfer.
#[derive(Default)]
struct Rate {
    anchor: Option<(Instant, u64)>,
    speed: Option<u64>,
}

impl Rate {
    fn observe(&mut self, now: Instant, received: u64) -> Option<u64> {
        let (start, bytes) = *self.anchor.get_or_insert((now, received));
        let elapsed = now.saturating_duration_since(start);
        if received < bytes || (self.speed == Some(0) && received > bytes) {
            self.anchor = Some((now, received));
            self.speed = None;
        } else if received == bytes && elapsed >= Duration::from_secs(3) {
            self.speed = Some(0);
        } else if received > bytes && elapsed >= Duration::from_millis(700) {
            let current = ((received - bytes) as f64 / elapsed.as_secs_f64()).round() as u64;
            let current = current.max(1);
            self.speed = Some(self.speed.map_or(current, |old| old.midpoint(current)));
            self.anchor = Some((now, received));
        }
        self.speed
    }
}

fn prioritize(
    mut levels: Vec<(Quality, &'static str)>,
    preferred: Option<Quality>,
) -> Vec<(Quality, &'static str)> {
    if let Some(i) = levels.iter().position(|(q, _)| Some(*q) == preferred) {
        levels[..=i].rotate_right(1);
    }
    levels
}

// Resume the unfinished song before a cold playback cache can cause
// earlier tracks to start over and replace its checkpoint. Store each
// result at its original index so file numbering and album order are stable.
fn album_order(total: usize, part: Option<usize>) -> impl Iterator<Item = usize> {
    let first = part.and_then(|p| p.checked_sub(1)).filter(|i| *i < total);
    first
        .into_iter()
        .chain((0..total).filter(move |i| Some(*i) != first))
}

struct Transfer<'a> {
    omni: &'a Omni,
    tx: &'a mpsc::Sender<Evt>,
    run: u64,
    quality: Quality,
    output: Output,
    rate: Arc<folia_omni::ArchiveRate>,
    stop: watch::Receiver<Option<Action>>,
    slot: Option<Slot>,
    capture: mpsc::Sender<Update>,
    lease: Option<folia_omni::PlaybackDownload>,
}

async fn cover_bytes(omni: &Omni, url: Option<&str>) -> Option<Vec<u8>> {
    let url = url.filter(|s| !s.is_empty())?;
    let cached = timeout(Duration::from_secs(6), omni.fetch_cover(url, 1024))
        .await
        .ok()?
        .ok()?;
    tokio::task::spawn_blocking(move || {
        let f = fs::File::open(&*cached).ok()?;
        if f.metadata().ok()?.len() > 12 * 1024 * 1024 {
            return None;
        }
        let mut bytes = vec![];
        f.take(12 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    })
    .await
    .ok()
    .flatten()
}

async fn lyrics(omni: &Omni, song: &OnlineSong) -> Option<String> {
    let id = OnlineId {
        provider: song.provider.clone(),
        id: song.id.clone(),
    };
    let lrc = timeout(Duration::from_secs(5), omni.fetch_lyrics(&id))
        .await
        .ok()?
        .ok()??;
    Some(format_lrc_lines(&lrc))
}

impl Transfer<'_> {
    fn check(&self) -> Result<(), String> {
        if self.stop.borrow().is_some() || self.stop.has_changed().is_err() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }

    fn progress(&self, p: &Progress, label: &str) {
        let _ = self.tx.send(Evt::Download(Notice::Progress(
            self.run,
            Progress {
                label: label.into(),
                ..p.clone()
            },
        )));
    }

    async fn execute(&mut self, spec: &Spec) -> Result<Completion, String> {
        if !valid_online_id(spec.target.provider(), spec.target.id()) || !spec.root.is_absolute() {
            return Err("音源、曲目或曲库路径无效".into());
        }
        match &spec.target {
            Target::Single(song) => self.single(&spec.root, song).await,
            Target::Album { provider, id, .. } => self.album(&spec.root, provider, id).await,
        }
    }

    async fn audio(&mut self, song: &OnlineSong, p: &mut Progress) -> Result<PathBuf, String> {
        let track = song.as_track();
        let mut failed = "所选音质暂不可用";
        let mut had_preview = false;
        let saved = self
            .slot
            .as_ref()
            .and_then(|slot| slot.prefix(p.part, p.parts));
        let levels = quality_chain(self.quality, |q| {
            self.omni.resolve_audio_quality(&song.provider, q)
        });
        for (q, _) in prioritize(levels, saved.as_ref().map(|(q, _)| *q)) {
            self.check()?;
            p.quality = Some(q);
            let prefix = saved
                .as_ref()
                .filter(|(level, _)| *level == q)
                .map(|(_, p)| p);
            p.total = prefix.as_ref().map(|s| s.entity.total());
            p.received = prefix.as_ref().map_or(0, |s| s.bytes);
            self.progress(
                p,
                if prefix.is_some() {
                    "正在校验续传进度"
                } else {
                    "正在获取音频"
                },
            );
            let (input, lease) = match timeout(
                RESOLVE_TIMEOUT,
                self.omni
                    .prepare_limited_download_audio(&track, q, prefix, &self.rate),
            )
            .await
            {
                Ok(Ok(stream)) => stream,
                Ok(Err(err)) => {
                    failed = stored_issue(&err);
                    if matches!(
                        err,
                        OmniError::SignedOut
                            | OmniError::CacheMoving
                            | OmniError::CustomSourceUnavailable
                    ) {
                        break;
                    }
                    continue;
                }
                Err(_) => {
                    failed = "获取音频超时";
                    continue;
                }
            };
            if preview(&input.path) {
                had_preview = true;
                continue;
            }
            if extension(&input.path).is_err() {
                failed = "音频格式暂不支持";
                continue;
            }
            let resumed = lease.as_ref().is_some_and(|l| l.resumed_bytes() > 0);
            let label = if resumed {
                "续传中"
            } else if prefix.is_some() && input.download.is_some() {
                "重新下载中"
            } else {
                "下载中"
            };
            if !resumed && saved.is_some() {
                // A full response replaces an old or corrupt representation,
                // even if the new one supplies no validator and later fails.
                let _ = self.capture.send(Update::Clear(p.part));
            }
            if self.slot.is_some()
                && let (Some(lease), Some(data)) = (&lease, &input.download)
                && let Some(item) = Capture::new(lease, data, p)
            {
                let _ = self.capture.send(Update::Track(Box::new(item)));
            }
            self.lease = lease;
            let mut rate = Rate::default();
            wait_for_audio(&input, |received, total| {
                p.rate = rate.observe(Instant::now(), received);
                p.received = received;
                p.total = total;
                self.progress(p, label);
            })
            .await?;
            p.rate = None;
            let _ = self.capture.send(Update::Clear(p.part));
            return Ok(input.path);
        }
        Err(if had_preview { PREVIEW } else { failed }.into())
    }

    async fn single(&mut self, library: &Path, song: &OnlineSong) -> Result<Completion, String> {
        let mut p = Progress {
            part: 1,
            parts: 1,
            track: song.title.clone(),
            ..Default::default()
        };
        let from = self.audio(song, &mut p).await?;
        let output = self.output.clone();
        if output.cover || output.lyrics {
            self.progress(&p, "正在获取附加信息");
        }
        let (cover, lrc) = tokio::join!(
            cover_bytes(
                self.omni,
                song.cover_url.as_deref().filter(|_| output.cover)
            ),
            async {
                if output.lyrics {
                    lyrics(self.omni, song).await
                } else {
                    None
                }
            }
        );
        self.progress(&p, "正在校验音频");
        let quality = p.quality.unwrap_or(self.quality);
        let root = library.to_owned();
        let song = song.clone();
        // Network reads stay parallel. Serialize the short name-allocation
        // and publish transaction so equal titles choose distinct free stems.
        static PUBLISH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _guard = PUBLISH.lock().await;
        let staged = tokio::task::spawn_blocking(move || {
            stage_single_with(
                &root,
                &song,
                &from,
                quality,
                cover.as_deref(),
                lrc.as_deref(),
                output,
            )
        })
        .await
        .map_err(|_| INTERRUPTED)??;
        self.check()?;
        staged.publish()
    }

    async fn album(
        &mut self,
        library: &Path,
        provider: &str,
        id: &str,
    ) -> Result<Completion, String> {
        self.progress(&Progress::default(), "正在获取专辑信息");
        let key = OnlineId {
            provider: provider.into(),
            id: id.into(),
        };
        let album = timeout(RESOLVE_TIMEOUT, self.omni.album(&key))
            .await
            .map_err(|_| "获取专辑信息超时")?
            .map_err(|e| stored_issue(&e))?;
        if album.provider != provider || album.id != id {
            return Err("专辑信息不匹配".into());
        }
        let detail = timeout(RESOLVE_TIMEOUT, self.omni.collection_detail(&album))
            .await
            .map_err(|_| "获取专辑曲目超时")?
            .map_err(|e| stored_issue(&e))?;
        let total = detail.tracks.len();
        if total == 0 || total > 4096 || album.track_count.is_some_and(|n| n as usize > total) {
            return Err("未取得完整专辑曲目列表".into());
        }
        let mut songs = detail
            .tracks
            .iter()
            .map(song)
            .collect::<Option<Vec<_>>>()
            .ok_or("专辑曲目编号无效")?;
        let mut unique = HashSet::new();
        for s in &mut songs {
            if s.provider != provider || !unique.insert(s.id.clone()) {
                return Err("专辑曲目来源不一致或编号重复".into());
            }
            s.album.clone_from(&album.name);
        }
        let root = download_root(library, provider, "专辑");
        let dest = root.join(id);
        let output = self.output.clone();
        let local_id = local_album_id(provider, id);
        let (songs, baseline, mut existing, mut stage) = {
            let dest = dest.clone();
            let local_id = local_id.clone();
            tokio::task::spawn_blocking(move || {
                ensure_plain(&root)?;
                ensure_plain(&dest)?;
                let original = if dest.try_exists().map_err(disk)? {
                    Some(manifest_bytes(&dest)?)
                } else {
                    None
                };
                let existing = read_existing(&dest, &local_id, &songs)?;
                let stage = staging(&root)?;
                Ok::<_, String>((songs, original, existing, stage))
            })
            .await
            .map_err(|_| INTERRUPTED)??
        };
        let mut result = Completion::default();
        let old_count = existing.len();
        let album_estimate = songs
            .iter()
            .filter(|s| !existing.contains_key(&s.id))
            .try_fold(0u64, |sum, s| {
                crate::downloads::estimate_song(s, self.quality).map(|n| sum.saturating_add(n))
            });
        let cover = if old_count == total || !output.cover {
            None
        } else {
            let url = album
                .cover_url
                .as_deref()
                .or_else(|| songs.iter().find_map(|s| s.cover_url.as_deref()));
            cover_bytes(self.omni, url).await.map(Arc::new)
        };
        let resume = self
            .slot
            .as_ref()
            .and_then(Slot::summary)
            .and_then(|saved| {
                if saved.parts == total && !existing.contains_key(&songs[saved.part - 1].id) {
                    Some(saved.part)
                } else {
                    let _ = self.capture.send(Update::Clear(saved.part));
                    None
                }
            });
        let mut tracks: Vec<_> = (0..total).map(|_| None).collect();
        let mut last_error = None;
        for index in album_order(total, resume) {
            self.check()?;
            let song = &songs[index];
            let mut p = Progress {
                part: index + 1,
                album_estimate,
                parts: total,
                track: song.title.clone(),
                ..Default::default()
            };
            if let Some(entry) = existing.remove(&song.id) {
                result.bytes += dest.join(&entry.file).metadata().map_err(disk)?.len();
                tracks[index] = Some(entry);
                continue;
            }
            let from = match self.audio(song, &mut p).await {
                Ok(path) => path,
                Err(e) if e == PREVIEW => {
                    result.previews += 1;
                    continue;
                }
                Err(e) if e == CANCELLED => return Err(e),
                Err(e) => {
                    result.failed += 1;
                    last_error = Some(e);
                    continue;
                }
            };
            self.progress(
                &p,
                if output.lyrics {
                    "正在校验音频与歌词"
                } else {
                    "正在校验音频"
                },
            );
            let lrc = if output.lyrics {
                lyrics(self.omni, song).await
            } else {
                None
            };
            let ext = extension(&from)?;
            let base = if output.template.is_none() && output.naming == Naming::Classic {
                clean(&song.title, 65)
            } else {
                file_stem(song, &output)
            };
            let stem = format!("{:03} - {base}", index + 1);
            let name = (1..=4096)
                .map(|i| {
                    if i == 1 {
                        format!("{stem}.{ext}")
                    } else {
                        format!("{stem} ({i}).{ext}")
                    }
                })
                .find(|s| free_stem(&dest.join(s)))
                .ok_or(COLLISION)?;
            let bytes;
            (stage, bytes) = {
                let file = name.clone();
                let quality = p.quality.unwrap_or(self.quality);
                let song = song.clone();
                let cover = cover.clone();
                let output = output.clone();
                tokio::task::spawn_blocking(move || {
                    let partial = staging(stage.path())?;
                    let n = prepare_file(
                        &from,
                        &partial.path().join(&file),
                        &song,
                        cover.as_deref().map(Vec::as_slice),
                        lrc.as_deref(),
                        false,
                        output,
                    );
                    if n.is_ok() {
                        write_receipt(
                            &partial.path().join(&file),
                            &song.provider,
                            &song.id,
                            quality,
                        )
                        .map_err(disk)?;
                        publish_files(partial.path(), stage.path(), || Ok(()))?;
                    }
                    Ok::<_, String>((stage, n))
                })
                .await
                .map_err(|_| INTERRUPTED)??
            };
            match bytes {
                Ok(n) => result.bytes += n,
                Err(e) if e == INVALID_AUDIO => {
                    last_error = Some(e);
                    result.failed += 1;
                    continue;
                }
                Err(e) => return Err(e),
            }
            tracks[index] = Some(AlbumEntry {
                id: song.id.clone(),
                file: name,
                title: song.title.clone(),
                artist: song.artist.clone(),
            });
        }
        let tracks: Vec<_> = tracks.into_iter().flatten().collect();
        result.count = tracks.len();
        if tracks.is_empty() {
            return Err(last_error.unwrap_or_else(|| "该专辑仅提供试听，暂无完整音轨可下载".into()));
        }
        if tracks.len() == old_count {
            return Ok(result);
        }
        if let Some(cover) = cover
            && !dest.join("cover.png").exists()
        {
            stage = tokio::task::spawn_blocking(move || {
                if let Ok(img) = image::load_from_memory(&cover) {
                    let _ = img.save(stage.path().join("cover.png"));
                }
                stage
            })
            .await
            .map_err(|_| INTERRUPTED)?;
        }
        let manifest = AlbumManifest {
            id: local_id,
            name: album.name,
            artist: album.creator.unwrap_or_else(|| {
                detail
                    .artists
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ")
            }),
            published: detail.published,
            tracks,
        };
        self.check()?;
        publish_album(&dest, stage, baseline.as_deref(), &manifest)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_album_restores_the_current_track_without_renumbering_or_duplicating() {
        for (part, expected) in [
            (Some(3), [2, 0, 1, 3]),
            (Some(1), [0, 1, 2, 3]),
            (Some(0), [0, 1, 2, 3]),
            (Some(9), [0, 1, 2, 3]),
            (None, [0, 1, 2, 3]),
        ] {
            assert_eq!(album_order(4, part).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn download_rate_excludes_restored_bytes_and_stops_during_a_stall() {
        let start = Instant::now();
        let mut meter = Rate::default();
        let sample = |ms| start + Duration::from_millis(ms);
        assert_eq!(meter.observe(start, 10_000_000), None);
        assert_eq!(meter.observe(sample(100), 10_020_000), None);
        assert_eq!(meter.observe(sample(1000), 10_100_000), Some(100_000));
        assert_eq!(meter.observe(sample(2000), 10_300_000), Some(150_000));
        assert_eq!(meter.observe(sample(5100), 10_300_000), Some(0));
        assert_eq!(meter.observe(sample(5200), 10_300_100), None);
        assert_eq!(meter.observe(sample(6200), 10_305_100), Some(5000));
        assert_eq!(meter.observe(sample(7200), 0), None);
    }

    #[test]
    fn download_prefers_the_saved_level_if_the_provider_still_supports_it() {
        use Quality::*;
        let levels = || quality_chain(Lossless, |q| q);
        let ordered = |preferred| {
            prioritize(levels(), preferred)
                .into_iter()
                .map(|(q, _)| q)
                .collect::<Vec<_>>()
        };
        assert_eq!(ordered(Some(High)), [High, Lossless, Ultra, Standard]);
        assert_eq!(ordered(Some(Hires)), ordered(None));
    }
}

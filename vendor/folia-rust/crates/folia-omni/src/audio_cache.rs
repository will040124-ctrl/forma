// Audio URL prefetch and progressive disk downloads shared by native and LX sources.

use crate::{AudioSource, Omni, OmniError, audio_ranges::RangeResource, cached_file, resolve_quality};
use folia_core::{AudioInput, AudioQuality, Download, Queue, Repeat, Track};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::watch;

const URL_TTL: Duration = Duration::from_secs(1200);
const MAX_ENTRIES: usize = 200;
const PLAYABLE_PREFIX: u64 = 64 * 1024;
const COMPRESSED_PREFIX: u64 = 24 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const RECONNECT_HEADER_TIMEOUT: Duration = Duration::from_secs(6);
const RECONNECT_ATTEMPTS: usize = 2;
const DOWNLOAD_HANDOFF_GRACE: Duration = Duration::from_millis(180);
static NEXT_PARTIAL_ID: AtomicU64 = AtomicU64::new(0);

pub fn url_is_fresh(fetched: Instant, now: Instant) -> bool {
    now.saturating_duration_since(fetched) < URL_TTL
}

/// Forward first, two ahead and one behind; repeat-all also prepares the wraparound successor.
pub fn prefetch_indices(len: usize, current: Option<usize>, repeat: Repeat) -> Vec<usize> {
    let Some(current) = current.filter(|index| *index < len) else { return Vec::new() };
    let mut indices = Vec::with_capacity(4);
    if repeat == Repeat::All && current + 1 == len && len > 1 {
        indices.push(0);
    }
    indices.extend((current + 1..len).take(2));
    if current > 0 && !indices.contains(&(current - 1)) {
        indices.push(current - 1);
    }
    indices
}

/// A queue-window identity lets UI hosts restart work only when its resources actually change.
#[derive(Clone, Debug, PartialEq)]
pub struct PrefetchPlan {
    pub tracks: Vec<Track>,
    pub quality: AudioQuality,
}
impl PrefetchPlan {
    pub fn new(queue: &Queue<Track>, quality: AudioQuality) -> Self {
        let tracks = prefetch_indices(queue.items().len(), queue.current_index(), queue.repeat)
            .into_iter()
            .filter_map(|index| queue.items().get(index))
            .filter(|track| track.online.is_some())
            .cloned()
            .collect();
        Self { tracks, quality }
    }
}

#[derive(Default)]
struct Entry {
    source: Option<(AudioSource, Instant, u64)>,
    input: Option<AudioTransfer>,
    lyrics: Option<Option<folia_core::Lyrics>>,
}

impl Entry {
    fn forget_failed_transfer(&mut self, failed: &AudioTransfer) {
        if self.input.as_ref().is_some_and(|input| input.demand.same_channel(&failed.demand)) {
            self.input = None;
            if !failed.demand.borrow().stopping {
                self.source = None;
            }
        }
    }
}

type SharedEntry = Arc<tokio::sync::Mutex<Entry>>;

#[derive(Default)]
struct DownloadDemand {
    listeners: usize,
    finish: bool,
    stopping: bool,
}

/// Keeps a progressive download alive while a playback request still needs it.
#[must_use = "keep the lease alive for the lifetime of the playback request"]
pub struct PlaybackDownload(watch::Sender<DownloadDemand>);

impl Drop for PlaybackDownload {
    fn drop(&mut self) {
        self.0.send_modify(|demand| demand.listeners -= 1);
    }
}

#[derive(Clone)]
struct AudioTransfer {
    input: AudioInput,
    demand: watch::Sender<DownloadDemand>,
    progress: watch::Receiver<()>,
}

impl AudioTransfer {
    fn acquire(&self, load: Load) -> Option<PlaybackDownload> {
        match load {
            Load::ScopedStream => self.demand.send_if_modified(|demand| {
                if demand.stopping {
                    return false;
                }
                demand.listeners += 1;
                true
            }).then(|| PlaybackDownload(self.demand.clone())),
            Load::Stream | Load::Complete => {
                // Existing playback callers and explicit downloads own this transfer until EOF.
                self.demand.send_if_modified(|demand| {
                    if demand.stopping || demand.finish {
                        return false;
                    }
                    demand.finish = true;
                    true
                });
                None
            }
            Load::Prefetch => None,
        }
    }

    fn finished(&self) -> bool {
        self.input.download.as_ref().is_none_or(|download| download.progress().1)
    }
}

async fn wait_until_unused(demand: watch::Sender<DownloadDemand>) {
    let mut changes = demand.subscribe();
    loop {
        let _ = changes.wait_for(|state| !state.finish && state.listeners == 0).await;
        tokio::time::sleep(DOWNLOAD_HANDOFF_GRACE).await;
        if demand.send_if_modified(|state| {
            if state.finish || state.listeners > 0 {
                return false;
            }
            state.stopping = true;
            true
        }) {
            return;
        }
    }
}

type LoadedAudio = (AudioInput, Option<PlaybackDownload>);

#[derive(Default)]
pub(crate) struct AudioCache {
    // Short-lived index lock, then one async lock per track/quality/source; unrelated songs never wait.
    entries: Mutex<VecDeque<(String, SharedEntry)>>,
    revision: std::sync::atomic::AtomicU64,
}
impl AudioCache {
    pub(crate) fn clear(&self) {
        self.entries.lock().clear();
        self.invalidate();
    }
    pub(crate) fn invalidate(&self) {
        self.revision.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    fn entry(&self, key: &str) -> SharedEntry {
        let mut entries = self.entries.lock();
        let entry = entries
            .iter()
            .position(|(name, _)| name == key)
            .and_then(|index| entries.remove(index))
            .map_or_else(|| Arc::new(tokio::sync::Mutex::new(Entry::default())), |(_, entry)| entry);
        entries.push_back((key.to_owned(), entry.clone()));
        // Do not evict a download/resolution another caller is using.
        while entries.len() > MAX_ENTRIES
            && let Some(index) = entries.iter().position(|(_, entry)| {
                Arc::strong_count(entry) == 1
                    && entry.try_lock().is_ok_and(|entry| {
                        entry
                            .input
                            .as_ref()
                            .is_none_or(AudioTransfer::finished)
                    })
            })
        {
            entries.remove(index);
        }
        entry
    }
}

impl Omni {
    /// Memory-only check for the loading toast; disk cache checks remain on the background request.
    pub fn audio_is_prefetched(&self, track: &Track, quality: AudioQuality) -> bool {
        let Some(song) = &track.online else { return false };
        let Ok(provider) = self.provider(&song.provider) else { return false };
        let stem = format!("{}-{}", song.provider, song.id);
        let mut keys = Vec::new();
        if let Some(info) = provider.lx_music_info(track) {
            for (id, _) in self.sources.active(info.source) {
                keys.push(format!("{stem}-lx-{id}-{}", quality.id()));
            }
        }
        if !self.sources.custom_only() {
            keys.push(format!("{stem}-{}", resolve_quality(provider.audio_quality_levels(), quality).id()));
        }
        let entries = self.audio_cache.entries.lock();
        keys.iter().any(|key| {
            entries.iter().find(|(name, _)| name == key).is_some_and(|(_, entry)| {
                entry.try_lock().is_ok_and(|entry| {
                    entry.source.as_ref().is_some_and(|(_, at, revision)| {
                        *revision == self.audio_cache_revision() && url_is_fresh(*at, Instant::now())
                    })
                })
            })
        })
    }
    pub fn audio_cache_revision(&self) -> u64 {
        self.audio_cache.revision.load(std::sync::atomic::Ordering::Acquire)
    }

    pub async fn lyrics(&self, song: &folia_core::OnlineId) -> Result<Option<folia_core::Lyrics>, OmniError> {
        let key = format!("lyrics-{}-{}", song.provider, song.id);
        let entry = self.audio_cache.entry(&key);
        let mut entry = entry.lock().await;
        if let Some(lyrics) = &entry.lyrics {
            return Ok(lyrics.clone());
        }
        let lyrics = self.fetch_lyrics(song).await?;
        entry.lyrics = Some(lyrics.clone());
        Ok(lyrics)
    }
    /// Resolves the original lightweight prefetch window sequentially; dropping the future cancels the pass.
    pub async fn prefetch(&self, plan: PrefetchPlan) {
        let revision = self.audio_cache_revision();
        for track in &plan.tracks {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if self.audio_cache_revision() != revision {
                return;
            }
            if let Err(err) = self.track_input(track, plan.quality, Load::Prefetch, &[]).await {
                tracing::debug!(error = &err as &dyn std::error::Error, "audio prefetch unavailable");
            }
            if self.audio_cache_revision() != revision {
                return;
            }
            if let Some(song) = &track.online
                && let Err(err) = self.lyrics(song).await
            {
                tracing::debug!(error = &err as &dyn std::error::Error, "lyrics prefetch unavailable");
            }
        }
    }

    /// Returns as soon as a prefix is available; the decoder waits for later bytes on its own thread.
    pub async fn prepare_track_audio(&self, track: &Track, preference: AudioQuality) -> Result<AudioInput, OmniError> {
        self.prepare_track_audio_after(track, preference, &[]).await
    }

    /// Resolve and cache an audio address without opening the media download.
    pub async fn prefetch_track_audio_source(&self, track: &Track, preference: AudioQuality) -> Result<(), OmniError> {
        self.read_track_input(track, preference, Load::Prefetch, &[]).await?;
        Ok(())
    }

    /// Continues source fallback after a stream failed beyond the initial playable prefix.
    pub async fn prepare_track_audio_after(
        &self,
        track: &Track,
        preference: AudioQuality,
        failed: &[PathBuf],
    ) -> Result<AudioInput, OmniError> {
        Ok(self.read_track_input(track, preference, Load::Stream, failed).await?.0)
    }

    /// Progressive playback that releases an unfinished transfer when its last lease is dropped.
    pub async fn prepare_scoped_track_audio(
        &self,
        track: &Track,
        preference: AudioQuality,
    ) -> Result<(AudioInput, Option<PlaybackDownload>), OmniError> {
        self.read_track_input(track, preference, Load::ScopedStream, &[]).await
    }

    /// Compatibility for callers that need the complete file, including platform downloads.
    pub async fn fetch_track_audio(&self, track: &Track, preference: AudioQuality) -> Result<PathBuf, OmniError> {
        Ok(self.read_track_input(track, preference, Load::Complete, &[]).await?.0.path)
    }

    async fn read_track_input(
        &self,
        track: &Track,
        quality: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<LoadedAudio, OmniError> {
        loop {
            let mut access = self.cache.read().await?;
            let result = tokio::select! {
                biased;
                _ = access.changed.changed() => continue,
                result = self.track_input(track, quality, load, failed) => result,
            };
            if matches!(result, Err(OmniError::CacheMoving)) {
                continue;
            }
            return result;
        }
    }

    async fn track_input(
        &self,
        track: &Track,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<LoadedAudio, OmniError> {
        let song = track.online.as_ref().ok_or(OmniError::Unavailable)?;
        let provider = self.provider(&song.provider)?;
        let stem = format!("{}-{}", song.provider, song.id);
        if let Some(info) = provider.lx_music_info(track) {
            for (id, script) in self.sources.active(info.source) {
                let key = format!("{stem}-lx-{id}-{}", preference.id());
                if failed_key(failed, &key) {
                    continue;
                }
                let resolve = || async {
                    Self::custom_audio_source(&id, &script, &info, preference).await.ok_or(OmniError::Unavailable)
                };
                match self.load_source(&key, resolve, load).await {
                    Ok(input) => return Ok(input),
                    Err(err) => tracing::warn!(
                        source = id,
                        error = &err as &dyn std::error::Error,
                        "custom audio failed; trying next source"
                    ),
                }
            }
        }
        self.allow_native_audio()?;
        let result = self.platform_track_input(song, preference, load, failed).await;
        self.allow_native_audio()?;
        result
    }

    async fn platform_track_input(
        &self,
        song: &folia_core::OnlineId,
        preference: AudioQuality,
        load: Load,
        failed: &[PathBuf],
    ) -> Result<LoadedAudio, OmniError> {
        let provider = self.provider(&song.provider)?;
        let level = resolve_quality(provider.audio_quality_levels(), preference);
        let stem = format!("{}-{}", song.provider, song.id);
        let key = format!("{stem}-{}", level.id());
        if failed_key(failed, &key) || failed_key(failed, &stem) {
            return Err(OmniError::Unavailable);
        }
        let dir = self.cache.path().join("audio");
        if let Some(path) = crate::audio_lookup::cached_or_legacy(&dir, &key, Some(&stem)) {
            return Ok((path.into(), None));
        }
        if let Some(file) = provider.audio_file(song, level) {
            if load == Load::Prefetch {
                return Ok((PathBuf::new().into(), None));
            }
            let entry = self.audio_cache.entry(&key);
            let _guard = entry.lock().await;
            if let Some(path) = cached_file(&dir, &key) {
                return Ok((path.into(), None));
            }
            let file = file.await?;
            validate_extension(&file.extension)?;
            let path = dir.join(format!("{key}.{}", file.extension));
            let io_err = |source| OmniError::Io { path: path.clone(), source };
            std::fs::create_dir_all(&dir).map_err(io_err)?;
            let partial = path.with_extension("part");
            std::fs::write(&partial, &file.bytes).map_err(io_err)?;
            std::fs::rename(partial, &path).map_err(io_err)?;
            return Ok((path.into(), None));
        }
        self.load_source(&key, || provider.audio_source(song, level), load).await
    }

    async fn load_source<F: Future<Output = Result<AudioSource, OmniError>>>(
        &self,
        key: &str,
        resolve: impl FnOnce() -> F,
        load: Load,
    ) -> Result<LoadedAudio, OmniError> {
        let started = Instant::now();
        let dir = self.cache.path().join("audio");
        let shared = self.audio_cache.entry(key);
        let mut entry = shared.lock().await;
        loop {
            if let Some(path) = cached_file(&dir, key) {
                return Ok((path.into(), None));
            }
            if entry.input.as_ref().is_none_or(AudioTransfer::finished)
                && entry.source.as_ref().is_some_and(|(source, at, revision)| {
                    source.preview && (*revision != self.audio_cache_revision() || !url_is_fresh(*at, Instant::now()))
                }) {
                entry.input = None;
            }
            // A completed preview can be removed by disk cleanup before its URL expires.
            if entry.input.as_ref().is_some_and(|t| t.input.download.is_none() && !t.input.path.is_file()) {
                entry.input = None;
            }
            let Some(transfer) = entry.input.clone() else { break; };
            let lease = transfer.acquire(load);
            // Let a cancelled writer close and remove its partial file before opening another.
            let mode = if transfer.demand.borrow().stopping { Load::Complete } else { load };
            // Playback can use the prefix while a download job waits for the complete file.
            drop(entry);
            if let Ok(input) = ready(&transfer, mode).await {
                return Ok((input, lease));
            }
            entry = shared.lock().await;
            entry.forget_failed_transfer(&transfer);
        }
        let revision = self.audio_cache_revision();
        if entry
            .source
            .as_ref()
            .is_none_or(|(_, at, generation)| *generation != revision || !url_is_fresh(*at, Instant::now()))
        {
            entry.source = Some((resolve().await?, Instant::now(), revision));
        }
        let Some((source, _, _)) = &entry.source else { return Err(OmniError::Unavailable) };
        tracing::debug!(
            song = key,
            resolve_ms = started.elapsed().as_secs_f64() * 1000.0,
            prefetch = load == Load::Prefetch,
            "playback address ready"
        );
        if load == Load::Prefetch {
            return Ok((PathBuf::new().into(), None));
        }
        let (transfer, lease) = match self.download(key, source, started, load, &shared).await {
            Ok(loaded) => loaded,
            Err(err) => {
                entry.source = None;
                return Err(err);
            }
        };
        entry.input = Some(transfer.clone());
        drop(entry);
        let result = ready(&transfer, load).await;
        if result.is_err() {
            shared.lock().await.forget_failed_transfer(&transfer);
        }
        tracing::debug!(
            song = key,
            ready_ms = started.elapsed().as_secs_f64() * 1000.0,
            streaming = load.is_stream(),
            "playback input ready"
        );
        result.map(|input| (input, lease))
    }

    async fn download(
        &self,
        key: &str,
        source: &AudioSource,
        started: Instant,
        load: Load,
        shared: &SharedEntry,
    ) -> Result<(AudioTransfer, Option<PlaybackDownload>), OmniError> {
        validate_extension(&source.extension)?;
        let name = if source.preview { format!("{key}-preview") } else { key.to_owned() };
        let mut access = self.cache.writer()?;
        let dir = access.path.join("audio");
        let path = dir.join(format!("{name}.{}", source.extension));
        let io_err = |source| OmniError::Io { path: path.clone(), source };
        std::fs::create_dir_all(&dir).map_err(io_err)?;
        let deadline = tokio::time::Instant::now() + DOWNLOAD_TIMEOUT;
        let response = tokio::time::timeout_at(
            deadline,
            self.http.get(&source.url).header(reqwest::header::ACCEPT_ENCODING, "identity").send(),
        )
        .await
        .map_err(|_| OmniError::AudioTimeout("response headers"))?
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| OmniError::Http(err.without_url()))?;
        if response.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(OmniError::Response("audio server returned an unsolicited partial response".into()));
        }
        tracing::debug!(song = key, headers_ms = started.elapsed().as_secs_f64() * 1000.0, "playback download started");
        // Each writer owns its partial file, including when a second player shares this cache.
        let (partial, writer) = loop {
            let id = NEXT_PARTIAL_ID.fetch_add(1, Ordering::Relaxed);
            let partial = dir.join(format!("{name}.{}.{id}.part", std::process::id()));
            match File::create_new(&partial) {
                Ok(file) => break (partial, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(io_err(error)),
            }
        };
        let reader = match File::open(&partial) {
            Ok(file) => file,
            Err(error) => {
                drop(writer);
                let _ = std::fs::remove_file(&partial);
                return Err(io_err(error));
            }
        };
        let download = Download::new(reader, response.content_length());
        let resource = RangeResource::from_response(self.http.clone(), &response);
        let ranges = resource.clone().map(|resource| resource.start(partial.clone(), download.clone()));
        let (progress, progress_signal) = watch::channel(());
        let transfer = AudioTransfer {
            input: AudioInput { path: path.clone(), download: Some(download.clone()) },
            demand: watch::Sender::new(DownloadDemand::default()),
            progress: progress_signal,
        };
        let lease = transfer.acquire(load);
        let demand = transfer.demand.clone();
        let owner = Arc::downgrade(shared);
        let preview = source.preview;
        let key = key.to_owned();
        tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                _ = access.changed.changed() => Err(OmniError::CacheMoving),
                () = wait_until_unused(demand.clone()) => Err(OmniError::AudioCancelled),
                result = write_download(response, writer, &download, &key, &path, started, deadline, resource.as_ref(), &progress) => result,
            };
            if let Some(ranges) = ranges {
                ranges.abort();
                if let Err(err) = ranges.await
                    && !err.is_cancelled()
                {
                    tracing::warn!(error = &err as &dyn std::error::Error, "audio range worker stopped");
                }
            }
            let result = result.and_then(|()| {
                std::fs::rename(&partial, &path).map_err(|source| OmniError::Io { path: path.clone(), source })
            });
            if let Err(error) = &result {
                if matches!(error, OmniError::CacheMoving | OmniError::AudioCancelled) {
                    tracing::debug!(song = key, "audio download cancelled");
                } else {
                    tracing::error!(song = key, error = error as &dyn std::error::Error, "audio download failed");
                }
                if let Err(err) = std::fs::remove_file(&partial) {
                    tracing::warn!(error = &err as &dyn std::error::Error, "cannot remove incomplete audio");
                }
            }
            let complete = result.is_ok();
            download.finish(result.map_err(|error| folia_store::error_chain(&error)));
            progress.send_replace(());
            drop(access);
            drop(download);
            // The decoder owns its own reader. Keep no open file for a finished
            // transfer in the URL cache. A retry may already have replaced us.
            if let Some(shared) = owner.upgrade() {
                let mut entry = shared.lock().await;
                if let Some(current) = &mut entry.input
                    && current.demand.same_channel(&demand)
                {
                    if complete && preview {
                        current.input.download = None;
                    } else {
                        entry.input = None;
                        if !complete && !demand.borrow().stopping {
                            entry.source = None;
                        }
                    }
                }
            }
        });
        Ok((transfer, lease))
    }
}

fn failed_key(failed: &[PathBuf], key: &str) -> bool {
    failed.iter().any(|path| {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem == key || stem.strip_suffix("-preview") == Some(key))
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Load {
    Prefetch,
    Stream,
    ScopedStream,
    Complete,
}

impl Load {
    fn is_stream(self) -> bool {
        matches!(self, Self::Stream | Self::ScopedStream)
    }
}

fn playable_prefix(path: &std::path::Path) -> u64 {
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default();
    if ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("aac") {
        COMPRESSED_PREFIX
    } else {
        PLAYABLE_PREFIX
    }
}

async fn ready(transfer: &AudioTransfer, load: Load) -> Result<AudioInput, OmniError> {
    let input = &transfer.input;
    if let Some(download) = &input.download {
        let mut progress = transfer.progress.clone();
        let prefix = playable_prefix(&input.path);
        let mut closed = false;
        loop {
            let (bytes, done, error) = download.progress();
            if let Some(error) = error {
                return Err(OmniError::Response(error));
            }
            if done || load == Load::Prefetch || (load.is_stream() && bytes >= prefix) {
                break;
            }
            if closed {
                return Err(OmniError::Response("audio transfer ended unexpectedly".into()));
            }
            closed = progress.changed().await.is_err();
        }
    }
    Ok(input.clone())
}

async fn write_download(
    mut response: reqwest::Response,
    mut file: File,
    download: &Download,
    key: &str,
    path: &std::path::Path,
    started: Instant,
    mut deadline: tokio::time::Instant,
    resource: Option<&RangeResource>,
    progress: &watch::Sender<()>,
) -> Result<(), OmniError> {
    let expected = response.content_length();
    let io_err = |source| OmniError::Io { path: path.to_owned(), source };
    let mut bytes = 0_u64;
    let prefix = playable_prefix(path);
    let mut retries = RECONNECT_ATTEMPTS;
    loop {
        let interrupted = match tokio::time::timeout_at(deadline, response.chunk()).await {
            Ok(Ok(Some(chunk))) => {
                if chunk.is_empty() {
                    continue;
                }
                let end = bytes + chunk.len() as u64;
                if expected.is_some_and(|length| end > length) {
                    return Err(OmniError::Response("audio response exceeds its declared size".into()));
                }
                if bytes == 0 {
                    tracing::debug!(song = key, first_ms = started.elapsed().as_secs_f64() * 1000.0, "playback first audio bytes");
                }
                file.write_all(&chunk).map_err(io_err)?;
                let reached_prefix = bytes < prefix && end >= prefix;
                bytes = end;
                download.publish(bytes);
                if reached_prefix {
                    progress.send_replace(());
                }
                if bytes >= prefix {
                    deadline = tokio::time::Instant::now() + DOWNLOAD_TIMEOUT;
                }
                continue;
            }
            Ok(Ok(None)) if bytes > 0 && expected.is_none_or(|length| bytes == length) => break,
            Ok(Ok(None)) => OmniError::Response("incomplete audio download".into()),
            Ok(Err(error)) => OmniError::Http(error.without_url()),
            Err(_) => OmniError::AudioTimeout(if bytes < prefix { "initial audio data" } else { "more audio data" }),
        };
        let Some(resource) = resource.filter(|_| bytes > 0 && expected.is_some_and(|length| bytes < length)) else {
            return Err(interrupted);
        };
        loop {
            if retries == 0 {
                return Err(interrupted);
            }
            retries -= 1;
            tokio::time::sleep(Duration::from_millis(250 * (RECONNECT_ATTEMPTS - retries) as u64)).await;
            match resource.resume(bytes, RECONNECT_HEADER_TIMEOUT).await {
                Ok(Some(reconnected)) => {
                    tracing::debug!(song = key, offset = bytes, "audio download reconnected at buffered byte");
                    response = reconnected;
                    deadline = tokio::time::Instant::now() + DOWNLOAD_TIMEOUT;
                    break;
                }
                Ok(None) => return Err(interrupted),
                Err(error) => tracing::debug!(song = key, error = &error as &dyn std::error::Error, "audio reconnect failed"),
            }
        }
    }
    file.flush().map_err(io_err)?;
    tracing::debug!(
        song = key,
        bytes,
        complete_ms = started.elapsed().as_secs_f64() * 1000.0,
        "playback download complete"
    );
    Ok(())
}

fn validate_extension(extension: &str) -> Result<(), OmniError> {
    if extension.is_empty() || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(OmniError::Response("invalid audio extension".into()));
    }
    Ok(())
}

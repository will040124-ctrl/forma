//! Connected music providers via folia-omni (AGPL, app crate only).
//!
//! The Omni hub needs a tokio reactor (reqwest), so it lives on a dedicated
//! thread with its own runtime; the UI talks to it over channels and never
//! blocks on network I/O. Per-provider sessions are kept by folia
//! through the OS keyring under the service name we pass.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use folia_core::{AudioInput, AudioQuality, OnlineId, Track};

pub use folia_core::AudioQuality as Quality;
pub use folia_omni::LoginState;
use folia_omni::{CachedCover, Collection, CollectionKind, LoginQr, Omni, OmniError};
use gpui::RenderImage;
use tokio::sync::Semaphore;

use crate::lyric_sources::LyricQuery;
use crate::lyrics_page::{self, LoadedLyrics};

// Keep cookies, URLs and raw service payloads inside the adapter.
pub(crate) fn issue(error: &OmniError) -> &'static str {
    match error {
        OmniError::Http(e) if e.is_timeout() => "请求超时",
        OmniError::Http(e) if e.is_connect() => "无法连接平台",
        OmniError::Http(e) if e.is_decode() => "平台响应格式异常",
        OmniError::Http(e) if e.status().is_some_and(|s| s.as_u16() == 429) => {
            "请求频繁，请稍后重试"
        }
        OmniError::Http(e) if e.status().is_some_and(|s| s.as_u16() == 403) => "平台暂未允许访问",
        OmniError::Http(_) => "网络请求失败",
        OmniError::Platform(_) => "平台未接受请求",
        OmniError::Response(_) => "平台返回异常",
        OmniError::Unavailable => "平台暂无可播放版本",
        OmniError::SubscriptionRequired => "该版本需要会员权限",
        OmniError::SignedOut => "请先登录该平台",
        OmniError::CustomSourceUnavailable => "暂无可用的音源插件",
        OmniError::CacheMoving => "正在迁移缓存",
        _ => "服务暂不可用",
    }
}
mod accounts;
mod combine;
pub(crate) mod discover;
use accounts::SourceWorker;

/// One playable online song, detached from folia's types for the UI.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct OnlineSong {
    pub provider: String,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<String>,
    pub duration: f64,
    pub cover_url: Option<String>,
}

impl OnlineSong {
    // The LX resolver needs the credits and album in addition to the platform ID.
    pub(crate) fn as_track(&self) -> Track {
        let id = OnlineId {
            provider: self.provider.clone(),
            id: self.id.clone(),
        };
        Track {
            id: id.track_id(),
            title: self.title.clone(),
            artist: Some(self.artist.clone()),
            album: Some(self.album.clone()),
            duration: self.duration,
            cover_url: self.cover_url.clone(),
            online: Some(id),
            online_info: self
                .album_id
                .as_ref()
                .map(|album_id| folia_core::OnlineTrackInfo {
                    album_id: album_id.clone(),
                    ..Default::default()
                }),
            ..Track::default()
        }
    }
}

// Both the audio cache and album directory use online IDs in file names.
// QQ Music and KuGou IDs are composite, so parsing all IDs as integers is lossy.
fn reserved_name(s: &str) -> bool {
    let first = s
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        first.as_str(),
        "" | "AUX" | "NUL" | "CON" | "PRN" | "CONIN$" | "CONOUT$"
    ) || first
        .strip_prefix("COM")
        .or_else(|| first.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

fn valid_online_id(provider: &str, id: &str) -> bool {
    matches!(provider, "netease" | "kugou" | "qq" | "qishui" | "bodian")
        && !id.is_empty()
        && id.len() <= 144
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && !reserved_name(id)
}

fn download_root(library: &std::path::Path, provider: &str, suffix: &str) -> PathBuf {
    // Keep the two existing NetEase directory names for users upgrading from 0.6.
    let name = if provider == "netease" {
        "网易云"
    } else {
        crate::music_sources::name(provider)
    };
    library.join(format!("{name}{suffix}"))
}

fn local_album_id(provider: &str, id: &str) -> String {
    if provider == "netease" {
        id.to_owned()
    } else {
        format!("{provider}:{id}")
    }
}

/// The requester supplies a track generation for every asynchronous lyric result.
#[derive(Clone, Copy)]
pub(crate) enum LyricRequest {
    Playback(u64),
    Local(u64),
    Preview { track: u64, serial: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    Daily,
    Radar,
    Playlist,
}

pub(crate) const FM_TITLE: &str = "私人漫游";

/// A shelf tile on the home card's online wall.
#[derive(Clone, Debug)]
pub struct OnlineList {
    pub name: String,
    pub count: Option<u32>,
    pub kind: ListKind,
    pub cover_key: String,
    pub cover_url: Option<String>,
}

/// Audio levels to try for a preference, best first with graceful fallback.
fn quality_chain(
    preference: AudioQuality,
    resolve: impl Fn(AudioQuality) -> AudioQuality,
) -> Vec<(AudioQuality, &'static str)> {
    use AudioQuality::*;
    // Providers often map several preferences onto the same level. Retry
    // each real level once and report the quality we actually requested.
    let mut levels = Vec::with_capacity(5);
    for requested in [Hires, Lossless, Ultra, High, Standard] {
        if requested > preference {
            continue;
        }
        let actual = resolve(requested);
        if levels.last().is_some_and(|&(last, _)| last == actual) {
            continue;
        }
        let label = match actual {
            Hires => "Hi-Res",
            Lossless => "无损",
            Ultra => "极高",
            High => "高",
            Standard => "标准",
        };
        levels.push((actual, label));
    }
    levels
}

#[test]
fn quality_fallback_skips_repeated_provider_levels_and_reports_actual_quality() {
    use AudioQuality::*;
    let limited = |q| if q >= High { High } else { Standard };
    assert_eq!(
        quality_chain(Hires, limited),
        [(High, "高"), (Standard, "标准")]
    );
    assert_eq!(quality_chain(Standard, limited), [(Standard, "标准")]);
    assert_eq!(
        quality_chain(Lossless, |q| q),
        [
            (Lossless, "无损"),
            (Ultra, "极高"),
            (High, "高"),
            (Standard, "标准"),
        ]
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceAction {
    Select,
    StartQr,
    Poll,
    CancelQr,
    Logout,
    Sync,
}

pub enum Req {
    Thumbnail(String),
    Discover {
        serial: u64,
        mode: discover::Purpose,
        providers: Vec<String>,
        round: usize,
    },
    Source {
        provider: String,
        generation: u64,
        action: SourceAction,
    },
    Plugins(crate::source_plugins::Command),
    DownloadAlbum {
        provider: String,
        id: String,
        library: PathBuf,
        quality: Quality,
    },
    DownloadTrack {
        song: OnlineSong,
        library: PathBuf,
        quality: Quality,
    },
    MoreFm {
        request: u64,
    },
    OpenCollection(String),
    Like {
        provider: String,
        id: String,
        liked: bool,
    },
    Lyrics(LyricRequest, OnlineSong),
    RemoteLyrics {
        providers: Vec<String>,
        track: u64,
        query: LyricQuery,
    },
    LyricCandidates {
        providers: Vec<String>,
        track: u64,
        serial: u64,
        query: LyricQuery,
    },
    Alternates {
        request: u64,
        song: OnlineSong,
        providers: Vec<String>,
    },
    Search {
        providers: Vec<String>,
        generation: u64,
        query: String,
    },
}

pub enum Evt {
    Thumbnail {
        url: String,
        image: Option<Arc<RenderImage>>,
    },
    Discovered {
        serial: u64,
        mode: discover::Purpose,
        page: discover::Page,
    },
    Scoped {
        generation: u64,
        event: Box<Evt>,
    },
    SignedOut,
    Plugins(crate::source_plugins::Snapshot),
    AlbumProgress(String),
    AlbumFinished {
        library: PathBuf,
        result: Result<String, String>,
    },
    TrackDownloadFinished {
        library: PathBuf,
        result: Result<String, String>,
    },
    Ready,
    Qr(LoginQr),
    State(LoginState),
    Error(String),
    Account {
        nickname: String,
        vip: bool,
    },
    AccountChanged,
    Home {
        sync_note: String,
        daily: Vec<OnlineSong>,
        fm: Vec<OnlineSong>,
        lists: Vec<OnlineList>,
    },
    MoreFm {
        request: u64,
        result: Result<Vec<OnlineSong>, String>,
    },
    LikedIds(std::collections::HashSet<String>),
    LikeResult {
        id: String,
        liked: bool,
        ok: bool,
    },
    Songs {
        key: String,
        songs: Result<Vec<OnlineSong>, String>,
    },
    Cover {
        key: String,
        url: String,
        image: Arc<RenderImage>,
    },
    AudioReady {
        request: u64,
        input: AudioInput,
        duration: f64,
        title: String,
        artist: String,
        quality: String,
        preview: bool,
        provider: String,
        id: String,
    },
    PlaybackError {
        request: u64,
        message: String,
    },
    PlaybackCover {
        request: u64,
        image: Arc<RenderImage>,
        palette: [u32; 3],
    },
    Lyrics {
        request: LyricRequest,
        result: Result<Option<LoadedLyrics>, String>,
    },
    LyricCandidates {
        track: u64,
        serial: u64,
        results: Result<Vec<OnlineSong>, String>,
    },
    Alternates {
        request: u64,
        songs: Vec<OnlineSong>,
    },
    Search {
        provider: String,
        levels: Vec<Quality>,
        generation: u64,
        results: Result<Vec<OnlineSong>, String>,
    },
}

pub struct PlaybackRequest {
    pub lyric_providers: Vec<String>,
    pub request: u64,
    pub song: OnlineSong,
    pub quality: AudioQuality,
    pub next_source: tokio::sync::watch::Receiver<Option<OnlineId>>,
}

pub enum PlaybackControl {
    Play(PlaybackRequest),
    Cancel,
}

// Both queues must be able to wake the same worker. In particular, a
// restored online queue can start playback without opening a source page.
pub struct RequestSender<T> {
    queue: mpsc::Sender<T>,
    wake: mpsc::SyncSender<()>,
}

impl<T> RequestSender<T> {
    pub fn send(&self, request: T) -> Result<(), mpsc::SendError<T>> {
        self.queue.send(request)?;
        // One pending wake is enough. Once started the receiver is dropped.
        let _ = self.wake.try_send(());
        Ok(())
    }
}

pub struct Worker {
    pub playback: RequestSender<PlaybackControl>,
    pub tx: RequestSender<Req>,
    pub rx: mpsc::Receiver<Evt>,
}

impl Worker {
    fn channels(
        tx: mpsc::Sender<Req>,
        playback: mpsc::Sender<PlaybackControl>,
        rx: mpsc::Receiver<Evt>,
    ) -> (Self, mpsc::Receiver<()>) {
        let (wake, start) = mpsc::sync_channel(1);
        let worker = Self {
            tx: RequestSender { queue: tx, wake: wake.clone() },
            playback: RequestSender { queue: playback, wake },
            rx,
        };
        (worker, start)
    }

    #[cfg(test)]
    pub fn fixture(tx: mpsc::Sender<Req>, playback: mpsc::Sender<PlaybackControl>, rx: mpsc::Receiver<Evt>) -> Self {
        Self::channels(tx, playback, rx).0
    }
}

#[test]
fn either_queue_can_start_the_online_worker() {
    for play_first in [true, false] {
        let (tx, requests) = mpsc::channel();
        let (playback, controls) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (worker, start) = Worker::channels(tx, playback, rx);
        assert!(start.try_recv().is_err());
        if play_first {
            worker.playback.send(PlaybackControl::Cancel).unwrap();
        } else {
            worker.tx.send(Req::Thumbnail("cover".into())).unwrap();
        }
        start.try_recv().unwrap();
        drop(start);
        worker.playback.send(PlaybackControl::Cancel).unwrap();
        worker.tx.send(Req::Thumbnail("next".into())).unwrap();
        assert_eq!(controls.try_iter().count(), if play_first { 2 } else { 1 });
        assert_eq!(requests.try_iter().count(), if play_first { 1 } else { 2 });
    }
}

fn song(t: &Track) -> Option<OnlineSong> {
    let online = t.online.as_ref()?;
    if !valid_online_id(&online.provider, &online.id) {
        return None;
    }
    Some(OnlineSong {
        provider: online.provider.clone(),
        id: online.id.clone(),
        title: t.title.clone(),
        artist: t.artist.clone().unwrap_or_default(),
        album_id: t
            .online_info
            .as_ref()
            .map(|info| info.album_id.clone())
            .filter(|id| !id.is_empty()),
        album: t.album.clone().unwrap_or_default(),
        duration: t.duration,
        cover_url: t.cover_url.clone(),
    })
}

// The home card and later batches must agree on which tracks are playable.
// Cross-batch deduplication belongs to the live queue, not the account worker.
fn fm_songs(tracks: &[Track]) -> Vec<OnlineSong> {
    let mut seen = std::collections::HashSet::new();
    tracks
        .iter()
        .filter_map(|track| {
            let online = track.online.as_ref()?;
            let id = online.id.parse::<u64>().ok()?;
            if online.provider != "netease" || id == 0 || !seen.insert(id) {
                return None;
            }
            song(track)
        })
        .collect()
}

async fn fetch_fm(omni: &Omni) -> Result<Vec<OnlineSong>, String> {
    // PersonalFm is a feed; fetching its detail yields just the next batch.
    let fm = Collection {
        provider: "netease".into(),
        id: "personal_fm".into(),
        kind: CollectionKind::PersonalFm,
        name: FM_TITLE.into(),
        cover_url: None,
        track_count: None,
        creator: None,
        description: None,
        owned: false,
    };
    match tokio::time::timeout(Duration::from_secs(8), omni.collection_detail(&fm)).await {
        Ok(Ok(detail)) => Ok(fm_songs(&detail.tracks)),
        Ok(Err(OmniError::SignedOut)) => Err("请重新登录网易云音乐后继续私人漫游".into()),
        Ok(Err(_)) => Err("私人漫游暂时无法获取新歌".into()),
        Err(_) => Err("私人漫游加载超时".into()),
    }
}

#[test]
fn fm_batch_preserves_order_skips_bad_ids_and_allows_unknown_duration() {
    let track = |provider: &str, id: &str, title: &str| Track {
        online: Some(OnlineId {
            provider: provider.into(),
            id: id.into(),
        }),
        title: title.into(),
        ..Default::default()
    };
    let songs = fm_songs(&[
        Track::default(),
        track("netease", "0", "invalid"),
        track("netease", "", "missing"),
        track("netease", "99", "first"),
        track("netease", "99", "duplicate"),
        track("other", "12", "foreign"),
        track("netease", "12", "second"),
    ]);
    assert_eq!(songs.len(), 2);
    assert_eq!(songs[0].title, "first");
    assert_eq!(songs[1].title, "second");
    assert!(fm_songs(&[]).is_empty());
}

fn normalize_key(text: &str) -> String {
    text.chars()
        .flat_map(|c| c.to_lowercase())
        .filter(|c| {
            c.is_alphanumeric() || matches!(c, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}')
        })
        .collect()
}

async fn send_lyrics(
    omni: &Omni,
    etx: &mpsc::Sender<Evt>,
    request: LyricRequest,
    song: &OnlineSong,
) {
    let result = combine::read_lyrics(omni, song).await;
    let _ = etx.send(Evt::Lyrics { request, result });
}

fn lyric_title_match(expected: &str, got: &str) -> u8 {
    if !expected.is_empty() && expected == got {
        0
    } else if !expected.is_empty()
        && !got.is_empty()
        && (got.contains(expected) || expected.contains(got))
    {
        1
    } else {
        2
    }
}

// A partial title alone can select unrelated lyrics for an untagged file.
// Keep fuzzy candidates available in the manual version picker.
fn automatic_lyric_match(title: &str, artist: &str, candidate: &str, performer: &str) -> bool {
    match lyric_title_match(title, &normalize_key(candidate)) {
        0 => true,
        1 => !artist.is_empty() && lyric_title_match(artist, &normalize_key(performer)) < 2,
        _ => false,
    }
}

#[test]
fn partial_lyric_titles_need_a_matching_artist_for_automatic_selection() {
    assert!(!automatic_lyric_match(
        "静音播放测试",
        "",
        "静音播放",
        "某歌手"
    ));
    assert!(!automatic_lyric_match(
        "longsong", "artist", "Song", "someone"
    ));
    assert!(automatic_lyric_match(
        "longsong",
        "",
        "Long Song",
        "someone"
    ));
    assert!(automatic_lyric_match(
        "longsonglive",
        "artist",
        "Long Song",
        "Artist"
    ));
}

async fn fetch_playback(omni: &Omni, etx: &mpsc::Sender<Evt>, playback: &PlaybackRequest) {
    let PlaybackRequest {
        request,
        song,
        quality,
        next_source,
        ..
    } = playback;
    if !valid_online_id(&song.provider, &song.id) {
        let _ = etx.send(Evt::PlaybackError {
            request: *request,
            message: "无法识别歌曲的音源或曲目编号".into(),
        });
        return;
    }
    let track = song.as_track();
    let mut chosen = None;
    let mut problem = "获取音频失败";
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    // Prefer the requested quality and a full song over a restricted preview.
    for (resolved, label) in
        quality_chain(*quality, |q| omni.resolve_audio_quality(&song.provider, q))
    {
        let attempt =
            tokio::time::timeout_at(deadline, omni.prepare_scoped_track_audio(&track, resolved))
                .await;
        match attempt {
            Err(_) => {
                problem = "音频请求超时";
                break;
            }
            Ok(Err(error)) => {
                problem = issue(&error);
                if matches!(error, OmniError::SignedOut | OmniError::CacheMoving) {
                    break;
                }
            }
            Ok(Ok((input, lease))) => {
                let preview = input
                    .path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with("-preview"));
                chosen = Some((input, lease, label, preview));
                if !preview {
                    break;
                }
            }
        }
    }
    let Some((input, lease, label, preview)) = chosen else {
        let _ = etx.send(Evt::PlaybackError {
            request: *request,
            message: format!(
                "{} · {problem} · {}",
                crate::catalog::short(&song.provider),
                song.title
            ),
        });
        return;
    };
    let buffering = input
        .download
        .as_ref()
        .is_some_and(|download| !download.progress().1);
    let delivered = etx
        .send(Evt::AudioReady {
            request: *request,
            input,
            duration: song.duration,
            title: song.title.clone(),
            artist: song.artist.clone(),
            quality: label.to_owned(),
            preview,
            provider: song.provider.clone(),
            id: song.id.clone(),
        })
        .is_ok();
    if !delivered {
        return;
    }
    // Keep the stream lease alive until the playback actor cancels the request.
    let _lease = lease;
    let mut next_source = next_source.clone();
    // Cached files don't need a head start. Keep the debounce below so a
    // burst of skips still resolves only the final successor.
    if buffering {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    loop {
        let next = next_source.borrow_and_update().clone();
        if let Some(next) = next.filter(|n| valid_online_id(&n.provider, &n.id)) {
            let prefetch = async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let quality = omni.resolve_audio_quality(&next.provider, *quality);
                let track = Track {
                    online: Some(next),
                    ..Track::default()
                };
                if omni.audio_is_prefetched(&track, quality) {
                    return;
                }
                let _ = tokio::time::timeout(
                    Duration::from_secs(4),
                    omni.prefetch_track_audio_source(&track, quality),
                )
                .await;
            };
            tokio::select! {
                biased;
                changed = next_source.changed() => {
                    if changed.is_err() { break; }
                    continue;
                }
                () = prefetch => {}
            }
        }
        if next_source.changed().await.is_err() {
            break;
        }
    }
}

async fn download_album(
    omni: &Omni,
    provider: &str,
    id: &str,
    library: &std::path::Path,
    quality: Quality,
    tx: &mpsc::Sender<Evt>,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    use forma_library::{AlbumEntry, AlbumManifest};
    use std::fs;

    if !valid_online_id(provider, id) {
        return Err("无效的音源或专辑编号".into());
    }
    let album = omni
        .album(&OnlineId {
            provider: provider.into(),
            id: id.into(),
        })
        .await
        .map_err(|_| "无法获取该音源的专辑信息")?;
    if album.provider != provider {
        return Err("专辑音源不匹配".into());
    }
    let detail = omni
        .collection_detail(&album)
        .await
        .map_err(|_| "获取专辑曲目失败")?;
    if detail.tracks.iter().any(|t| {
        t.online.as_ref().is_none_or(|online| {
            online.provider != provider || !valid_online_id(provider, &online.id)
        })
    }) {
        return Err("专辑中的曲目音源或编号无效".into());
    }
    let total = detail.tracks.len();
    if total == 0
        || album
            .track_count
            .is_some_and(|count| count as usize > total)
    {
        return Err("未取得完整专辑曲目列表".into());
    }
    let root = download_root(library, provider, "专辑");
    fs::create_dir_all(&root)?;
    let dest = root.join(id);
    let id = local_album_id(provider, id);
    if dest.exists() {
        let manifest: AlbumManifest =
            serde_json::from_slice(&fs::read(dest.join("forma-album.json"))?)?;
        if manifest.id == id
            && manifest.tracks.len() == total
            && manifest
                .tracks
                .iter()
                .zip(&detail.tracks)
                .all(|(entry, track)| {
                    track
                        .online
                        .as_ref()
                        .is_some_and(|song| song.id == entry.id)
                        && std::path::Path::new(&entry.file)
                            .file_name()
                            .is_some_and(|name| name == entry.file.as_str())
                        && dest.join(&entry.file).is_file()
                })
        {
            return Ok(format!("《{}》已在本地曲库", album.name));
        }
        return Err("现有专辑目录与在线曲目不一致，已保留原文件".into());
    }
    let stage = tempfile::Builder::new()
        .prefix(".album-")
        .tempdir_in(&root)?;
    let mut entries = Vec::with_capacity(total);
    let mut album_cover_bytes: Option<Vec<u8>> = None;
    if let Some(url) = album
        .cover_url
        .as_ref()
        .or_else(|| detail.tracks.iter().find_map(|t| t.cover_url.as_ref()))
    {
        if let Ok(Ok(cover)) = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            omni.fetch_cover(url, 1024),
        )
        .await
            && let Ok(bytes) = fs::read(&*cover)
        {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let _ = img.save(stage.path().join("cover.png"));
            }
            album_cover_bytes = Some(bytes);
        }
    }
    let mut skipped_preview = 0usize;
    for (index, track) in detail.tracks.iter().enumerate() {
        let _ = tx.send(Evt::AlbumProgress(format!(
            "《{}》  {}/{} · {}",
            album.name,
            index + 1,
            total,
            track.title
        )));
        let online = track.online.as_ref().ok_or("曲目缺少在线 ID")?;
        let mut chosen = None;
        for (resolved, _) in
            quality_chain(quality, |q| omni.resolve_audio_quality(&online.provider, q))
        {
            if let Ok(path) = omni.fetch_track_audio(track, resolved).await {
                let preview = path
                    .file_stem()
                    .is_some_and(|n| n.to_string_lossy().ends_with("-preview"));
                chosen = Some((path, preview));
                if !preview {
                    break;
                }
            }
        }
        let Some((source, preview)) = chosen else {
            skipped_preview += 1;
            continue;
        };
        if preview {
            skipped_preview += 1;
            continue;
        }
        let ext = source
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "flac" | "wav" | "mp3" | "m4a" | "aac" | "ogg" | "opus" | "alac"
        ) {
            skipped_preview += 1;
            continue;
        }
        let title: String = track
            .title
            .chars()
            .take(65)
            .map(|c| {
                if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let stem = format!("{:03} - {}", entries.len() + 1, title);
        let file = format!("{stem}.{ext}");
        let local = stage.path().join(&file);
        fs::copy(source, &local)?;
        forma_audio::probe(&local)
            .map_err(|e| format!("《{}》音频无法读取：{e:?}", track.title))?;
        let _ = forma_library::embed_track_metadata(
            &local,
            Some(&track.title),
            track.artist.as_deref(),
            Some(&album.name),
            album_cover_bytes.as_deref(),
        );
        save_online_lyrics_if_missing(omni, &online.provider, &online.id, stage.path(), &stem)
            .await;
        entries.push(AlbumEntry {
            id: online.id.clone(),
            file,
            title: track.title.clone(),
            artist: track.artist.clone().unwrap_or_default(),
        });
    }
    if entries.is_empty() {
        return Err("该专辑仅提供试听，暂无完整音轨可下载".into());
    }
    let downloaded = entries.len();
    let manifest = AlbumManifest {
        id,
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
        tracks: entries,
    };
    fs::write(
        stage.path().join("forma-album.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    fs::rename(stage.path(), dest)?;
    if skipped_preview > 0 {
        Ok(format!(
            "《{}》已入库 · {} 首（跳过 {} 首试听）",
            manifest.name, downloaded, skipped_preview
        ))
    } else {
        Ok(format!(
            "《{}》已加入本地曲库 · {} 首",
            manifest.name, downloaded
        ))
    }
}

fn format_lrc_lines(lyrics: &folia_core::Lyrics) -> String {
    let mut out = String::new();
    for line in &lyrics.lines {
        let total_ms = (line.start.max(0.0) * 1000.0).round() as u64;
        let mins = total_ms / 60_000;
        let secs = (total_ms % 60_000) / 1000;
        let cs = (total_ms % 1000) / 10;
        out.push_str(&format!("[{mins:02}:{secs:02}.{cs:02}]{}\n", line.text));
    }
    out
}

async fn save_online_lyrics_if_missing(
    omni: &folia_omni::Omni,
    provider: &str,
    id: &str,
    dir: &std::path::Path,
    stem: &str,
) {
    let lrc_path = dir.join(format!("{stem}.lrc"));
    if lrc_path.is_file() {
        return;
    }
    if let Ok(Ok(Some(lyrics))) = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        omni.fetch_lyrics(&OnlineId {
            provider: provider.to_string(),
            id: id.to_string(),
        }),
    )
    .await
    {
        let lrc_text = format_lrc_lines(&lyrics);
        if !lrc_text.is_empty() {
            let _ = std::fs::write(lrc_path, lrc_text);
        }
    }
}

async fn download_track(
    omni: &Omni,
    song: &OnlineSong,
    library: &std::path::Path,
    quality: Quality,
    tx: &mpsc::Sender<Evt>,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    use std::fs;

    let _ = tx.send(Evt::AlbumProgress(format!("正在下载《{}》…", song.title)));
    if !valid_online_id(&song.provider, &song.id) {
        return Err("无效的音源或曲目编号".into());
    }
    let track = song.as_track();
    let mut chosen = None;
    for (resolved, label) in
        quality_chain(quality, |q| omni.resolve_audio_quality(&song.provider, q))
    {
        if let Ok(path) = omni.fetch_track_audio(&track, resolved).await {
            let preview = path
                .file_stem()
                .is_some_and(|n| n.to_string_lossy().ends_with("-preview"));
            chosen = Some((path, preview, label));
            if !preview {
                break;
            }
        }
    }
    let Some((source, preview, label)) = chosen else {
        return Err(format!("《{}》下载失败：所选音质不可用", song.title).into());
    };
    if preview {
        return Err(format!("《{}》仅提供试听，无法下载完整版", song.title).into());
    }
    let ext = source
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "flac" | "wav" | "mp3" | "m4a" | "aac" | "ogg" | "opus" | "alac"
    ) {
        return Err(format!("《{}》音频格式暂不支持：{ext}", song.title).into());
    }

    let sanitize = |s: &str, max_len: usize| -> String {
        s.chars()
            .take(max_len)
            .map(|c| {
                if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect()
    };
    let clean_artist = sanitize(&song.artist, 40);
    let clean_title = sanitize(&song.title, 65);
    let stem = if clean_artist.is_empty() {
        clean_title
    } else {
        format!("{clean_artist} - {clean_title}")
    };
    let stem = stem.trim_end_matches([' ', '.']);
    if reserved_name(stem) || stem.starts_with("..") {
        return Err("无效的歌曲文件名".into());
    }
    let dir = download_root(library, &song.provider, "单曲");
    fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("{stem}.{ext}"));
    let cover_bytes = if let Some(url) = song.cover_url.as_deref().filter(|u| !u.is_empty()) {
        match tokio::time::timeout(
            std::time::Duration::from_secs(6),
            omni.fetch_cover(url, 1024),
        )
        .await
        {
            Ok(Ok(cached)) => fs::read(&*cached).ok(),
            _ => None,
        }
    } else {
        None
    };
    if dest.is_file() {
        save_online_lyrics_if_missing(omni, &song.provider, &song.id, &dir, &stem).await;
        // Backfill missing embedded cover/tags on previously downloaded singles.
        if forma_library::cover_rgba(&dest, 64).is_none()
            && let Some(bytes) = cover_bytes.as_deref()
        {
            let embedded = forma_library::embed_track_metadata(
                &dest,
                Some(&song.title),
                Some(&song.artist),
                Some(&song.album),
                Some(bytes),
            );
            if embedded.is_err()
                && let Ok(img) = image::load_from_memory(bytes)
            {
                let _ = img.to_rgb8().save(dir.join(format!("{stem}.jpg")));
            }
            return Ok(format!("《{}》已在本地曲库（已补全高清封面）", song.title));
        }
        return Ok(format!("《{}》已在本地曲库", song.title));
    }
    let temp = dir.join(format!(".tmp-{stem}.{ext}"));
    fs::copy(&source, &temp)?;
    if let Err(err) = forma_audio::probe(&temp) {
        let _ = fs::remove_file(&temp);
        return Err(format!("《{}》音频无法读取：{err:?}", song.title).into());
    }
    let embed_ok = forma_library::embed_track_metadata(
        &temp,
        Some(&song.title),
        Some(&song.artist),
        Some(&song.album),
        cover_bytes.as_deref(),
    )
    .is_ok();
    fs::rename(&temp, &dest)?;
    if !embed_ok
        && let Some(bytes) = cover_bytes.as_deref()
        && let Ok(img) = image::load_from_memory(bytes)
    {
        let _ = img.to_rgb8().save(dir.join(format!("{stem}.jpg")));
    }

    save_online_lyrics_if_missing(omni, &song.provider, &song.id, &dir, &stem).await;

    Ok(format!("已下载《{}》（{label}）", song.title))
}

async fn decode_cover<T: Send + 'static>(
    cover: CachedCover,
    decoders: &Arc<Semaphore>,
    decode: impl FnOnce(&std::path::Path) -> Option<T> + Send + 'static,
) -> Option<T> {
    let permit = decoders.clone().acquire_owned().await.ok()?;
    tokio::task::spawn_blocking(move || {
        // Keep both the permit and the disk cache lease until decoding ends,
        // even if a rapid track switch cancels the waiting request.
        let _permit = permit;
        decode(&cover)
    })
    .await
    .ok()
    .flatten()
}

async fn fetch_playback_cover(
    omni: &Omni,
    etx: &mpsc::Sender<Evt>,
    playback: &PlaybackRequest,
    cover_decoders: &Arc<Semaphore>,
) {
    if let Some(url) = &playback.song.cover_url {
        if let Ok(cover) = omni.fetch_cover(url, 512).await
            && let Some((image, palette)) = decode_cover(cover, cover_decoders, |path| {
                crate::visual::load_cover_file_palette(path, 512)
            })
            .await
        {
            let _ = etx.send(Evt::PlaybackCover {
                request: playback.request,
                image,
                palette,
            });
        }
    }
}

pub fn spawn(cache_dir: PathBuf, initial_providers: Vec<String>, plugins_dir: PathBuf) -> Worker {
    let (tx, rx) = mpsc::channel();
    let (playback, playback_rx) = mpsc::channel::<PlaybackControl>();
    let (etx, erx) = mpsc::channel();
    let (worker, start) = Worker::channels(tx, playback, erx);
    std::thread::spawn(move || {
        // Restore accounts and plugins eagerly, including their error paths.
        // For a local-only listener, wait without polling or loading HTTP,
        // TLS, JavaScript and the asynchronous executor.
        if matches!(plugins_dir.try_exists(), Ok(false))
            && initial_providers.iter().all(|id| {
                matches!(Omni::has_saved_session("forma-hifi", id), Ok(false))
            })
        {
            let _ = etx.send(Evt::Scoped { generation: 0, event: Box::new(Evt::SignedOut) });
            if start.recv().is_err() {
                return;
            }
        }
        drop(start);
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = etx.send(Evt::Error(e.to_string()));
                return;
            }
        };
        let omni = match Omni::new(cache_dir, "forma-hifi".to_string()) {
            Ok(o) => Arc::new(o),
            Err(_) => {
                let _ = etx.send(Evt::Error("在线服务初始化失败".into()));
                return;
            }
        };
        let plugins = crate::source_plugins::start(omni.clone(), plugins_dir, etx.clone());
        let _ = etx.send(Evt::Ready);
        let cover_decoders = Arc::new(Semaphore::new(2));

        // Playback dispatch stays independent of homepage/search/playlist work.
        let playback_omni = omni.clone();
        let playback_events = etx.clone();
        let playback_cover_decoders = cover_decoders.clone();
        let runtime = rt.handle().clone();
        std::thread::spawn(move || {
            let mut previous: Option<tokio::task::JoinHandle<()>> = None;
            while let Ok(mut control) = playback_rx.recv() {
                for newer in playback_rx.try_iter() {
                    control = newer;
                }
                if let Some(task) = previous.take() {
                    task.abort();
                }
                let PlaybackControl::Play(request) = control else {
                    continue;
                };
                let omni = playback_omni.clone();
                let etx = playback_events.clone();
                let cover_decoders = playback_cover_decoders.clone();
                previous = Some(runtime.spawn(async move {
                    tokio::join!(
                        fetch_playback(&omni, &etx, &request),
                        fetch_playback_cover(&omni, &etx, &request, &cover_decoders),
                        combine::best_lyrics(
                            omni.clone(),
                            etx.clone(),
                            LyricRequest::Playback(request.request),
                            LyricQuery::from(&request.song),
                            request.lyric_providers.clone(),
                            Some(&request.song)
                        ),
                    );
                }));
            }
            if let Some(task) = previous {
                task.abort();
            }
        });

        let mut sources = SourceWorker::new(omni.clone(), etx.clone(), cover_decoders.clone());
        let mut pending_search: Option<tokio::task::JoinHandle<()>> = None;
        let mut pending_fm: Option<tokio::task::JoinHandle<()>> = None;
        let mut browse: Option<tokio::task::JoinHandle<()>> = None;
        let mut pending_alternates: Option<tokio::task::JoinHandle<()>> = None;
        let mut pending_local: Option<tokio::task::JoinHandle<()>> = None;
        let mut pending_candidates: Option<tokio::task::JoinHandle<()>> = None;
        for provider in initial_providers.iter().skip(1) {
            if crate::music_sources::find(provider).is_some() {
                let _ = omni.restore_session(provider);
            }
        }
        sources.handle(
            &rt,
            initial_providers.first().cloned().unwrap_or_default(),
            0,
            SourceAction::Select,
        );

        while let Ok(req) = rx.recv() {
            match req {
                Req::Thumbnail(url) => {
                    let omni = omni.clone();
                    let tx = etx.clone();
                    let decoders = cover_decoders.clone();
                    rt.spawn(async move {
                        let fetch = async {
                            let cover = omni.fetch_cover(&url, 64).await.ok()?;
                            decode_cover(cover, &decoders, |path| {
                                crate::visual::load_cover_file(path, 64)
                            })
                            .await
                        };
                        let image = tokio::time::timeout(Duration::from_secs(7), fetch)
                            .await
                            .ok()
                            .flatten();
                        let _ = tx.send(Evt::Thumbnail { url, image });
                    });
                }
                Req::Plugins(command) => {
                    if plugins.send(command).is_err() {
                        let _ = etx.send(Evt::Error("音源插件服务不可用".into()));
                    }
                }
                Req::Source {
                    provider,
                    generation,
                    action,
                } => {
                    let changed = sources.provider() != provider || action == SourceAction::Logout;
                    if sources.handle(&rt, provider, generation, action) && changed {
                        if let Some(task) = pending_fm.take() {
                            task.abort();
                        }
                        if let Some(task) = pending_search.take() {
                            task.abort();
                        }
                    }
                }
                Req::Discover {
                    serial,
                    mode,
                    providers,
                    round,
                } => {
                    let pending = if mode == discover::Purpose::Tail {
                        &mut pending_fm
                    } else {
                        &mut browse
                    };
                    if let Some(task) = pending.take() {
                        task.abort();
                    }
                    let omni = omni.clone();
                    let tx = etx.clone();
                    *pending = Some(rt.spawn(async move {
                        let page = discover::fetch(omni, providers, round, mode.clone()).await;
                        let _ = tx.send(Evt::Discovered { serial, mode, page });
                    }));
                }
                Req::MoreFm { request } => {
                    if sources.provider() != "netease" {
                        let _ = etx.send(Evt::MoreFm {
                            request,
                            result: Err("私人漫游仅支持网易云音乐".into()),
                        });
                        continue;
                    }
                    if let Some(task) = pending_fm.take() {
                        task.abort();
                    }
                    let omni = omni.clone();
                    let tx = etx.clone();
                    pending_fm = Some(rt.spawn(async move {
                        let result = fetch_fm(&omni).await;
                        let _ = tx.send(Evt::MoreFm { request, result });
                    }));
                }
                Req::DownloadAlbum {
                    provider,
                    id,
                    library,
                    quality,
                } => {
                    let omni = omni.clone();
                    let tx = etx.clone();
                    rt.spawn(async move {
                        let result = download_album(&omni, &provider, &id, &library, quality, &tx)
                            .await
                            .map_err(|e| e.to_string());
                        let _ = tx.send(Evt::AlbumFinished { library, result });
                    });
                }
                Req::DownloadTrack {
                    song,
                    library,
                    quality,
                } => {
                    let omni = omni.clone();
                    let tx = etx.clone();
                    rt.spawn(async move {
                        let result = download_track(&omni, &song, &library, quality, &tx)
                            .await
                            .map_err(|e| e.to_string());
                        let _ = tx.send(Evt::TrackDownloadFinished { library, result });
                    });
                }
                Req::OpenCollection(key) => sources.open_collection(&rt, key),
                Req::Like {
                    provider,
                    id,
                    liked,
                } => sources.like(&rt, provider, id, liked),
                Req::Lyrics(request, song) => {
                    let omni = omni.clone();
                    let etx = etx.clone();
                    rt.spawn(async move {
                        send_lyrics(&omni, &etx, request, &song).await;
                    });
                }
                Req::Search {
                    generation,
                    providers,
                    query,
                } => {
                    if let Some(job) = pending_search.take() {
                        job.abort();
                    }
                    pending_search = Some(rt.spawn(combine::search(
                        omni.clone(),
                        etx.clone(),
                        providers,
                        generation,
                        query,
                    )));
                }
                Req::RemoteLyrics {
                    track,
                    providers,
                    query,
                } => {
                    if let Some(job) = pending_local.take() {
                        job.abort();
                    }
                    pending_local = Some(rt.spawn(combine::best_lyrics(
                        omni.clone(),
                        etx.clone(),
                        LyricRequest::Local(track),
                        query,
                        providers,
                        None,
                    )));
                }
                Req::LyricCandidates {
                    track,
                    serial,
                    providers,
                    query,
                } => {
                    if let Some(job) = pending_candidates.take() {
                        job.abort();
                    }
                    let omni = omni.clone();
                    let tx = etx.clone();
                    pending_candidates = Some(rt.spawn(async move {
                        let mut results = combine::candidates(omni, providers, &query).await;
                        if let Ok(list) = &mut results {
                            list.truncate(12);
                        }
                        let _ = tx.send(Evt::LyricCandidates {
                            track,
                            serial,
                            results,
                        });
                    }));
                }
                Req::Alternates {
                    request,
                    song,
                    providers,
                } => {
                    if let Some(job) = pending_alternates.take() {
                        job.abort();
                    }
                    let omni = omni.clone();
                    let tx = etx.clone();
                    pending_alternates = Some(rt.spawn(async move {
                        let songs = combine::candidates(omni, providers, &LyricQuery::from(&song))
                            .await
                            .unwrap_or_default();
                        let _ = tx.send(Evt::Alternates { request, songs });
                    }));
                }
            }
        }
    });
    worker
}

/// Render QR modules to RGBA (quiet zone included) for GPUI.
/// `None` for browser sign-in codes, which carry no matrix.
pub fn qr_image(qr: &LoginQr, scale: usize, quiet: usize) -> Option<Arc<RenderImage>> {
    if qr.width == 0 || qr.modules.len() < qr.width * qr.width {
        return None;
    }
    let modules = qr.width + quiet * 2;
    let side = (modules * scale) as u32;
    let side_usize = side as usize;
    let mut rgba = vec![255u8; side_usize * side_usize * 4];
    for y in 0..qr.width {
        for x in 0..qr.width {
            if qr.dark(x, y) {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let i = (py * side_usize + px) * 4;
                        rgba[i] = 11;
                        rgba[i + 1] = 13;
                        rgba[i + 2] = 16;
                    }
                }
            }
        }
    }
    let buffer = image::RgbaImage::from_raw(side, side, rgba).expect("qr size mismatch");
    let frames: smallvec::SmallVec<[image::Frame; 1]> = vec![image::Frame::new(buffer)].into();
    Some(Arc::new(RenderImage::new(frames)))
}

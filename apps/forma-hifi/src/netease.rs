//! NetEase Cloud Music via folia-omni (AGPL, app crate only).
//!
//! The Omni hub needs a tokio reactor (reqwest), so it lives on a dedicated
//! thread with its own runtime; the UI talks to it over channels and never
//! blocks on network I/O. Sessions (MUSIC_U/__csrf) are persisted by folia
//! through the OS keyring under the service name we pass.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use folia_core::{AudioInput, AudioQuality, OnlineId, Track};

pub use folia_core::AudioQuality as Quality;
use folia_omni::{CachedCover, Collection, LoginQr, Omni};
pub use folia_omni::LoginState;
use gpui::RenderImage;
use tokio::sync::Semaphore;

use crate::lyric_sources::LyricQuery;
use crate::lyrics_page::{self, LoadedLyrics};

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

/// A shelf tile on the home card's online wall.
#[derive(Clone, Debug)]
pub struct OnlineList {
    /// Index into the worker's cached collections (playlists only).
    pub index: usize,
    pub name: String,
    pub count: Option<u32>,
    pub kind: ListKind,
    pub cover_key: String,
    pub cover_url: Option<String>,
}

/// Audio levels to try for a preference, best first with graceful fallback.
fn quality_chain(pref: AudioQuality) -> Vec<(AudioQuality, &'static str)> {
    use AudioQuality::*;
    match pref {
        Standard => vec![(Standard, "标准")],
        High => vec![(High, "高"), (Standard, "标准")],
        Lossless => vec![(Lossless, "无损"), (High, "高"), (Standard, "标准")],
        Ultra => vec![(Ultra, "极高"), (Lossless, "无损"), (High, "高"), (Standard, "标准")],
        Hires => vec![
            (Hires, "Hi-Res"),
            (Ultra, "极高"),
            (Lossless, "无损"),
            (High, "高"),
            (Standard, "标准"),
        ],
    }
}

pub enum Req {
    DownloadAlbum { id: String, library: PathBuf, quality: Quality },
    DownloadTrack { song: OnlineSong, library: PathBuf, quality: Quality },
    StartQr,
    Poll,
    Logout,
    Sync,
    OpenCollection(usize),
    Like { provider: String, id: String, liked: bool },
    Lyrics(LyricRequest, OnlineSong),
    RemoteLyrics { track: u64, query: LyricQuery },
    LyricCandidates { track: u64, serial: u64, query: LyricQuery },
    Search { generation: u64, query: String },
}

pub enum Evt {
    AlbumProgress(String),
    AlbumFinished { library: PathBuf, result: Result<String, String> },
    TrackDownloadFinished { library: PathBuf, result: Result<String, String> },
    Ready,
    Qr(LoginQr),
    State(LoginState),
    Error(String),
    Account {
        nickname: String,
        vip: bool,
    },
    Home {
        daily: Vec<OnlineSong>,
        fm: Vec<OnlineSong>,
        lists: Vec<OnlineList>,
    },
    LikedIds(std::collections::HashSet<String>),
    LikeResult {
        id: String,
        liked: bool,
        ok: bool,
    },
    Songs {
        index: usize,
        title: String,
        songs: Vec<OnlineSong>,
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
    PlaybackError { request: u64, message: String },
    PlaybackCover { request: u64, image: Arc<RenderImage>, palette: [u32; 3] },
    Lyrics {
        request: LyricRequest,
        result: Result<Option<LoadedLyrics>, String>,
    },
    LyricCandidates {
        track: u64,
        serial: u64,
        results: Result<Vec<OnlineSong>, String>,
    },
    Search {
        generation: u64,
        results: Result<Vec<OnlineSong>, String>,
    },
}

pub struct PlaybackRequest {
    pub request: u64,
    pub song: OnlineSong,
    pub quality: AudioQuality,
    pub next_source: tokio::sync::watch::Receiver<Option<OnlineId>>,
}

pub enum PlaybackControl {
    Play(PlaybackRequest),
    Cancel,
}

pub struct Worker {
    pub playback: mpsc::Sender<PlaybackControl>,
    pub tx: mpsc::Sender<Req>,
    pub rx: mpsc::Receiver<Evt>,
}

fn song(t: &Track) -> Option<OnlineSong> {
    let online = t.online.as_ref()?;
    Some(OnlineSong {
        provider: online.provider.clone(),
        id: online.id.clone(),
        title: t.title.clone(),
        artist: t.artist.clone().unwrap_or_default(),
        album_id: t.online_info.as_ref().map(|info| info.album_id.clone()).filter(|id| !id.is_empty()),
        album: t.album.clone().unwrap_or_default(),
        duration: t.duration,
        cover_url: t.cover_url.clone(),
    })
}

fn sync_home(
    omni: &Arc<Omni>,
    rt: &tokio::runtime::Runtime,
    cache: &mut Vec<Collection>,
    etx: &mpsc::Sender<Evt>,
    cover_decoders: &Arc<Semaphore>,
) {
    let account = rt.block_on(omni.account("netease")).ok().flatten();
    if let Some(a) = &account {
        let _ = etx.send(Evt::Account {
            nickname: a.nickname.clone(),
            vip: a.vip,
        });
    }

    cache.clear();
    let mut lists: Vec<OnlineList> = Vec::new();
    let mut want: Vec<(String, String)> = Vec::new();

    let mut collections: Vec<Collection> = Vec::new();
    if let Some(a) = &account {
        if let Ok(v) = rt.block_on(omni.user_playlists("netease", &a.id)) {
            collections.extend(v);
        }
    }
    let feed = rt.block_on(omni.radio_feed("netease", 12)).ok();
    let daily = feed
        .as_ref()
        .map(|f| f.daily_songs.clone())
        .unwrap_or_default();
    let fm = feed
        .as_ref()
        .map(|f| f.personal_fm.clone())
        .unwrap_or_default();
    if let Some(f) = &feed {
        collections.extend(f.recommended.clone());
    }

    if !daily.is_empty() {
        lists.push(OnlineList {
            index: usize::MAX,
            name: "每日推荐".into(),
            count: Some(daily.len() as u32),
            kind: ListKind::Daily,
            cover_key: "daily".into(),
            cover_url: daily[0].cover_url.clone(),
        });
        if let Some(u) = daily[0].cover_url.clone() {
            want.push(("daily".into(), u));
        }
    }
    if !fm.is_empty() {
        let n = fm.len() as u32;
        lists.push(OnlineList {
            index: usize::MAX,
            name: "私人雷达".into(),
            count: Some(n),
            kind: ListKind::Radar,
            cover_key: "radar".into(),
            cover_url: fm[0].cover_url.clone(),
        });
        if let Some(u) = fm[0].cover_url.clone() {
            want.push(("radar".into(), u));
        }
    }
    for c in collections.iter() {
        let idx = cache.len();
        cache.push(c.clone());
        lists.push(OnlineList {
            index: idx,
            name: c.name.clone(),
            count: c.track_count,
            kind: ListKind::Playlist,
            cover_key: format!("list:{}", c.id),
            cover_url: c.cover_url.clone(),
        });
        if let Some(u) = c.cover_url.clone() {
            want.push((format!("list:{}", c.id), u));
        }
    }

    let _ = etx.send(Evt::Home {
        daily: daily.iter().filter_map(song).collect(),
        fm: fm.iter().filter_map(song).collect(),
        lists,
    });

    if let Ok(Some(ids)) = rt.block_on(omni.liked_song_ids("netease")) {
        let _ = etx.send(Evt::LikedIds(ids.into_iter().collect()));
    }

    let omni = omni.clone();
    let etx = etx.clone();
    let cover_decoders = cover_decoders.clone();
    rt.spawn(async move {
        for (key, url) in want.into_iter().take(32) {
            if let Ok(cover) = omni.fetch_cover(&url, 256).await
                && let Some(image) = decode_cover(cover, &cover_decoders, |path| {
                    crate::visual::load_cover_file(path, 256)
                }).await {
                let _ = etx.send(Evt::Cover { key, url, image });
            }
        }
    });
}

fn normalize_key(text: &str) -> String {
    text.chars()
        .flat_map(|c| c.to_lowercase())
        .filter(|c| c.is_alphanumeric() || matches!(c, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}'))
        .collect()
}

async fn send_lyrics(
    omni: &Omni,
    etx: &mpsc::Sender<Evt>,
    request: LyricRequest,
    song: &OnlineSong,
) {
    let id = OnlineId { provider: song.provider.clone(), id: song.id.clone() };
    let result = match tokio::time::timeout(std::time::Duration::from_secs(8), omni.fetch_lyrics(&id)).await {
        Ok(Ok(lyrics)) => Ok(lyrics.map(lyrics_page::from_parsed)
            .filter(|lyrics| lyrics.lines.iter().any(|line| !line.text.trim().is_empty()))),
        Ok(Err(_)) => Err("获取歌词失败，请重试".into()),
        Err(_) => Err("获取歌词超时，请重试".into()),
    };
    let _ = etx.send(Evt::Lyrics { request, result });
}

fn lyric_title_match(expected: &str, got: &str) -> u8 {
    if !expected.is_empty() && expected == got {
        0
    } else if !expected.is_empty() && !got.is_empty() && (got.contains(expected) || expected.contains(got)) {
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
    assert!(!automatic_lyric_match("静音播放测试", "", "静音播放", "某歌手"));
    assert!(!automatic_lyric_match("longsong", "artist", "Song", "someone"));
    assert!(automatic_lyric_match("longsong", "", "Long Song", "someone"));
    assert!(automatic_lyric_match("longsonglive", "artist", "Long Song", "Artist"));
}

async fn lyric_candidates(omni: &Omni, query: &LyricQuery) -> Result<Vec<OnlineSong>, String> {
    let search = format!("{} {}", query.title, query.artist);
    let page = match tokio::time::timeout(
        std::time::Duration::from_secs(8),
        omni.search("netease", search.trim(), 16, 0),
    ).await {
        Ok(Ok(page)) => page,
        Ok(Err(_)) => return Err("搜索歌词版本失败，请重试".into()),
        Err(_) => return Err("搜索歌词版本超时，请重试".into()),
    };
    let title = normalize_key(&query.title);
    let artist = normalize_key(&query.artist);
    let mut seen = std::collections::HashSet::new();
    let mut candidates: Vec<_> = page.items.iter().filter_map(song)
        .filter(|song| seen.insert((song.provider.clone(), song.id.clone())))
        .collect();
    candidates.sort_by_key(|song| {
        let artist_match = artist.is_empty() || lyric_title_match(&artist, &normalize_key(&song.artist)) < 2;
        let duration_delta = if query.duration > 0.0 && song.duration > 0.0 {
            ((song.duration - query.duration).abs() * 1000.0) as u64
        } else {
            u64::MAX
        };
        (lyric_title_match(&title, &normalize_key(&song.title)), !artist_match, duration_delta)
    });
    candidates.truncate(8);
    Ok(candidates)
}

async fn fetch_playback(omni: &Omni, etx: &mpsc::Sender<Evt>, playback: &PlaybackRequest) {
    let PlaybackRequest { request, song, quality, next_source } = playback;
    let id = OnlineId { provider: song.provider.clone(), id: song.id.clone() };
    let track = Track { online: Some(id), ..Track::default() };
    let mut chosen = None;
    // Prefer the requested quality and a full song over a restricted preview.
    for (preference, label) in quality_chain(*quality) {
        let resolved = omni.resolve_audio_quality(&song.provider, preference);
        if let Ok((input, lease)) = omni.prepare_scoped_track_audio(&track, resolved).await {
            let preview = input.path.file_stem().and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with("-preview"));
            chosen = Some((input, lease, label, preview));
            if !preview { break; }
        }
    }
    let Some((input, lease, label, preview)) = chosen else {
        let _ = etx.send(Evt::PlaybackError {
            request: *request,
            message: format!("获取音频失败：{}", song.title),
        });
        return;
    };
    let delivered = etx.send(Evt::AudioReady {
        request: *request,
        input,
        duration: song.duration,
        title: song.title.clone(),
        artist: song.artist.clone(),
        quality: label.to_owned(),
        preview,
        provider: song.provider.clone(),
        id: song.id.clone(),
    }).is_ok();
    if !delivered {
        return;
    }
    // Keep the stream lease alive until the playback actor cancels the request.
    let _lease = lease;
    let mut next_source = next_source.clone();
    // Let the current stream fill its buffer before resolving the successor's address.
    tokio::time::sleep(Duration::from_secs(2)).await;
    loop {
        let next = next_source.borrow_and_update().clone();
        if let Some(next) = next {
            let prefetch = async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let quality = omni.resolve_audio_quality(&next.provider, *quality);
                let track = Track { online: Some(next), ..Track::default() };
                let _ = tokio::time::timeout(
                    Duration::from_secs(4),
                    omni.prefetch_track_audio_source(&track, quality),
                ).await;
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
    omni: &Omni, id: &str, library: &std::path::Path, quality: Quality, tx: &mpsc::Sender<Evt>,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    use forma_library::{AlbumEntry, AlbumManifest};
    use std::fs;

    let id = id.parse::<u64>()?.to_string();
    let album = omni.album(&OnlineId { provider: "netease".into(), id: id.clone() }).await?;
    let detail = omni.collection_detail(&album).await?;
    let total = detail.tracks.len();
    if total == 0 || album.track_count.is_some_and(|count| count as usize > total) {
        return Err("未取得完整专辑曲目列表".into());
    }
    let root = library.join("网易云专辑");
    fs::create_dir_all(&root)?;
    let dest = root.join(&id);
    if dest.exists() {
        let manifest: AlbumManifest = serde_json::from_slice(&fs::read(dest.join("forma-album.json"))?)?;
        if manifest.id == id && manifest.tracks.len() == total
            && manifest.tracks.iter().zip(&detail.tracks).all(|(entry, track)|
                track.online.as_ref().is_some_and(|song| song.id == entry.id)
                && std::path::Path::new(&entry.file).file_name().is_some_and(|name| name == entry.file.as_str())
                && dest.join(&entry.file).is_file()) {
            return Ok(format!("《{}》已在本地曲库", album.name));
        }
        return Err("现有专辑目录与在线曲目不一致，已保留原文件".into());
    }
    let stage = tempfile::Builder::new().prefix(".album-").tempdir_in(&root)?;
    let mut entries = Vec::with_capacity(total);
    let mut album_cover_bytes: Option<Vec<u8>> = None;
    if let Some(url) = album.cover_url.as_ref().or_else(|| detail.tracks.iter().find_map(|t| t.cover_url.as_ref())) {
        if let Ok(Ok(cover)) = tokio::time::timeout(
            std::time::Duration::from_secs(6),
            omni.fetch_cover(url, 1024),
        ).await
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
        let _ = tx.send(Evt::AlbumProgress(format!("《{}》  {}/{} · {}", album.name, index + 1, total, track.title)));
        let online = track.online.as_ref().ok_or("曲目缺少网易云 ID")?;
        let mut chosen = None;
        for (preference, _) in quality_chain(quality) {
            if let Ok(path) = omni.fetch_track_audio(track, omni.resolve_audio_quality(&online.provider, preference)).await {
                let preview = path.file_name().is_some_and(|n| n.to_string_lossy().contains("preview"));
                chosen = Some((path, preview));
                if !preview { break; }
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
        let ext = source.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "flac"|"wav"|"mp3"|"m4a"|"aac"|"ogg"|"opus"|"alac") {
            skipped_preview += 1;
            continue;
        }
        let title: String = track.title.chars().take(65).map(|c|
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
        let stem = format!("{:03} - {}", entries.len() + 1, title);
        let file = format!("{stem}.{ext}");
        let local = stage.path().join(&file);
        fs::copy(source, &local)?;
        forma_audio::probe(&local).map_err(|e| format!("《{}》音频无法读取：{e:?}", track.title))?;
        let _ = forma_library::embed_track_metadata(
            &local,
            Some(&track.title),
            track.artist.as_deref(),
            Some(&album.name),
            album_cover_bytes.as_deref(),
        );
        save_online_lyrics_if_missing(omni, &online.provider, &online.id, stage.path(), &stem).await;
        entries.push(AlbumEntry { id: online.id.clone(), file, title: track.title.clone(),
            artist: track.artist.clone().unwrap_or_default() });
    }
    if entries.is_empty() {
        return Err("该专辑仅提供试听，暂无完整音轨可下载".into());
    }
    let downloaded = entries.len();
    let manifest = AlbumManifest { id, name: album.name, artist: album.creator.unwrap_or_else(||
        detail.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" / ")),
        published: detail.published, tracks: entries };
    fs::write(stage.path().join("forma-album.json"), serde_json::to_vec_pretty(&manifest)?)?;
    fs::rename(stage.path(), dest)?;
    if skipped_preview > 0 {
        Ok(format!("《{}》已入库 · {} 首（跳过 {} 首试听）", manifest.name, downloaded, skipped_preview))
    } else {
        Ok(format!("《{}》已加入本地曲库 · {} 首", manifest.name, downloaded))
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
    let track = Track {
        title: song.title.clone(),
        artist: Some(song.artist.clone()),
        album: Some(song.album.clone()),
        duration: song.duration,
        cover_url: song.cover_url.clone(),
        online: Some(OnlineId { provider: song.provider.clone(), id: song.id.clone() }),
        ..Track::default()
    };
    let mut chosen = None;
    for (preference, label) in quality_chain(quality) {
        if let Ok(path) = omni.fetch_track_audio(&track, omni.resolve_audio_quality(&song.provider, preference)).await {
            let preview = path.file_name().is_some_and(|n| n.to_string_lossy().contains("preview"));
            chosen = Some((path, preview, label));
            if !preview { break; }
        }
    }
    let Some((source, preview, label)) = chosen else {
        return Err(format!("《{}》下载失败：所选音质不可用", song.title).into());
    };
    if preview {
        return Err(format!("《{}》仅提供试听，无法下载完整版", song.title).into());
    }
    let ext = source.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(), "flac"|"wav"|"mp3"|"m4a"|"aac"|"ogg"|"opus"|"alac") {
        return Err(format!("《{}》音频格式暂不支持：{ext}", song.title).into());
    }

    let sanitize = |s: &str, max_len: usize| -> String {
        s.chars()
            .take(max_len)
            .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
            .collect()
    };
    let clean_artist = sanitize(&song.artist, 40);
    let clean_title = sanitize(&song.title, 65);
    let stem = if clean_artist.is_empty() {
        clean_title
    } else {
        format!("{clean_artist} - {clean_title}")
    };
    let dir = library.join("网易云单曲");
    fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("{stem}.{ext}"));
    let cover_bytes = if let Some(url) = song.cover_url.as_deref().filter(|u| !u.is_empty()) {
        match tokio::time::timeout(
            std::time::Duration::from_secs(6),
            omni.fetch_cover(url, 1024),
        ).await {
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
    }).await.ok().flatten()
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
            }).await {
            let _ = etx.send(Evt::PlaybackCover { request: playback.request, image, palette });
        }
    }
}

pub fn spawn(cache_dir: PathBuf) -> Worker {
    let (tx, rx) = mpsc::channel();
    let (playback, playback_rx) = mpsc::channel::<PlaybackControl>();
    let (etx, erx) = mpsc::channel();
    std::thread::spawn(move || {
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
            Err(e) => {
                let _ = etx.send(Evt::Error(format!("{e:?}")));
                return;
            }
        };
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
                if let Some(task) = previous.take() { task.abort(); }
                let PlaybackControl::Play(request) = control else { continue; };
                let omni = playback_omni.clone();
                let etx = playback_events.clone();
                let cover_decoders = playback_cover_decoders.clone();
                previous = Some(runtime.spawn(async move {
                    tokio::join!(
                        fetch_playback(&omni, &etx, &request),
                        fetch_playback_cover(&omni, &etx, &request, &cover_decoders),
                        send_lyrics(&omni, &etx, LyricRequest::Playback(request.request), &request.song),
                    );
                }));
            }
            if let Some(task) = previous { task.abort(); }
        });

        let mut cache: Vec<Collection> = Vec::new();
        let mut key: Option<String> = None;
        let mut pending_search: Option<tokio::task::JoinHandle<()>> = None;

        // A session from a previous run restores the whole online wall.
        if omni.restore_session("netease").unwrap_or(false) {
            sync_home(&omni, &rt, &mut cache, &etx, &cover_decoders);
        }

        while let Ok(req) = rx.recv() {
            match req {
                Req::StartQr => match rt.block_on(omni.login_qr("netease")) {
                    Ok(qr) => {
                        key = Some(qr.key.clone());
                        let _ = etx.send(Evt::Qr(qr));
                    }
                    Err(e) => {
                        let _ = etx.send(Evt::Error(format!("{e:?}")));
                    }
                },
                Req::Poll => {
                    if let Some(k) = &key {
                        match rt.block_on(omni.check_login("netease", k)) {
                            Ok(state) => {
                                let confirmed = matches!(state, LoginState::Confirmed);
                                let _ = etx.send(Evt::State(state));
                                if confirmed {
                                    let _ = omni.save_session("netease");
                                    sync_home(&omni, &rt, &mut cache, &etx, &cover_decoders);
                                }
                            }
                            Err(e) => {
                                let _ = etx.send(Evt::Error(format!("{e:?}")));
                            }
                        }
                    }
                }
                Req::Logout => {
                    let _ = rt.block_on(omni.logout("netease"));
                    key = None;
                    cache.clear();
                }
                Req::Sync => sync_home(&omni, &rt, &mut cache, &etx, &cover_decoders),
                Req::DownloadAlbum { id, library, quality } => {
                    let omni = omni.clone();
                    let tx = etx.clone();
                    rt.spawn(async move {
                        let result = download_album(&omni, &id, &library, quality, &tx).await
                            .map_err(|e| e.to_string());
                        let _ = tx.send(Evt::AlbumFinished { library, result });
                    });
                }
                Req::DownloadTrack { song, library, quality } => {
                    let omni = omni.clone();
                    let tx = etx.clone();
                    rt.spawn(async move {
                        let result = download_track(&omni, &song, &library, quality, &tx).await
                            .map_err(|e| e.to_string());
                        let _ = tx.send(Evt::TrackDownloadFinished { library, result });
                    });
                }
                Req::OpenCollection(idx) => {
                    if let Some(c) = cache.get(idx).cloned() {
                        match rt.block_on(omni.collection_detail(&c)) {
                            Ok(detail) => {
                                let _ = etx.send(Evt::Songs {
                                    index: idx,
                                    title: c.name.clone(),
                                    songs: detail.tracks.iter().filter_map(song).collect(),
                                });
                            }
                            Err(e) => {
                                let _ = etx.send(Evt::Error(format!("打开歌单失败：{e:?}")));
                            }
                        }
                    }
                }
                Req::Like { provider, id, liked } => {
                    let omni = omni.clone();
                    let etx = etx.clone();
                    rt.spawn(async move {
                        let song_id = OnlineId { provider, id: id.clone() };
                        let ok = omni.like_song(&song_id, liked).await.is_ok();
                        let _ = etx.send(Evt::LikeResult { id, liked, ok });
                    });
                }
                Req::Lyrics(request, song) => {
                    let omni = omni.clone();
                    let etx = etx.clone();
                    rt.spawn(async move {
                        send_lyrics(&omni, &etx, request, &song).await;
                    });
                }
                Req::Search { generation, query } => {
                    if let Some(task) = pending_search.take() {
                        task.abort();
                    }
                    let omni = omni.clone();
                    let etx = etx.clone();
                    pending_search = Some(rt.spawn(async move {
                        let results = match tokio::time::timeout(
                            std::time::Duration::from_secs(8),
                            omni.search("netease", &query, 24, 0),
                        ).await {
                            Ok(Ok(page)) => Ok(page.items.iter().filter_map(song).collect()),
                            Ok(Err(_)) => Err("在线搜索失败，重试".to_owned()),
                            Err(_) => Err("在线搜索超时，重试".to_owned()),
                        };
                        let _ = etx.send(Evt::Search { generation, results });
                    }));
                }
                Req::RemoteLyrics { track, query } => {
                    let omni = omni.clone();
                    let etx = etx.clone();
                    rt.spawn(async move {
                        let request = LyricRequest::Local(track);
                        let expected = normalize_key(&query.title);
                        let artist = normalize_key(&query.artist);
                        match lyric_candidates(&omni, &query).await {
                            Ok(candidates) => {
                                let matched = candidates.into_iter().find(|song| {
                                    automatic_lyric_match(&expected, &artist, &song.title, &song.artist)
                                });
                                if let Some(song) = matched {
                                    send_lyrics(&omni, &etx, request, &song).await;
                                } else {
                                    let _ = etx.send(Evt::Lyrics { request, result: Ok(None) });
                                }
                            }
                            Err(error) => { let _ = etx.send(Evt::Lyrics { request, result: Err(error) }); }
                        }
                    });
                }
                Req::LyricCandidates { track, serial, query } => {
                    let omni = omni.clone();
                    let etx = etx.clone();
                    rt.spawn(async move {
                        let results = lyric_candidates(&omni, &query).await;
                        let _ = etx.send(Evt::LyricCandidates { track, serial, results });
                    });
                }

            }
        }
    });
    Worker { playback, tx, rx: erx }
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

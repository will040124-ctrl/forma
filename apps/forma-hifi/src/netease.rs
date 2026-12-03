//! NetEase Cloud Music via folia-omni (AGPL, app crate only).
//!
//! The Omni hub needs a tokio reactor (reqwest), so it lives on a dedicated
//! thread with its own runtime; the UI talks to it over channels and never
//! blocks on network I/O. Sessions (MUSIC_U/__csrf) are persisted by folia
//! through the OS keyring under the service name we pass.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;

use folia_core::{AudioQuality, OnlineId, Track};

pub use folia_core::AudioQuality as Quality;
use folia_omni::{Collection, LoginQr, Omni};
pub use folia_omni::LoginState;
use gpui::RenderImage;

/// One playable online song, detached from folia's types for the UI.
#[derive(Clone, Debug)]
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

/// Word timing for the folia-style lyric stage.
#[derive(Clone, Debug)]
pub struct OnlineLyricWord {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct OnlineLyricLine {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<OnlineLyricWord>,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    /// TTML background voice carried by this line (pre-chorus whispers etc.).
    pub background: Vec<OnlineLyricWord>,
    pub is_chorus: bool,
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
        other => vec![(other, "高"), (Standard, "标准")],
    }
}

pub enum Req {
    DownloadAlbum { id: String, library: PathBuf, quality: Quality },
    StartQr,
    Poll,
    Logout,
    Sync,
    OpenCollection(usize),
    Lyrics(u64, OnlineSong),
    /// Match online lyrics for a local track by title + artist.
    RemoteLyrics { title: String, artist: String },
    Search { generation: u64, query: String },
}

pub enum Evt {
    AlbumProgress(String),
    AlbumFinished { library: PathBuf, result: Result<String, String> },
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
    Songs {
        index: usize,
        title: String,
        songs: Vec<OnlineSong>,
    },
    Cover {
        key: String,
        path: PathBuf,
    },
    AudioReady {
        request: u64,
        path: PathBuf,
        title: String,
        artist: String,
        quality: String,
        preview: bool,
        provider: String,
        id: String,
    },
    PlaybackError { request: u64, message: String },
    PlaybackCover { request: u64, path: PathBuf },
    Lyrics {
        request: Option<u64>,
        key: String,
        word_timed: bool,
        lines: Vec<OnlineLyricLine>,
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
}

pub struct Worker {
    pub playback: mpsc::Sender<PlaybackRequest>,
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
    for c in collections.iter().take(10) {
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

    let omni = omni.clone();
    let etx = etx.clone();
    rt.spawn(async move {
        for (key, url) in want.into_iter().take(12) {
            if let Ok(path) = omni.fetch_cover(&url, 256).await {
                let _ = etx.send(Evt::Cover { key, path: path.to_path_buf() });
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
    request: Option<u64>,
    key: &str,
    song: &OnlineSong,
) {
    let id = OnlineId {
        provider: song.provider.clone(),
        id: song.id.clone(),
    };
    let fetched = omni.fetch_lyrics(&id).await.ok().flatten();
    let (word_timed, lines) = match fetched {
        Some(lyrics) => (
            lyrics.word_timed,
            lyrics
                .lines
                .iter()
                .map(|line| OnlineLyricLine {
                    start: line.start,
                    end: line.end,
                    text: line.text.clone(),
                    words: line
                        .words
                        .iter()
                        .map(|w| OnlineLyricWord {
                            start: w.start,
                            end: w.end,
                            text: w.text.clone(),
                        })
                        .collect(),
                    translation: line.translation.clone(),
                    romanization: line.romanization.clone(),
                    background: line
                        .background_vocals
                        .iter()
                        .flat_map(|bg| {
                            if bg.words.is_empty() {
                                vec![OnlineLyricWord {
                                    start: bg.start,
                                    end: bg.end,
                                    text: bg.text.clone(),
                                }]
                            } else {
                                bg.words
                                    .iter()
                                    .map(|w| OnlineLyricWord {
                                        start: w.start,
                                        end: w.end,
                                        text: w.text.clone(),
                                    })
                                    .collect()
                            }
                        })
                        .collect(),
                    is_chorus: line.is_chorus,
                })
                .collect(),
        ),
        None => (false, Vec::new()),
    };
    let _ = etx.send(Evt::Lyrics {
        request,
        key: key.to_string(),
        word_timed,
        lines,
    });
}

async fn fetch_playback(omni: &Omni, etx: &mpsc::Sender<Evt>, playback: &PlaybackRequest) {
    let PlaybackRequest { request, song, quality } = playback;
    let id = OnlineId { provider: song.provider.clone(), id: song.id.clone() };
    let mut chosen = None;
    // Prefer the requested quality and a full song over a restricted preview.
    for (preference, label) in quality_chain(*quality) {
        let resolved = omni.resolve_audio_quality(&song.provider, preference);
        if let Ok(path) = omni.fetch_audio(&id, resolved).await {
            let preview = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains("preview"));
            chosen = Some((path, label, preview));
            if !preview { break; }
        }
    }
    let Some((path, label, preview)) = chosen else {
        let _ = etx.send(Evt::PlaybackError {
            request: *request,
            message: format!("获取音频失败：{}", song.title),
        });
        return;
    };
    let _ = etx.send(Evt::AudioReady {
        request: *request,
        path,
        title: song.title.clone(),
        artist: song.artist.clone(),
        quality: label.to_owned(),
        preview,
        provider: song.provider.clone(),
        id: song.id.clone(),
    });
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
    if let Some(url) = album.cover_url.as_ref().or_else(|| detail.tracks.iter().find_map(|t| t.cover_url.as_ref())) {
        let cover = omni.fetch_cover(url, 1024).await?;
        image::load_from_memory(&fs::read(&*cover)?)?.save(stage.path().join("cover.png"))?;
    }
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
            return Err(format!("《{}》下载失败：所选音质不可用", track.title).into());
        };
        if preview {
            return Err(format!("《{}》仅提供试听，整张专辑尚未入库", track.title).into());
        }
        let ext = source.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "flac"|"wav"|"mp3"|"m4a"|"aac"|"ogg"|"opus"|"alac") {
            return Err(format!("《{}》的音频格式暂不支持：{ext}", track.title).into());
        }
        let title: String = track.title.chars().take(65).map(|c|
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
        let file = format!("{:03} - {}.{ext}", index + 1, title);
        let local = stage.path().join(&file);
        fs::copy(source, &local)?;
        forma_audio::probe(&local).map_err(|e| format!("《{}》音频无法读取：{e:?}", track.title))?;
        entries.push(AlbumEntry { id: online.id.clone(), file, title: track.title.clone(),
            artist: track.artist.clone().unwrap_or_default() });
    }
    let manifest = AlbumManifest { id, name: album.name, artist: album.creator.unwrap_or_else(||
        detail.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(" / ")),
        published: detail.published, tracks: entries };
    fs::write(stage.path().join("forma-album.json"), serde_json::to_vec_pretty(&manifest)?)?;
    fs::rename(stage.path(), dest)?;
    Ok(format!("《{}》已加入本地曲库 · {} 首", manifest.name, total))
}

async fn fetch_playback_cover(omni: &Omni, etx: &mpsc::Sender<Evt>, playback: &PlaybackRequest) {
    if let Some(url) = &playback.song.cover_url {
        if let Ok(cover) = omni.fetch_cover(url, 512).await {
            let _ = etx.send(Evt::PlaybackCover { request: playback.request, path: cover.to_path_buf() });
        }
    }
}

pub fn spawn(cache_dir: PathBuf) -> Worker {
    let (tx, rx) = mpsc::channel();
    let (playback, playback_rx) = mpsc::channel::<PlaybackRequest>();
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

        // Playback dispatch stays independent of homepage/search/playlist work.
        let playback_omni = omni.clone();
        let playback_events = etx.clone();
        let runtime = rt.handle().clone();
        std::thread::spawn(move || {
            let mut previous: Option<tokio::task::JoinHandle<()>> = None;
            while let Ok(request) = playback_rx.recv() {
                if let Some(task) = previous.take() { task.abort(); }
                let omni = playback_omni.clone();
                let etx = playback_events.clone();
                previous = Some(runtime.spawn(async move {
                    tokio::join!(
                        fetch_playback(&omni, &etx, &request),
                        fetch_playback_cover(&omni, &etx, &request),
                        send_lyrics(&omni, &etx, Some(request.request), &request.song.title, &request.song),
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
            sync_home(&omni, &rt, &mut cache, &etx);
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
                                    sync_home(&omni, &rt, &mut cache, &etx);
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
                Req::Sync => sync_home(&omni, &rt, &mut cache, &etx),
                Req::DownloadAlbum { id, library, quality } => {
                    let omni = omni.clone();
                    let tx = etx.clone();
                    rt.spawn(async move {
                        let result = download_album(&omni, &id, &library, quality, &tx).await
                            .map_err(|e| e.to_string());
                        let _ = tx.send(Evt::AlbumFinished { library, result });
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
                Req::Lyrics(request, song) => {
                    let omni = omni.clone();
                    let etx = etx.clone();
                    rt.spawn(async move {
                        send_lyrics(&omni, &etx, Some(request), &song.title, &song).await;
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
                Req::RemoteLyrics { title, artist } => {
                    let query = if artist.trim().is_empty() {
                        title.clone()
                    } else {
                        format!("{title} {artist}")
                    };
                    let mut best: Option<OnlineSong> = None;
                    if let Ok(page) = rt.block_on(omni.search("netease", &query, 6, 0)) {
                        let want = normalize_key(&title);
                        best = page
                            .items
                            .iter()
                            .filter(|t| t.online.is_some())
                            .min_by_key(|t| {
                                let got = normalize_key(&t.title);
                                if got == want {
                                    0
                                } else if got.contains(&want) || want.contains(&got) {
                                    1
                                } else {
                                    2
                                }
                            })
                            .and_then(song);
                    }
                    match best {
                        Some(song) => rt.block_on(send_lyrics(&omni, &etx, None, &title, &song)),
                        None => {
                            let _ = etx.send(Evt::Lyrics {
                                request: None,
                                key: title,
                                word_timed: false,
                                lines: Vec::new(),
                            });
                        }
                    }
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
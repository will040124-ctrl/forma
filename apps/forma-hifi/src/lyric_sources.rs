//! Lyric versions and timing overrides belonging to one playback track.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lyrics_page::{self, LoadedLyrics, LyricStage};
use crate::netease::{self, LyricRequest, OnlineSong};
use crate::state::AppState;
use gpui::{Context, Window};

const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_RECORD_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const OFFSET_LIMIT_MS: i32 = 30_000;
const LYRIC_EXTENSIONS: [&str; 6] = ["lrc", "vtt", "ttml", "yrc", "qrc", "krc"];

#[derive(Clone)]
pub(crate) struct LyricQuery {
    pub title: String,
    pub artist: String,
    pub duration: f64,
}

impl From<&OnlineSong> for LyricQuery {
    fn from(song: &OnlineSong) -> Self {
        Self { title: song.title.clone(), artist: song.artist.clone(), duration: song.duration }
    }
}

#[derive(Clone)]
pub(crate) struct TrackKey(String);

impl TrackKey {
    pub fn local(path: &Path) -> Self {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        Self::hashed(b"local\0", path.as_os_str().as_encoded_bytes())
    }

    pub fn online(song: &OnlineSong) -> Self {
        let id = format!("{}\0{}", song.provider, song.id);
        Self::hashed(b"online\0", id.as_bytes())
    }

    fn hashed(prefix: &[u8], value: &[u8]) -> Self {
        let mut hash = Sha256::new();
        hash.update(prefix);
        hash.update(value);
        Self(format!("{:x}", hash.finalize()))
    }

    fn file(&self) -> io::Result<PathBuf> {
        let data = std::env::var_os("APPDATA").ok_or_else(|| io::Error::other("APPDATA is unavailable"))?;
        Ok(PathBuf::from(data).join("forma-hifi").join("lyrics").join(format!("{}.json", self.0)))
    }

    pub fn load(&self) -> io::Result<LyricPreferences> {
        let file = self.file()?;
        let bytes = match read_bounded(&file, MAX_RECORD_BYTES) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(LyricPreferences::default()),
            Err(error) => return Err(error),
        };
        let mut preferences: LyricPreferences = serde_json::from_slice(&bytes)?;
        preferences.offset_ms = preferences.offset_ms.clamp(-OFFSET_LIMIT_MS, OFFSET_LIMIT_MS);
        Ok(preferences)
    }

    pub fn save(&self, choices: &LyricPreferences) -> io::Result<()> {
        let file = self.file()?;
        let directory = file.parent().ok_or_else(|| io::Error::other("Invalid lyrics directory"))?;
        let bytes = serde_json::to_vec(choices)?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return Err(io::Error::other("Lyrics record is too large"));
        }
        fs::create_dir_all(directory)?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary.persist(file).map_err(|error| error.error)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum LyricSourceChoice {
    #[default]
    Automatic,
    Imported,
    Online,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedLyrics {
    pub label: String,
    pub lyrics: Arc<LoadedLyrics>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LyricPreferences {
    pub offset_ms: i32,
    pub choice: LyricSourceChoice,
    pub imported: Option<SavedLyrics>,
    pub online: Option<SavedLyrics>,
}

impl LyricPreferences {
    pub fn selected(&self) -> Option<&SavedLyrics> {
        match self.choice {
            LyricSourceChoice::Automatic => None,
            LyricSourceChoice::Imported => self.imported.as_ref(),
            LyricSourceChoice::Online => self.online.as_ref(),
        }
    }
}

#[derive(Default)]
pub(crate) struct LyricSources {
    pub track: u64,
    pub key: Option<TrackKey>,
    pub query: Option<LyricQuery>,
    pub preferences: LyricPreferences,
    pub automatic: Option<Arc<LoadedLyrics>>,
    pub local: bool,
    pub ready: bool,
    pub menu_open: bool,
    pub candidates: Vec<OnlineSong>,
    pub searching: bool,
    pub search_serial: u64,
    pub version_serial: u64,
    pub preview: Option<SavedLyrics>,
    pub preview_label: String,
    pub preview_loading: bool,
    pub status: Option<String>,
}

impl AppState {
    pub(crate) fn prepare_lyric_sources(
        &mut self,
        track: u64,
        key: TrackKey,
        query: LyricQuery,
        audio_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let local = audio_path.is_some();
        self.lyric_sources = LyricSources {
            track,
            key: Some(key.clone()),
            query: Some(query),
            local,
            ..LyricSources::default()
        };
        self.lyric = None;
        self.lyric_browse = None;
        self.lyric_scroll_spring.jump_to(0.0);
        self.lyrics_pending = true;
        let load = cx.background_executor().spawn(async move {
            let preferences = key.load();
            let automatic = audio_path.as_deref().and_then(forma_library::lyrics_source)
                .map(|source| lyrics_page::load(&source))
                .filter(|lyrics| !lyrics.lines.is_empty());
            (preferences, automatic)
        });
        cx.spawn(async move |weak, cx| {
            let (preferences, automatic) = load.await;
            let _ = weak.update(cx, |state, cx| {
                if state.lyric_sources.track != track || state.lyric_sources.key.is_none() {
                    return;
                }
                let sources = &mut state.lyric_sources;
                sources.ready = true;
                match preferences {
                    Ok(loaded) => sources.preferences = loaded,
                    Err(_) => sources.status = Some("无法读取这首歌的歌词设置".into()),
                }
                if local {
                    sources.automatic = automatic.map(Arc::new);
                    state.lyrics_pending = false;
                }
                state.update_lyric_stage();
                if local && state.lyric.is_none() {
                    state.request_lyrics(cx);
                }
                cx.notify();
            });
        }).detach();
    }

    pub(crate) fn update_lyric_stage(&mut self) {
        if !self.lyric_sources.ready {
            return;
        }
        let next = self.lyric_sources.current_lyrics();
        let unchanged = match (&self.lyric, &next) {
            (Some(stage), Some(lyrics)) => Arc::ptr_eq(&stage.lyrics, lyrics),
            (None, None) => true,
            _ => false,
        };
        if !unchanged {
            self.lyric = next.map(LyricStage::new);
            self.lyric_browse = None;
            self.lyric_scroll_spring.jump_to(0.0);
        }
    }

    fn save_lyric_preferences(&mut self, next: LyricPreferences, cx: &mut Context<Self>) -> bool {
        let Some(key) = &self.lyric_sources.key else { return false; };
        if !self.lyric_sources.ready {
            return false;
        }
        if key.save(&next).is_err() {
            self.lyric_sources.status = Some("无法保存这首歌的歌词设置，请重试".into());
            cx.notify();
            return false;
        }
        self.lyric_sources.preferences = next;
        self.lyric_sources.status = None;
        cx.notify();
        true
    }

    pub(crate) fn change_lyric_offset(&mut self, delta: Option<i32>, cx: &mut Context<Self>) {
        let mut next = self.lyric_sources.preferences.clone();
        let offset = delta.map_or(0, |delta| {
            next.offset_ms.saturating_add(delta).clamp(-OFFSET_LIMIT_MS, OFFSET_LIMIT_MS)
        });
        if offset != next.offset_ms {
            next.offset_ms = offset;
            if self.save_lyric_preferences(next, cx) {
                self.lyric_browse = None;
            }
        }
    }

    pub(crate) fn use_lyric_source(&mut self, choice: LyricSourceChoice, cx: &mut Context<Self>) {
        let mut next = self.lyric_sources.preferences.clone();
        if next.choice == choice {
            if choice == LyricSourceChoice::Automatic {
                self.request_lyrics(cx);
            }
            return;
        }
        next.choice = choice;
        if choice != LyricSourceChoice::Automatic && next.selected().is_none() {
            return;
        }
        if self.save_lyric_preferences(next, cx) {
            self.lyric_sources.version_serial = self.lyric_sources.version_serial.wrapping_add(1);
            self.lyric_sources.preview_loading = false;
            self.lyric_sources.preview = None;
            self.update_lyric_stage();
            if choice == LyricSourceChoice::Automatic {
                self.request_lyrics(cx);
            }
        }
    }

    pub(crate) fn search_lyric_versions(&mut self, cx: &mut Context<Self>) {
        let sources = &mut self.lyric_sources;
        let Some(query) = sources.query.clone() else { return; };
        if !sources.ready || sources.searching {
            return;
        }
        sources.search_serial = sources.search_serial.wrapping_add(1);
        sources.candidates.clear();
        let request = netease::Req::LyricCandidates {
            track: sources.track, serial: sources.search_serial, query,
        };
        sources.searching = self.netease.as_ref().is_some_and(|worker| worker.tx.send(request).is_ok());
        sources.status = (!sources.searching).then(|| "网易云暂不可用".into());
        cx.notify();
    }

    pub(crate) fn preview_lyric_version(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        let sources = &mut self.lyric_sources;
        if !sources.ready {
            return;
        }
        sources.version_serial = sources.version_serial.wrapping_add(1);
        let request = LyricRequest::Preview { track: sources.track, serial: sources.version_serial };
        sources.preview = None;
        sources.preview_label = if song.album.is_empty() {
            format!("{} · {}", song.title, song.artist)
        } else {
            format!("{} · {} · {}", song.title, song.artist, song.album)
        };
        sources.preview_loading = self.netease.as_ref().is_some_and(|worker| {
            worker.tx.send(netease::Req::Lyrics(request, song)).is_ok()
        });
        sources.status = (!sources.preview_loading).then(|| "网易云暂不可用".into());
        cx.notify();
    }

    pub(crate) fn apply_lyric_preview(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.lyric_sources.preview.clone() else { return; };
        let mut next = self.lyric_sources.preferences.clone();
        next.online = Some(preview);
        next.choice = LyricSourceChoice::Online;
        if self.save_lyric_preferences(next, cx) {
            self.lyric_sources.preview = None;
            self.update_lyric_stage();
        }
    }

    pub(crate) fn pick_lyric_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sources = &mut self.lyric_sources;
        if !sources.ready || sources.key.is_none() {
            return;
        }
        sources.version_serial = sources.version_serial.wrapping_add(1);
        sources.preview_loading = false;
        sources.preview = None;
        let (track, serial) = (sources.track, sources.version_serial);
        let selected = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true, directories: false, multiple: false, prompt: Some("选择歌词文件".into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(paths))) = selected.await else { return; };
            let Some(path) = paths.into_iter().next() else { return; };
            let imported = cx.background_executor().spawn(async move { import_file(&path) }).await;
            let _ = weak.update(cx, |state, cx| {
                let sources = &mut state.lyric_sources;
                if sources.track != track || sources.version_serial != serial || sources.key.is_none() {
                    return;
                }
                match imported {
                    Ok(imported) => {
                        let mut next = sources.preferences.clone();
                        next.imported = Some(imported);
                        next.choice = LyricSourceChoice::Imported;
                        if state.save_lyric_preferences(next, cx) {
                            state.update_lyric_stage();
                        }
                    }
                    Err(error) => { sources.status = Some(error); cx.notify(); }
                }
            });
        }).detach();
    }
}

impl LyricSources {
    pub fn current_lyrics(&self) -> Option<Arc<LoadedLyrics>> {
        self.preferences.selected().map(|saved| saved.lyrics.clone()).or_else(|| self.automatic.clone())
    }
}

pub(crate) fn import_file(path: &Path) -> Result<SavedLyrics, String> {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !LYRIC_EXTENSIONS.contains(&extension.as_str()) {
        return Err("请选择 LRC、VTT、TTML、YRC、QRC 或 KRC 文本文件".into());
    }
    let content = load_text(path).map_err(|error| {
        if error.kind() == io::ErrorKind::InvalidData {
            "歌词文件过大或编码不受支持，请使用 UTF-8 或带 BOM 的 UTF-16".to_owned()
        } else {
            "无法读取选择的歌词文件".to_owned()
        }
    })?;
    let translation = path.file_stem().and_then(|stem| stem.to_str())
        .and_then(|stem| load_text(&path.with_file_name(format!("{stem}.translation.lrc"))).ok())
        .unwrap_or_default();
    let lyric = lyrics_page::load(&forma_library::LyricSource { extension, content, translation });
    if !lyric.lines.iter().any(|line| !line.text.trim().is_empty()) {
        return Err("文件中没有可显示的歌词".into());
    }
    let label = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(SavedLyrics { label, lyrics: Arc::new(lyric) })
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "File exceeds size limit"));
    }
    Ok(bytes)
}

fn load_text(path: &Path) -> io::Result<String> {
    let bytes = read_bounded(path, MAX_IMPORT_BYTES)?;
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let little_endian = bytes[0] == 0xff;
        let data = &bytes[2..];
        if !data.len().is_multiple_of(2) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Incomplete UTF-16 code unit"));
        }
        let words: Vec<_> = data.chunks_exact(2).map(|pair| {
            let pair = [pair[0], pair[1]];
            if little_endian { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) }
        }).collect();
        String::from_utf16(&words).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    } else {
        String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

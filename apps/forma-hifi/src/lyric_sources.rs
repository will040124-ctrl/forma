//! Lyric versions and timing overrides belonging to one playback track.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::lyrics_page::{self, LoadedLyrics, LyricStage};
use crate::music_map::MadElement;
use crate::netease::{self, LyricRequest, OnlineSong};
use crate::state::AppState;
use crate::state::track_visual::SavedScene;
use gpui::{Context, Window};

use forma_library::lyrics::{MAX_LYRIC_BYTES, SIDECARS, read_text};
const MAX_RECORD_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const OFFSET_LIMIT_MS: i32 = 30_000;

#[derive(Clone)]
pub(crate) struct LyricQuery {
    pub title: String,
    pub artist: String,
    pub duration: f64,
}

impl From<&OnlineSong> for LyricQuery {
    fn from(song: &OnlineSong) -> Self {
        Self {
            title: song.title.clone(),
            artist: song.artist.clone(),
            duration: song.duration,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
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

    /// Move a recording's per-CUE choices together without changing the source.
    /// Existing target choices must never be silently replaced.
    pub(crate) fn copy_for_move(old: &Path, new: &Path, profile: &Path) -> io::Result<()> {
        let lyrics = profile.join("lyrics");
        let src = lyrics.join(format!("{}.json", Self::local(old).0));
        let dst = lyrics.join(format!("{}.json", Self::local(new).0));
        if src == dst || !src.try_exists()? {
            return Ok(());
        }
        let data = read_bounded(&src, MAX_RECORD_BYTES)?;
        let _: LyricPreferences = serde_json::from_slice(&data)?;
        if dst.try_exists()? {
            if data == read_bounded(&dst, MAX_RECORD_BYTES)? {
                return Ok(());
            }
            return Err(io::Error::other(crate::i18n::text(
                "新文件已有不同的歌词或演出设置，请核对版本",
                "The new file has different lyrics or scene settings. Check the version.",
            )));
        }
        let mut temp = tempfile::NamedTempFile::new_in(&lyrics)?;
        temp.write_all(&data)?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(&dst).map_err(|e| e.error)?;
        Ok(())
    }

    fn file(&self) -> io::Result<PathBuf> {
        let data = std::env::var_os("APPDATA")
            .ok_or_else(|| io::Error::other("APPDATA is unavailable"))?;
        Ok(PathBuf::from(data)
            .join("forma-hifi")
            .join("lyrics")
            .join(format!("{}.json", self.0)))
    }

    pub fn load(&self) -> io::Result<LyricPreferences> {
        let file = self.file()?;
        let bytes = match read_bounded(&file, MAX_RECORD_BYTES) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(LyricPreferences::default());
            }
            Err(error) => return Err(error),
        };
        let mut preferences: LyricPreferences = serde_json::from_slice(&bytes)?;
        for version in
            std::iter::once(&mut preferences.legacy).chain(preferences.versions.values_mut())
        {
            version.offset_ms = version.offset_ms.clamp(-OFFSET_LIMIT_MS, OFFSET_LIMIT_MS);
        }
        Ok(preferences)
    }

    pub fn save(&self, choices: &LyricPreferences) -> io::Result<()> {
        let file = self.file()?;
        let directory = file
            .parent()
            .ok_or_else(|| io::Error::other("Invalid lyrics directory"))?;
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
pub(crate) struct LyricVersion {
    pub offset_ms: i32,
    pub choice: LyricSourceChoice,
    pub imported: Option<SavedLyrics>,
    pub online: Option<SavedLyrics>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LyricPreferences {
    // 0.9 records had a single source per file. Keep that immutable fallback
    // for tracks the user hasn't touched yet. A whole file is a different
    // recording from CUE track zero, even if both begin at the same instant.
    #[serde(flatten)]
    legacy: LyricVersion,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    versions: std::collections::BTreeMap<u64, LyricVersion>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    mad_elements: std::collections::BTreeMap<u64, MadElement>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    scenes: std::collections::BTreeMap<u64, SavedScene>,
    // The source sidecar and imported/online versions are always recoverable.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    workshop: std::collections::BTreeMap<u64, (bool, SavedLyrics)>,
    #[serde(skip)]
    pub(crate) active_cue: Option<f64>,
}

impl LyricPreferences {
    fn source_key(&self) -> u64 {
        self.active_cue.map_or(u64::MAX, f64::to_bits)
    }

    pub(crate) fn source(&self) -> &LyricVersion {
        self.versions
            .get(&self.source_key())
            .unwrap_or(&self.legacy)
    }

    pub(crate) fn source_mut(&mut self) -> &mut LyricVersion {
        let key = self.source_key();
        self.versions
            .entry(key)
            .or_insert_with(|| self.legacy.clone())
    }

    pub(crate) fn scene(&self, cue: Option<f64>) -> Option<&SavedScene> {
        self.scenes.get(&cue.map_or(u64::MAX, f64::to_bits))
    }

    pub(crate) fn choose_scene(&mut self, cue: Option<f64>, scene: Option<SavedScene>) {
        let key = cue.map_or(u64::MAX, f64::to_bits);
        if let Some(scene) = scene {
            self.scenes.insert(key, scene);
        } else {
            self.scenes.remove(&key);
            self.choose_mad_element(cue, MadElement::Auto);
        }
    }

    fn mad_element(&self, cue: Option<f64>) -> MadElement {
        self.mad_elements
            .get(&cue.map_or(u64::MAX, f64::to_bits))
            .copied()
            .unwrap_or_default()
    }

    pub(crate) fn choose_mad_element(&mut self, cue: Option<f64>, element: MadElement) {
        let key = cue.map_or(u64::MAX, f64::to_bits);
        if element == MadElement::Auto {
            self.mad_elements.remove(&key);
        } else {
            self.mad_elements.insert(key, element);
        }
    }

    pub fn selected(&self) -> Option<&SavedLyrics> {
        if self.workshop_active() {
            return self.workshop_copy();
        }
        let source = self.source();
        match source.choice {
            LyricSourceChoice::Automatic => None,
            LyricSourceChoice::Imported => source.imported.as_ref(),
            LyricSourceChoice::Online => source.online.as_ref(),
        }
    }

    pub(crate) fn workshop_active(&self) -> bool {
        self.workshop
            .get(&self.active_cue.map_or(u64::MAX, f64::to_bits))
            .is_some_and(|p| p.0)
    }

    pub(crate) fn workshop_copy(&self) -> Option<&SavedLyrics> {
        self.workshop
            .get(&self.active_cue.map_or(u64::MAX, f64::to_bits))
            .map(|p| &p.1)
    }

    pub(crate) fn set_workshop(&mut self, draft: Option<SavedLyrics>) {
        let k = self.active_cue.map_or(u64::MAX, f64::to_bits);
        if let Some(lyrics) = draft {
            self.workshop.insert(k, (true, lyrics));
        } else if let Some(copy) = self.workshop.get_mut(&k) {
            copy.0 = false;
        }
    }
}

#[test]
fn moved_lyrics_preserve_calibration_and_refuse_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("lyrics");
    std::fs::create_dir_all(&dir).unwrap();
    let old = tmp.path().join("a.flac");
    let new = tmp.path().join("b.flac");
    let file = |p: &Path| dir.join(format!("{}.json", TrackKey::local(p).0));
    let data = br#"{"offset_ms":187}"#;
    std::fs::write(file(&old), data).unwrap();
    TrackKey::copy_for_move(&old, &new, tmp.path()).unwrap();
    TrackKey::copy_for_move(&old, &new, tmp.path()).unwrap();
    assert_eq!(std::fs::read(file(&new)).unwrap(), data);
    std::fs::write(file(&new), b"{}").unwrap();
    assert!(TrackKey::copy_for_move(&old, &new, tmp.path()).is_err());
    assert_eq!(std::fs::read(file(&new)).unwrap(), b"{}");
    assert_eq!(std::fs::read(file(&old)).unwrap(), data);
}

#[test]
fn mad_choice_is_per_cue_and_preserves_legacy_lyrics() {
    let mut prefs: LyricPreferences = serde_json::from_str(r#"{"offset_ms":-89}"#).unwrap();
    assert_eq!(prefs.mad_element(None), MadElement::Auto);
    prefs.choose_mad_element(None, MadElement::Sun);
    prefs.choose_mad_element(Some(0.), MadElement::Rift);
    prefs.choose_mad_element(Some(46.125), MadElement::Orbit);
    let mut saved: LyricPreferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    saved.choose_mad_element(Some(0.), MadElement::Auto);
    assert_eq!(saved.mad_element(None), MadElement::Sun);
    assert_eq!(saved.mad_element(Some(0.)), MadElement::Auto);
    assert_eq!(saved.mad_element(Some(46.125)), MadElement::Orbit);
    assert_eq!(saved.source().offset_ms, -89);
}

#[test]
fn scene_roundtrip_and_reset_are_scoped_to_one_cue_and_preserve_lyrics() {
    use crate::{lyrics_page::LyricStyle, state::track_visual::Intensity};
    let mut prefs: LyricPreferences = serde_json::from_str(
        r#"{"choice":"Imported","offset_ms":-320,"imported":{"label":"manual","lyrics":{"word_timed":false,"lines":[]}}}"#
    ).unwrap();
    let mut scene = SavedScene::new(LyricStyle::Mad, LyricStyle::Mad.paired_backdrop(), 77);
    scene.performance.intensity = Intensity::Gentle;
    scene.performance.version = 2;
    prefs.choose_scene(Some(0.), Some(scene.clone()));
    prefs.choose_mad_element(Some(0.), MadElement::Sun);
    prefs.choose_mad_element(Some(50.), MadElement::Tide);
    let other = SavedScene::new(LyricStyle::Album, LyricStyle::Album.paired_backdrop(), 79);
    prefs.choose_scene(Some(50.), Some(other.clone()));
    let mut prefs: LyricPreferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(prefs.scene(None), None);
    assert_eq!(prefs.scene(Some(0.)), Some(&scene));
    prefs.choose_scene(Some(0.), None);
    assert_eq!(prefs.scene(Some(0.)), None);
    assert_eq!(prefs.mad_element(Some(0.)), MadElement::Auto);
    assert_eq!(prefs.scene(Some(50.)), Some(&other));
    assert_eq!(prefs.mad_element(Some(50.)), MadElement::Tide);
    assert_eq!(prefs.selected().unwrap().label, "manual");
    assert_eq!(prefs.source().offset_ms, -320);
}

#[test]
fn online_visual_identity_separates_providers_and_ignores_title_changes() {
    let mut song = OnlineSong {
        provider: "a".into(),
        id: "42".into(),
        title: "original".into(),
        artist: String::new(),
        album: String::new(),
        album_id: None,
        duration: 10.,
        cover_url: None,
    };
    let key = TrackKey::online(&song);
    song.title = "renamed".into();
    assert_eq!(TrackKey::online(&song).0, key.0);
    song.provider = "b".into();
    assert_ne!(TrackKey::online(&song).0, key.0);
    assert_ne!(TrackKey::local(Path::new("42")).0, key.0);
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
    pub(crate) load_failed: bool,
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
    pub(crate) fn clear_missing_local_lyrics(&mut self) {
        if self.selected.is_none() && self.lyric_sources.local {
            self.lyric_sources = LyricSources::default();
            self.lyric = None;
            self.lyric_browse = None;
            self.lyrics_pending = false;
            self.apply_track_visual();
        }
    }

    pub(crate) fn prepare_lyric_sources(
        &mut self,
        track: u64,
        key: TrackKey,
        query: LyricQuery,
        audio_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let local = audio_path.is_some();
        // A paused online session only loads the saved lyric record. There
        // is no outstanding network request until playback actually resumes.
        let offline_resume = !local && self.pending_online.is_none();
        self.lyric_sources = LyricSources {
            track,
            key: Some(key.clone()),
            query: Some(query),
            local,
            ..LyricSources::default()
        };
        self.lyric = None;
        // Do not show the previous track's settings during the async load.
        self.apply_track_visual();
        self.lyric_browse = None;
        self.lyric_scroll_spring.jump_to(0.0);
        self.lyrics_pending = true;
        let cue = self.visual_cue();
        let cue_range = self.current_track().and_then(|song| {
            let start = song.cue_start?;
            let end = song.cue_end.unwrap_or_else(|| {
                if song.duration > 0. {
                    start + song.duration
                } else {
                    f64::INFINITY
                }
            });
            (end > start).then_some((start, end))
        });
        let load = cx.background_executor().spawn(async move {
            let preferences = key.load();
            let automatic = audio_path
                .as_deref()
                .and_then(|path| match read_sidecar(path, MAX_LYRIC_BYTES) {
                    Some(Sidecar::Timed(lyrics)) => Some(lyrics),
                    _ => forma_library::lyrics::embedded_source(path).map(|src| {
                        parse_local(path, &src.extension, &src.content, MAX_LYRIC_BYTES)
                    }),
                })
                .map(|mut lyrics| {
                    if let Some((start, end)) = cue_range {
                        cue_slice(&mut lyrics, start, end);
                    }
                    lyrics
                })
                .filter(|lyrics| !lyrics.lines.is_empty());
            (preferences, automatic)
        });
        cx.spawn(async move |weak, cx| {
            let (preferences, automatic) = load.await;
            let _ = weak.update(cx, |state, cx| {
                if state.lyric_sources.track != track
                    || state.lyric_sources.key.is_none()
                    || state.visual_cue() != cue
                {
                    return;
                }
                let sources = &mut state.lyric_sources;
                sources.ready = true;
                match preferences {
                    Ok(loaded) => sources.preferences = loaded,
                    Err(_) => {
                        sources.load_failed = true;
                        sources.status = Some(
                            crate::i18n::text(
                                "无法读取这首歌的歌词设置",
                                "Can’t read lyric settings for this track.",
                            )
                            .into(),
                        );
                    }
                }
                sources.preferences.active_cue = cue;
                if local {
                    sources.automatic = automatic.map(Arc::new);
                }
                if local || offline_resume {
                    state.lyrics_pending = false;
                }
                state.apply_track_visual();
                state.update_lyric_stage();
                if local && !state.playing_download && state.lyric.is_none() {
                    state.request_lyrics(cx);
                }
                cx.notify();
            });
        })
        .detach();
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

    pub(crate) fn visual_cue(&self) -> Option<f64> {
        if self.lyric_sources.local {
            self.current_track().and_then(|t| t.cue_start)
        } else {
            None
        }
    }

    pub(crate) fn mad_choice(&self) -> MadElement {
        self.lyric_sources
            .preferences
            .mad_element(self.visual_cue())
    }

    pub(crate) fn mad_element(&self) -> MadElement {
        self.mad_choice().resolve(self.analysis.ready.as_deref())
    }

    pub(crate) fn set_mad_element(&mut self, choice: MadElement, cx: &mut Context<Self>) {
        if self.mad_choice() == choice {
            return;
        }
        if !self.lyric_sources.ready
            || self.lyric_sources.key.is_none()
            || self.lyric_sources.load_failed
        {
            self.show_toast(
                crate::i18n::text("暂时无法读取单曲设置", "Track settings unavailable."),
                self.palette().accent,
                cx,
            );
            return;
        }
        let mut next = self.lyric_sources.preferences.clone();
        next.choose_mad_element(self.visual_cue(), choice);
        if !self.save_lyric_preferences(next, cx) {
            self.show_toast(
                crate::i18n::text(
                    "无法保存本曲的 MAD 元素",
                    "Can’t save this track’s MAD element.",
                ),
                self.palette().accent,
                cx,
            );
        }
    }

    pub(crate) fn save_track_scene(
        &mut self,
        scene: Option<SavedScene>,
        cx: &mut Context<Self>,
    ) -> bool {
        if scene.is_none() && self.clips.scene_for(self.playback_generation).is_some() {
            self.clips.clear_scene();
            self.apply_track_visual();
            cx.notify();
            return true;
        }
        if !self.lyric_sources.ready
            || self.lyric_sources.key.is_none()
            || self.lyric_sources.load_failed
        {
            self.show_toast(
                crate::i18n::text("暂时无法读取单曲设置", "Track settings unavailable."),
                self.palette().accent,
                cx,
            );
            return false;
        }
        let mut next = self.lyric_sources.preferences.clone();
        next.choose_scene(self.visual_cue(), scene);
        if !self.save_lyric_preferences(next, cx) {
            self.show_toast(
                crate::i18n::text("无法保存本曲场景", "Can’t save the scene for this track."),
                self.palette().accent,
                cx,
            );
            return false;
        }
        self.clips.clear_scene();
        self.apply_track_visual();
        true
    }

    pub(crate) fn save_lyric_preferences(
        &mut self,
        next: LyricPreferences,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = &self.lyric_sources.key else {
            return false;
        };
        if !self.lyric_sources.ready || self.lyric_sources.load_failed {
            return false;
        }
        if key.save(&next).is_err() {
            self.lyric_sources.status = Some(
                crate::i18n::text(
                    "无法保存这首歌的歌词设置，请重试",
                    "Can’t save lyric settings. Try again.",
                )
                .into(),
            );
            cx.notify();
            return false;
        }
        let prev = &self.lyric_sources.preferences;
        let changed = match (prev.selected(), next.selected()) {
            (Some(a), Some(b)) => !Arc::ptr_eq(&a.lyrics, &b.lyrics),
            (None, None) => false,
            _ => true,
        };
        if self.lyric_sources.local
            && (changed || prev.source().offset_ms != next.source().offset_ms)
            && let Some(track) = self.selected
        {
            let lyrics = next
                .selected()
                .map(|s| s.lyrics.as_ref())
                .or(self.lyric_sources.automatic.as_deref());
            self.search_index
                .update_lyrics(track, lyrics, next.source().offset_ms);
        }
        self.lyric_sources.preferences = next;
        self.lyric_sources.status = None;
        cx.notify();
        true
    }

    pub(crate) fn change_lyric_offset(&mut self, delta: Option<i32>, cx: &mut Context<Self>) {
        let mut next = self.lyric_sources.preferences.clone();
        let offset = delta.map_or(0, |delta| {
            next.source()
                .offset_ms
                .saturating_add(delta)
                .clamp(-OFFSET_LIMIT_MS, OFFSET_LIMIT_MS)
        });
        if offset != next.source().offset_ms {
            next.source_mut().offset_ms = offset;
            if self.save_lyric_preferences(next, cx) {
                self.lyric_browse = None;
            }
        }
    }

    pub(crate) fn use_lyric_source(&mut self, choice: LyricSourceChoice, cx: &mut Context<Self>) {
        let mut next = self.lyric_sources.preferences.clone();
        if next.source().choice == choice && !next.workshop_active() {
            if choice == LyricSourceChoice::Automatic {
                self.request_lyrics(cx);
            }
            return;
        }
        next.set_workshop(None);
        next.source_mut().choice = choice;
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

    pub(crate) fn restore_workshop_version(&mut self, cx: &mut Context<Self>) {
        let mut next = self.lyric_sources.preferences.clone();
        if next.workshop_active() {
            return;
        }
        let Some(saved) = next.workshop_copy().cloned() else {
            return;
        };
        next.set_workshop(Some(saved));
        if self.save_lyric_preferences(next, cx) {
            self.lyric_sources.version_serial = self.lyric_sources.version_serial.wrapping_add(1);
            self.lyric_sources.preview_loading = false;
            self.lyric_sources.preview = None;
            self.update_lyric_stage();
        }
    }

    pub(crate) fn search_lyric_versions(&mut self, cx: &mut Context<Self>) {
        let sources = &mut self.lyric_sources;
        let Some(query) = sources.query.clone() else {
            return;
        };
        if !sources.ready || sources.searching {
            return;
        }
        sources.search_serial = sources.search_serial.wrapping_add(1);
        sources.candidates.clear();
        let request = netease::Req::LyricCandidates {
            providers: self.sources.selection.providers(),
            track: sources.track,
            serial: sources.search_serial,
            query,
        };
        sources.searching = self
            .netease
            .as_ref()
            .is_some_and(|worker| worker.tx.send(request).is_ok());
        sources.status = (!sources.searching).then(|| {
            crate::i18n::text("在线歌词服务暂不可用", "Online lyrics unavailable.").into()
        });
        cx.notify();
    }

    pub(crate) fn preview_lyric_version(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        let sources = &mut self.lyric_sources;
        if !sources.ready {
            return;
        }
        sources.version_serial = sources.version_serial.wrapping_add(1);
        let request = LyricRequest::Preview {
            track: sources.track,
            serial: sources.version_serial,
        };
        sources.preview = None;
        sources.preview_label = if song.album.is_empty() {
            format!("{} · {}", song.title, song.artist)
        } else {
            format!("{} · {} · {}", song.title, song.artist, song.album)
        };
        sources.preview_label = format!(
            "{} · {}",
            crate::catalog::short(&song.provider),
            sources.preview_label
        );
        sources.preview_loading = self
            .netease
            .as_ref()
            .is_some_and(|worker| worker.tx.send(netease::Req::Lyrics(request, song)).is_ok());
        sources.status = (!sources.preview_loading).then(|| {
            crate::i18n::text("在线歌词服务暂不可用", "Online lyrics unavailable.").into()
        });
        cx.notify();
    }

    pub(crate) fn apply_lyric_preview(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.lyric_sources.preview.clone() else {
            return;
        };
        let mut next = self.lyric_sources.preferences.clone();
        next.source_mut().online = Some(preview);
        next.set_workshop(None);
        next.source_mut().choice = LyricSourceChoice::Online;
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
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::text("选择歌词文件", "Choose lyrics").into()),
        });
        cx.spawn_in(window, async move |weak, cx| {
            let Ok(Ok(Some(paths))) = selected.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let imported = cx
                .background_executor()
                .spawn(async move { import_file(&path) })
                .await;
            let _ = weak.update(cx, |state, cx| {
                let sources = &mut state.lyric_sources;
                if sources.track != track
                    || sources.version_serial != serial
                    || sources.key.is_none()
                {
                    return;
                }
                match imported {
                    Ok(imported) => {
                        let mut next = sources.preferences.clone();
                        next.source_mut().imported = Some(imported);
                        next.set_workshop(None);
                        next.source_mut().choice = LyricSourceChoice::Imported;
                        if state.save_lyric_preferences(next, cx) {
                            state.update_lyric_stage();
                        }
                    }
                    Err(error) => {
                        sources.status = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

impl LyricSources {
    pub fn current_lyrics(&self) -> Option<Arc<LoadedLyrics>> {
        self.preferences
            .selected()
            .map(|saved| saved.lyrics.clone())
            .or_else(|| self.automatic.clone())
    }
}

// A sidecar belongs to the whole disc. A workshop copy belongs to the
// selected subtrack, so shift only on the way in from the shared sidecar.
fn cue_slice(lyrics: &mut LoadedLyrics, start: f64, end: f64) {
    lyrics.lines.retain(|l| (start..end).contains(&l.start));
    for line in &mut lyrics.lines {
        line.shift_time(-start, end - start);
    }
}

#[test]
fn cue_sidecar_clips_once_at_subtrack_boundaries() {
    let mut lyrics = lyrics_page::from_parsed(folia_lyrics::parse_file(
        "lrc",
        "[00:00.00]one\n[00:32.00]two\n[01:00.00]three",
        "",
    ));
    cue_slice(&mut lyrics, 30., 60.);
    let line = lyrics.lines.iter().find(|l| l.text == "two").unwrap();
    assert_eq!(line.start, 2.);
    assert_eq!(line.words[0].0, 2.);
    assert!(line.end <= 30.);
    assert!(
        !lyrics
            .lines
            .iter()
            .any(|l| matches!(l.text.as_str(), "one" | "three"))
    );
}

pub(crate) fn import_file(path: &Path) -> Result<SavedLyrics, String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !SIDECARS.contains(&extension.as_str()) {
        return Err(crate::i18n::text(
            "请选择 LRC、SRT、VTT、TTML、YRC、QRC 或 KRC 文本文件",
            "Choose an LRC, SRT, VTT, TTML, YRC, QRC or KRC text file.",
        )
        .into());
    }
    let content = read_text(path, MAX_LYRIC_BYTES).map_err(|error| {
        if error.kind() == io::ErrorKind::InvalidData {
            crate::i18n::text(
                "歌词文件过大或编码不受支持，请使用 UTF-8 或带 BOM 的 UTF-16",
                "File too large or encoding unsupported. Use UTF-8 or UTF-16 with a BOM.",
            )
            .to_owned()
        } else {
            crate::i18n::text("无法读取选择的歌词文件", "Can’t read this lyric file.").to_owned()
        }
    })?;
    let lyric = parse_local(path, &extension, &content, MAX_LYRIC_BYTES);
    if !lyric.lines.iter().any(|line| !line.text.trim().is_empty()) {
        return Err(crate::i18n::text(
            "文件中没有可显示的歌词",
            "This file contains no displayable lyrics.",
        )
        .into());
    }
    let label = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Ok(SavedLyrics {
        label,
        lyrics: Arc::new(lyric),
    })
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File exceeds size limit",
        ));
    }
    Ok(bytes)
}

pub(crate) enum Sidecar {
    Timed(LoadedLyrics),
    Plain(String),
}

/// Playback and Ctrl+K share format priority and time projection. A blank
/// or untimed LRC must not hide a usable TTML/SRT in the same directory.
pub(crate) fn read_sidecar(path: &Path, limit: u64) -> Option<Sidecar> {
    let mut plain = None;
    for extension in SIDECARS {
        let Ok(text) = read_text(&path.with_extension(extension), limit) else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let lyrics = parse_local(path, extension, &text, limit);
        if lyrics
            .lines
            .iter()
            .any(|l| !l.text.trim().is_empty() && l.text != folia_core::INTERLUDE_TEXT)
        {
            return Some(Sidecar::Timed(lyrics));
        }
        if extension == "lrc" {
            plain = Some(Sidecar::Plain(text));
        }
    }
    plain
}

fn parse_local(path: &Path, extension: &str, content: &str, limit: u64) -> LoadedLyrics {
    let companion = |ext: &str| read_text(&path.with_extension(ext), limit).unwrap_or_default();
    let translation = companion("translation.lrc");
    let romanization = companion("romanization.lrc");
    let format = folia_lyrics::Format::from_extension(extension)
        .unwrap_or_else(|| folia_lyrics::Format::detect(content));
    lyrics_page::from_parsed(folia_lyrics::parse(
        format,
        content,
        &translation,
        &romanization,
    ))
}

#[test]
fn version_changes_are_local_to_a_cue_even_at_zero_and_keep_the_legacy_default() {
    let mut prefs: LyricPreferences = serde_json::from_str(r#"{"offset_ms":325}"#).unwrap();
    prefs.active_cue = Some(0.);
    prefs.source_mut().offset_ms = -100;
    prefs.source_mut().choice = LyricSourceChoice::Imported;
    prefs.active_cue = Some(80.);
    assert_eq!(prefs.source().offset_ms, 325);
    prefs.source_mut().offset_ms = 200;
    prefs.active_cue = None;
    prefs.source_mut().offset_ms = 0;
    let mut saved: LyricPreferences =
        serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(saved.source().offset_ms, 0);
    saved.active_cue = Some(0.);
    assert_eq!(saved.source().choice, LyricSourceChoice::Imported);
    assert_eq!(saved.source().offset_ms, -100);
    saved.active_cue = Some(80.);
    assert_eq!(saved.source().choice, LyricSourceChoice::Automatic);
    assert_eq!(saved.source().offset_ms, 200);
    saved.active_cue = Some(150.);
    assert_eq!(saved.source().offset_ms, 325);
}

//! App state: engine handle, library, hub camera/expansion, theme.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::music_sources::{CollectionLoad, SyncStatus};
use folia_core::OnlineId;
use forma_audio::{Command, Engine, Snapshot};
use forma_library::CatalogIndex;
use forma_ui::{
    ControlMetrics, ControlPalette, FocusBank, MorphLayout, MotionPreset,
    MotionValue, OverlayState, PaletteMotion, ScrollModel, SearchInput, SpatialCanvas, Toast,
    ToastState,
};
use gpui::{div, prelude::*, Context, Entity, FocusHandle, Render, RenderImage, Window, WindowHandle};

use std::sync::Arc;

use crate::desktop_lyrics::DesktopLyrics;
use crate::hub::{self, Expansion, LibKind};
use crate::local_artwork::LocalArtwork;
use crate::netease;
use crate::lyrics_page::LyricStage;

pub(crate) mod album_info;
mod settings_store;
mod stage_clock;
mod device_profiles;
mod playback;
mod personal_fm;
pub(crate) mod studio;
mod sources;
mod relay;
mod playlist_repair;
mod maintenance;
mod versions;
mod preferred_versions;
#[cfg(test)]
mod download_tests;
pub(crate) mod saved_queues;
mod collection;
mod offline_playback;
mod download_queue;
mod thumbnails;
pub(crate) mod radio;
pub(crate) mod track_visual;
pub(crate) mod listening_tools;
pub(crate) mod clips;
pub(crate) mod itinerary;
pub(crate) use playback::HistoryRow;
use playback::{LastSession, PlaybackHistory, PlaybackQueue, cue_matches};
use crate::lyric_sources::{LyricQuery, LyricSources, SavedLyrics, TrackKey};
use crate::visual::PeakHold;
use crate::surface_preferences::{SurfacePreferences, SurfaceTarget};
use crate::visual::BANDS;

/// Pure-white base per user direction; the flowing gradient lives behind it.
pub fn base_palette(light: bool) -> ControlPalette {
    if light {
        ControlPalette {
            canvas: 0xfbfaf6,
            card: 0xf2f0e9,
            card_hover: 0xe8e5dc,
            surface: 0xf6f4ee,
            surface_hover: 0xeeebe3,
            surface_pressed: 0xe8e8ec,
            border: 0xe1ded4,
            text: 0x1a1d22,
            text_muted: 0x5d646e,
            accent: 0x253c35,
            accent_hover: 0x345147,
            accent_pressed: 0x1b302a,
            on_accent: 0xf7f5ef,
            focus_ring: 0x2a2f37,
            error: 0xb3261e,
        }
    } else {
        ControlPalette::DARK
    }
}

/// The signed-in NetEase wall: account + daily picks + radio + playlists.
#[derive(Clone, Default)]
pub struct OnlineHome {
    pub nickname: String,
    pub vip: bool,
    pub daily: Vec<netease::OnlineSong>,
    pub fm: Vec<netease::OnlineSong>,
    pub lists: Vec<netease::OnlineList>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

/// What the engine is playing right now, online or local.
#[derive(Clone, Debug)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub path: PathBuf,
    pub preview: bool,
    pub provider: Option<String>,
    pub id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope { All, Local, Clips, Online }

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchSelection {
    Clip(usize),
    Local(usize),
    Online(usize),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) enum QueueTrack {
    Local(PathBuf, Option<f64>),
    Online(netease::OnlineSong),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum QueuePlacement {
    Next,
    Tail,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct QueuedTrack {
    pub id: u64,
    pub track: QueueTrack,
}

pub const NEUTRAL_ART_LIGHT: [u32; 3] = [0x737373, 0x929292, 0xc4c4c4];

use crate::hub::local_search::{SearchIndex, LyricHit};

struct LocalSearchJob {
    cancelled: Arc<AtomicBool>,
    _task: gpui::Task<()>,
}

impl Drop for LocalSearchJob {
    fn drop(&mut self) {
        self.cancelled.store(true, AtomicOrdering::Relaxed);
    }
}

pub(crate) struct LibraryCatalog {
    tracks: Vec<forma_library::Track>,
    albums: Vec<hub::AlbumGroup>,
    artists: Vec<hub::ArtistGroup>,
    folders: Vec<hub::FolderGroup>,
    search: SearchIndex,
    paths: HashMap<PathBuf, usize>,
    offline: crate::offline::Index,
}

pub(crate) enum LibraryScan {
    Resume(forma_library::Track, f64),
    Complete(LibraryCatalog, Option<(usize, f64)>, forma_library::ScanReport),
}

impl LibraryCatalog {
    fn new(tracks: Vec<forma_library::Track>) -> Self {
        let albums = hub::album_groups(&tracks);
        let artists = hub::artist_groups(&tracks);
        let folders = hub::folder_groups(&tracks);
        let search = SearchIndex::new(&tracks);
        let paths = tracks.iter().enumerate().map(|(i, t)| (t.path.clone(), i)).collect();
        let offline = crate::offline::Index::build(&tracks);
        Self { tracks, albums, artists, folders, search, paths, offline }
    }
}

struct ScanRequest {
    generation: u64,
    dirs: Vec<PathBuf>,
    session: Option<(PathBuf, Option<f64>, f64)>,
    results: mpsc::Sender<LibraryScan>,
}

struct LibraryScanner {
    requests: mpsc::Sender<ScanRequest>,
    latest: Arc<std::sync::atomic::AtomicU64>,
}

const MAX_LIBRARY_INDEX_BYTES: u64 = 64 * 1024 * 1024;

fn load_library_index(path: &std::path::Path) -> Option<CatalogIndex> {
    use std::io::{BufReader, Read};
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_LIBRARY_INDEX_BYTES {
        return None;
    }
    serde_json::from_reader(BufReader::new(file.take(MAX_LIBRARY_INDEX_BYTES + 1))).ok()
}

fn save_library_index(
    path: &std::path::Path,
    index: &CatalogIndex,
    cancelled: impl Fn() -> bool,
) {
    use std::io::{BufWriter, Write};
    let Some(parent) = path.parent() else { return; };
    if std::fs::create_dir_all(parent).is_err() || cancelled() {
        return;
    }
    let Ok(mut temporary) = tempfile::NamedTempFile::new_in(parent) else { return; };
    let mut writer = BufWriter::new(temporary.as_file_mut());
    if serde_json::to_writer(&mut writer, index).is_err() || writer.flush().is_err() {
        return;
    }
    drop(writer);
    if !cancelled() && temporary.as_file().metadata().is_ok_and(|meta| meta.len() <= MAX_LIBRARY_INDEX_BYTES) {
        let _ = temporary.persist(path);
    }
}

impl LibraryScanner {
    fn new() -> Self {
        use std::sync::atomic::Ordering;
        let latest = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (requests, work) = mpsc::channel::<ScanRequest>();
        let active = latest.clone();
        std::thread::spawn(move || {
            let index_path = (!cfg!(test)).then(|| std::env::var_os("LOCALAPPDATA")).flatten().map(PathBuf::from)
                .map(|dir| dir.join("forma-hifi").join("library-index.json"));
            while let Ok(mut request) = work.recv() {
                for newer in work.try_iter() { request = newer; }
                let ScanRequest { generation, dirs, session, results } = request;
                let cancelled = || active.load(Ordering::Acquire) != generation;
                if cancelled() { continue; }
                // A whole-file probe cannot identify a CUE subtrack. Wait for the catalog.
                if let Some((path, None, position)) = &session
                    && let Some(track) = dirs.iter().find_map(|d| resume_catalog_track(d, path))
                    && (cancelled() || results.send(LibraryScan::Resume(track, *position)).is_err()) {
                    continue;
                }
                let previous = index_path.as_deref().and_then(load_library_index);
                let Some((tracks, replacement, report)) =
                    CatalogIndex::scan_with_report(&dirs, previous, cancelled)
                else {
                    continue;
                };
                let restore = session.and_then(|(path, cue, pos)| {
                    playback::resolve_local_resume(&tracks, &path, cue, pos, cancelled)
                });
                if cancelled() {
                    continue;
                }
                let catalog = LibraryCatalog::new(tracks);
                if !cancelled() && results.send(LibraryScan::Complete(catalog, restore, report)).is_ok()
                    && let (Some(path), Some(index)) = (&index_path, replacement) {
                    // Publish the UI result before serializing the cache.
                    save_library_index(path, &index, cancelled);
                }
            }
        });
        Self { requests, latest }
    }

    fn scan(&self, dirs: Vec<PathBuf>, session: Option<(PathBuf, Option<f64>, f64)>) -> mpsc::Receiver<LibraryScan> {
        let generation = self.latest.fetch_add(1, std::sync::atomic::Ordering::Release) + 1;
        let (results, received) = mpsc::channel();
        let _ = self.requests.send(ScanRequest { generation, dirs, session, results });
        received
    }
}

impl Drop for LibraryScanner {
    fn drop(&mut self) {
        self.latest.fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

fn resume_catalog_track(dir: &std::path::Path, path: &std::path::Path) -> Option<forma_library::Track> {
    let relative = path.strip_prefix(dir).ok()?;
    if relative.parent()?.components().any(|part| part.as_os_str().to_string_lossy().starts_with('.')) {
        return None;
    }
    // Reject a path whose link target moved outside the configured library.
    if !path.canonicalize().ok()?.starts_with(dir.canonicalize().ok()?) { return None; }
    // A legacy whole-file checkpoint may now belong to a split album.
    if path.parent()?.read_dir().ok()?.flatten().any(|entry| {
        entry.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
    }) {
        return None;
    }
    forma_library::read_catalog_track(path)
}

pub struct AppState {
    #[cfg(test)]
    pub(crate) transport_polls: u64,
    transport_wake: Arc<tokio::sync::Notify>,
    timing: Option<crate::timing::Timing>,
    pub engine: Engine,
    #[cfg(target_os = "windows")]
    pub(crate) media_controls: Option<crate::media_controls::MediaControls>,
    pub tracks: Vec<forma_library::Track>,
    pub album_shelf: Arc<Vec<hub::AlbumGroup>>,
    album_info: album_info::Library,
    pub(crate) shelf_cache: hub::ShelfCache,
    pub(crate) artist_shelf: Arc<Vec<hub::ArtistGroup>>,
    pub(crate) folder_shelf: Arc<Vec<hub::FolderGroup>>,
    pub(crate) library_nav: hub::library_nav::Navigation,
    pub collection_view: hub::CollectionView,
    pub quality_filter: hub::QualityFilter,
    pub codec_filter: Option<String>,
    pub rate_filter: Option<u32>,
    pub(crate) scan_rx: Option<mpsc::Receiver<LibraryScan>>,
    library_scanner: LibraryScanner,
    session_catalog_is_partial: bool,
    pub selected: Option<usize>,
    pub theme_light: bool,
    pub backdrop_path: Option<PathBuf>,
    pub backdrop_image: Option<Arc<RenderImage>>,
    pub hub_acoustic_mode: bool,
    pub backdrop_error: Option<String>,
    pub desktop_backdrop: bool,
    pub video_backdrop_save_resources: bool,
    applied_background: Option<gpui::WindowBackgroundAppearance>,
    #[cfg(target_os = "windows")]
    caption_appearance: Option<bool>,
    backdrop_generation: u64,
    #[cfg(target_os = "windows")]
    backdrop_video_task: Option<gpui::Task<()>>,
    #[cfg(target_os = "windows")]
    pending_video_backdrop: Option<PathBuf>,
    #[cfg(target_os = "windows")]
    backdrop_viewport: Option<tokio::sync::watch::Sender<Option<crate::video_backdrop::Viewport>>>,
    pub(crate) surfaces: SurfacePreferences,
    pub(crate) settings_surface: SurfaceTarget,
    pub(crate) glass_drags: [Rc<Cell<bool>>; 3],
    pub reduced: bool,
    pub(crate) dock_display: crate::immersive::DockDisplay,
    pub focus: FocusBank,
    pub snap: Snapshot,
    /// Spring-smoothed playhead for the seek bar (moves at the library's
    /// motion standard instead of stepping with the engine snapshot).
    pub playhead: MotionValue,
    /// Library motion for the card page expansion and the playlist level.
    pub page_mix: MotionValue,
    pub pl_mix: MotionValue,
    pub bands: Vec<f32>,
    pub peaks: PeakHold,
    pub meter: forma_audio::StereoMeter,
    pub meter_peak_hold: [f32; 2],
    pub meter_clip_hold: f32,
    pub stereo_tap: Vec<[f32; 2]>,
    pub dsp: forma_audio::DspConfig,
    /// Preserve the listening mode across quick A/B comparisons. The
    /// persisted DSP configuration still has a single source of truth.
    pub(crate) last_crossfeed: forma_audio::CrossfeedMode,
    pub autoeq_error: Option<String>,
    pub tap: Vec<f32>,
    pub lyrics_view: bool,
    /// Cover ↔ lyrics crossfade (0 = cover, 1 = lyrics).
    pub lyrics_mix: MotionValue,
    pub lyric: Option<LyricStage>,
    pub progress_drag: Rc<Cell<bool>>,
    pub full_seek_preview: Rc<Cell<Option<f32>>>,
    pub seek_intent: Option<(f32, Instant, u64)>,
    pub volume_drag: Rc<Cell<bool>>,
    pub eq_band_drag: Rc<Cell<Option<usize>>>,
    pub preamp_drag: Rc<Cell<bool>>,
    pub eq_visual_gains: Vec<MotionValue>,
    pub eq_visual_preamp: MotionValue,
    pub play_breath: MotionValue,
    pub play_motion: crate::playback_motion::PlaybackMotion,
    pub seek_ui: crate::seek_preview::SeekPreview,
    pub(crate) analysis: crate::music_map::Analysis,
    pub(crate) sonic: crate::sonic::Index,
    pub(crate) atlas: crate::hub::Atlas,
    pub(crate) settings_section: usize,
    pub(crate) clips: clips::Clips,
    versions: versions::Versions,
    pub(crate) workshop: crate::lyric_workshop::Workshop,
    pub(crate) editor: hub::editor::Editor,
    pub(crate) radio: radio::Radio,
    pub(crate) auto_scene: track_visual::AutoScene,
    pub toast: ToastState,
    pub toast_accent: u32,
    pub like_pop_gen: u64,
    pub collection_reveal: MotionValue,
    pub last: Instant,
    frame_cadence: f32,
    #[cfg(test)]
    pub(crate) capture_step: Option<f32>,
    last_render_animated: bool,
    ambient_wake: Option<(Instant, gpui::Task<()>)>,
    pub library_dir: PathBuf,
    pub library_dirs: Vec<PathBuf>,
    pub playlist_store: forma_library::PlaylistStore,
    pub(crate) library_mgr: crate::library_mgr::LibraryManagerUi,
    maintenance: maintenance::Maintenance,
    pub vw: f32,
    pub vh: f32,
    pub(crate) content_top: f32,
    pub flow_t: f32,
    pub(crate) local_artwork: RefCell<LocalArtwork>,

    // Spatial hub (v8): one space, four cards, camera, expansion stack.
    pub hub_focus: FocusHandle,
    pub hub_canvas: SpatialCanvas,
    pub hub_card_focus: Option<usize>,
    /// Entity that the wheel/click is targeting: zoom expands this card's page.
    pub hub_page_target: Option<usize>,
    pub hub_page_open: bool,
    pub hub_page_wheel_zoom: f32,
    pub hub_returning: bool,
    pub(crate) play_morph: Option<hub::PlayMorph>,
    pub(crate) play_closing: bool,
    pub hub_play_handoff: Option<hub::PlayHandoff>,
    pub play_return: Option<hub::PlayHandoff>,
    /// Playlist (index into online_home.lists) opened deeper inside the
    /// collection card.
    pub hub_playlist: Option<usize>,
    pub hub_album: Option<usize>,
    pub album_tools: bool,
    pub hub_detail_closing: bool,
    pub recommendation_leave: Option<(String, Vec<netease::OnlineSong>)>,
    pub recommendation_mix: MotionValue,
    pub studio_mix: MotionValue,
    pub hub_card_path: Option<hub::CardPath>,
    pub page_exchange: Option<hub::PageExchange>,
    pub album_tracks_scroll: gpui::UniformListScrollHandle,
    pub recommendation_tracks_scroll: gpui::UniformListScrollHandle,
    pub album_wheel_close: Option<Instant>,
    pub content_wheel_scroll: Option<Instant>,
    pub hub_queue_scroll: gpui::UniformListScrollHandle,
    pub hub_recommendations_scroll: gpui::ScrollHandle,
    pub hub_shelf_scroll: gpui::ScrollHandle,
    pub hub_compact_shelf_scroll: gpui::ScrollHandle,
    pub(crate) settings_scrolls: hub::SettingsScrolls,
    pub(crate) reveal_device_profiles: bool,
    pub hub_stack: Vec<Expansion>,
    pub hub_in: [MotionValue; hub::ENTITY_COUNT],
    pub hub_in_off: [[f32; 2]; hub::ENTITY_COUNT],
    pub hub_in_delay: [f32; hub::ENTITY_COUNT],
    pub hub_lib_kind: LibKind,
    pub hub_lib_sel: Option<usize>,
    pub hub_lib_morph: MorphLayout,
    pub hub_fitted: bool,
    pub hub_slots: Vec<[MotionValue; 3]>,
    pub hub_slot_tx: Vec<f32>,
    pub hub_slot_ty: Vec<f32>,
    pub hub_slot_to: Vec<f32>,
    pub hub_slot_delay: Vec<f32>,
    pub hub_slot_pending: Vec<bool>,
    pub hub_drag: Option<(f32, f32)>,
    pub hub_drag_moved: f32,
    pub hub_drag_vel: [f32; 2],
    pub hub_drag_last: Option<Instant>,
    pub workspace_preset: hub::WorkspacePreset,
    pub workspace_motion: hub::WorkspaceMotion,
    pub workspace_layout: hub::WorkspaceLayoutConfig,
    pub hub_edit_mode: bool,
    pub hub_edit_drag: Option<usize>,

    // NetEase online wall + playback (worker thread + folia-omni).
    pub online_home: Option<OnlineHome>,
    pub online_songs: Vec<netease::OnlineSong>,
    pub(crate) browsing_fm: bool,
    fm: personal_fm::Session,
    pub(crate) studio: studio::Studio,
    pub online_title: String,
    pub online_open: bool,
    thumbnails: thumbnails::Thumbnails,
    pub online_covers: HashMap<String, Arc<RenderImage>>,
    pub online_status: String,
    pub online_scroll: ScrollModel,
    pub online_sel: Option<usize>,
    pub online_queue: Vec<netease::OnlineSong>,
    pub online_queue_pos: usize,
    pub(crate) manual_queue: VecDeque<QueuedTrack>,
    pub(crate) track_visual: track_visual::TrackVisuals,
    pub(crate) listening: listening_tools::ListeningTools,
    pub(crate) itinerary: itinerary::Itinerary,
    preferred_versions: preferred_versions::Preferences,
    saved_queues: saved_queues::SavedQueues,
    repair: playlist_repair::Review,
    pub(crate) playlist_manager: Option<hub::playlists::Manager>,
    collection: collection::Collection,
    next_queue_id: u64,
    pub advance_guard: bool,
    pub pending_online: Option<netease::OnlineSong>,
    pub(crate) online_buffering: bool,
    online_wait_started: Option<Instant>,
    pub(crate) playback_generation: u64,
    stage_clock: stage_clock::StageClock,
    active_online_request: Option<u64>,
    online_prefetch: Option<tokio::sync::watch::Sender<Option<OnlineId>>>,
    pub online_play_error: Option<String>,
    pub lyrics_pending: bool,
    pub(crate) lyric_sources: LyricSources,
    pub(crate) desktop_lyrics: Option<WindowHandle<DesktopLyrics>>,
    pub(crate) desktop_lyrics_error: bool,
    pub(crate) desktop_lyrics_dark_ink: bool,
    pub(crate) desktop_lyrics_backing: bool,
    pub(crate) desktop_lyrics_locked: bool,
    pub(crate) desktop_lyrics_topmost: bool,
    pub(crate) desktop_lyrics_two_line: bool,
    pub(crate) desktop_lyrics_font_scale: f32,
    pub(crate) desktop_lyrics_theme: crate::desktop_lyrics::DesktopLyricsTheme,
    pub show_translation: bool,
    pub show_romanization: bool,
    pub word_reveal: bool,
    pub(crate) writing: crate::lyric_ink::WritingPreferences,
    pub(crate) scenes: crate::scene_engine::SceneEngine,
    pub login_mix: MotionValue,
    pub settings_open: bool,
    pub dialog_focus_pending: bool,
    pub(crate) output_detail_scroll: gpui::ScrollHandle,
    last_save: Instant,
    last_checkpoint: Option<LastSession>,
    history: PlaybackHistory,
    online_resume_position: Option<f64>,
    local_requested_at: Option<Instant>,
    pub lyric_browse: Option<(f32, Instant)>,
    pub lyric_scroll_spring: MotionValue,
    pub audio_energy: (f32, f32),
    pub(crate) audio_envelope: crate::lyric_backdrop::AudioEnvelope,
    pub lyric_style: crate::lyrics_page::LyricStyle,
    pub(crate) lyric_fonts: crate::lyrics_page::StageFonts,
    pub(crate) stage_backdrop_mode: crate::lyric_backdrop::StageBackdropMode,
    pub(crate) stage_backdrop: crate::lyric_backdrop::StageBackdropCache,
    backdrop_suspended: bool,
    pub(crate) wallpaper_backdrop: crate::lyric_backdrop::WallpaperBackdrop,
    pub(crate) immersive: crate::immersive::ImmersiveState,
    pub song_palette: [u32; 3],
    pub palette_motion: PaletteMotion<3>,
    pub(crate) stage_flow: crate::lyric_backdrop::StageFlow,
    pub search_input: Entity<SearchInput>,
    pub search: String,
    pub search_open: bool,
    pub(crate) page_origin_camera: Option<hub::PageOriginCamera>,
    pub(crate) library_search_anchor: Rc<Cell<Option<[f32; 4]>>>,
    pub(crate) search_origin: Option<[f32; 4]>,
    pub(crate) search_card_motion: Option<hub::SearchCardMotion>,
    pub search_from_library: bool,
    pub search_mix: MotionValue,
    pub result_mix: MotionValue,
    pub local_result_mix: MotionValue,
    pub online_result_mix: MotionValue,
    pub version_mix: MotionValue,
    pub result_query: String,
    search_update_pending: bool,
    pub search_focus_pending: bool,
    pub hub_focus_pending: bool,
    search_return_focus: Option<FocusHandle>,
    pub(crate) downloads: crate::downloads::Manager,
    download_scan_pending: bool,
    pub download_status: String,
    pub search_online: Vec<netease::OnlineSong>,
    pub(crate) results: crate::catalog::Results,
    pub(crate) known: crate::catalog::KnownSongs,
    relay: relay::Relay,
    pub search_local: Vec<usize>,
    pub(crate) search_clips: Vec<(usize, String, String)>,
    pub(crate) search_lyrics: Vec<Option<LyricHit>>,
    pub search_scope: SearchScope,
    pub(crate) search_selected: Option<SearchSelection>,
    pub(crate) search_keyboard_scroll: bool,
    pub search_scroll: gpui::ScrollHandle,
    pub search_loading: bool,
    pub search_error: Option<String>,
    pub(crate) search_generation: u64,
    search_debounce: Option<gpui::Task<()>>,
    pub(crate) search_index: SearchIndex,
    local_paths: HashMap<PathBuf, usize>,
    pub(crate) offline: crate::offline::Index,
    pub(crate) playing_download: bool,
    local_search: Option<LocalSearchJob>,
    pub now_online: Option<NowPlaying>,
    pub liked_online_ids: HashSet<String>,
    pub muted_volume: Option<f32>,
    volume_request: Option<(f32, Instant)>,
    /// Requested online audio level and the level actually served.
    pub online_quality: netease::Quality,
    pub now_quality: String,
    pub shuffle: bool,
    shuffle_played: HashSet<u64>,
    pub repeat: RepeatMode,
    pub last_settings: Instant,
    settings_store: Option<settings_store::Store>,

    // NetEase QR sign-in (worker thread + folia-omni).
    pub(crate) sources: crate::music_sources::Sources,
    pub netease: Option<netease::Worker>,
    pub login_open: bool,
    pub login_qr: Option<Arc<RenderImage>>,
    pub login_status: String,
    pub login_confirmed: bool,
    pub login_poll: f32,

    pub audio_output: forma_audio::OutputPreferences,
    pub(crate) last_audio_issue: Option<&'static str>,
    device_profiles: device_profiles::DeviceProfiles,
    pub(crate) download_template_input: Option<Entity<forma_ui::TextInput>>,
    pub(crate) download_search_input: Option<Entity<SearchInput>>,
    pub(crate) profile_name_input: Option<Entity<forma_ui::TextInput>>,
    pub output_list: Option<forma_audio::OutputDeviceList>,
    #[cfg(windows)]
    output_watch: Option<forma_audio::wasapi_sink::OutputDeviceWatch>,
    pub output_list_loading: bool,
    pub output_list_error: Option<String>,

    // Output details dialog.
    pub overlay: Entity<OverlayState>,
}

// Called after the stage has queued its GPU job or a debounced resize.
// Keep an earlier lyric-browse deadline if one is already due.
fn ambient_delay(
    visible: bool,
    animating: bool,
    stage_pending: bool,
    clock: Option<Duration>,
) -> Option<Duration> {
    if !visible || animating {
        return None;
    }
    if stage_pending {
        let poll = Duration::from_millis(16);
        return Some(clock.map_or(poll, |delay| delay.min(poll)));
    }
    clock
}

fn transport_interval(now: Instant, active_until: Instant, watching: bool) -> Duration {
    let ms = if now < active_until {
        45
    } else if watching || now.duration_since(active_until) < Duration::from_secs(1) {
        250
    } else {
        750
    };
    Duration::from_millis(ms)
}

impl AppState {
    pub(crate) fn enable_timing(&mut self, timing: crate::timing::Timing) {
        self.engine.enable_output_timing();
        self.timing = Some(timing);
    }

    pub(crate) fn timing_event(&self, name: &'static str) {
        if let Some(timing) = &self.timing {
            timing.event(name);
        }
    }

    pub fn new(cx: &mut Context<Self>, library_dir: PathBuf) -> Self {
        Self::new_with_dirs(cx, vec![library_dir])
    }

    pub fn new_with_dirs(cx: &mut Context<Self>, library_dirs: Vec<PathBuf>) -> Self {
        Self::with_library(cx, library_dirs, false)
    }

    /// The opt-in control review gets a null output from the first frame,
    /// without starting a real player and replacing its engine afterwards.
    pub(crate) fn new_silent_review(cx: &mut Context<Self>, dir: PathBuf) -> Self {
        Self::with_library(cx, vec![dir], true)
    }

    fn with_library(cx: &mut Context<Self>, mut library_dirs: Vec<PathBuf>, silent_review: bool) -> Self {
        if library_dirs.is_empty() {
            library_dirs.push(std::env::temp_dir().join("forma-hifi").join("music"));
        }
        let (cfg, settings_store, settings_notice) = settings_store::load(settings_path());
        forma_gpui::prepare_porcelain(cfg.light, cx);
        cfg.ui_language.apply();
        let library_dir = library_dirs[0].clone();
        let playlist_store = playlists_path()
            .map(|p| forma_library::PlaylistStore::load(&p))
            .unwrap_or_default();
        #[cfg(all(windows, not(test)))]
        let engine = if silent_review {
            Engine::spawn(|| Box::new(forma_audio::NullSink::new()))
        } else {
            Engine::spawn(|| Box::new(forma_audio::wasapi_sink::WasapiSink::new()))
        };
        #[cfg(any(not(windows), test))]
        let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));

        let sources = crate::music_sources::Sources::load(app_profile_dir().as_deref());
        let netease = (!cfg!(test) && !silent_review).then(|| Self::source_worker(&library_dir, &sources));
        let workspace_layout = hub::WorkspaceLayoutConfig::load();
        if matches!(cfg.lyric_style, crate::lyrics_page::LyricStyle::Nebbia | crate::lyrics_page::LyricStyle::Doom) {
            crate::lyric_ink::strokes::warm_strokes();
        }
        engine.command(Command::Volume(cfg.volume));
        let volume_sent = Instant::now();
        engine.configure_output(cfg.audio_output.clone());

        let library_scanner = LibraryScanner::new();
        let (playback_queue, last_checkpoint) = PlaybackQueue::load();
        let scan_rx = library_scanner.scan(library_dirs.clone(), last_checkpoint.as_ref().and_then(LastSession::local_resume));
        engine.enable_output_timing();
        let reuse = engine.snapshot();
        let transport_wake = Arc::new(tokio::sync::Notify::new());
        let wake = transport_wake.clone();

        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            let mut last_playing = false;
            let mut last_output_error = None;
            let mut used_fallback = false;
            let mut last_playback_error = None;
            let mut last_track = PathBuf::new();
            let mut last_position = 0.0_f64;
            let mut playback = reuse;
            let mut active_until = last + Duration::from_millis(500);
            let mut watching = false;
            loop {
                // Only back off when the transport and its dependent jobs are idle.
                // User actions interrupt the slow timer even with a hidden main window.
                let interval = transport_interval(Instant::now(), active_until, watching);
                let mut timer = std::pin::pin!(cx.background_executor().timer(interval));
                let mut request = std::pin::pin!(wake.notified());
                let requested = std::future::poll_fn(|cx| {
                    if request.as_mut().poll(cx).is_ready() {
                        return std::task::Poll::Ready(true);
                    }
                    timer.as_mut().poll(cx).map(|_| false)
                }).await;
                let now = Instant::now();
                let elapsed = now.duration_since(last).as_secs_f32();
                last = now;
                if this.update(cx, |state, cx| {
                    state.pump_netease(elapsed, cx);
                    #[cfg(windows)]
                    if !cfg!(test) {
                        state.poll_output_devices(cx);
                    }
                    #[cfg(test)]
                    { state.transport_polls += 1; }
                    state.engine.update_snapshot(&mut playback);
                    state.remember_audio_issue(&playback);
                    state.update_online_stream(&playback, cx);
                    state.sync_gapless_track(&playback, cx);
                    state.finish_seek_checkpoint(&playback);
                    if last_playback_error != playback.playback_error || last_track != playback.track {
                        if let Some(message) = &playback.playback_error
                            && state.active_online_request.is_none()
                            && state.current_track().is_some_and(|track| track.path == playback.track)
                        {
                            state.show_toast(message.to_string(), state.palette().error, cx);
                        }
                        last_playback_error.clone_from(&playback.playback_error);
                    }
                    state.record_output(&playback, cx);
                    if let Some(at) = playback.first_output_at
                        && state.snapshot_matches_track(&playback)
                        && let Some(timing) = &mut state.timing {
                        timing.output_started(at);
                    }
                    if playback.playing && state.last_save.elapsed() >= Duration::from_secs(5) {
                        state.checkpoint_playback(&playback);
                    }
                    if !state.listening_tick(&playback, now, cx) && !state.fm_tick(now, cx) {
                        state.advance_playback(&playback, cx);
                    }
                    #[cfg(target_os = "windows")]
                    state.sync_system_media(&playback, cx);
                    let loudness_active = state.poll_library_manager(cx);
                    if requested || playback.playing || playback.output_reconnecting || playback.stream_waiting
                        || state.scan_rx.is_some() || loudness_active || state.pending_online.is_some()
                        || state.search_loading || !state.downloads.active.is_empty() || state.lyrics_pending
                        || state.lyric_seek_pending(&playback) || state.listening.remaining(now).is_some()
                    {
                        active_until = now + Duration::from_millis(500);
                    }
                    if state.scan_rx.is_some() || loudness_active || last_playing != playback.playing || last_track != playback.track
                        || last_output_error != playback.output_error
                        || (!playback.playing && (last_position - playback.position).abs() > 0.001) {
                        cx.notify();
                    }
                    last_playing = playback.playing;
                    let output_visible = state.has_output_details(cx);
                    watching = output_visible || state.output_list_loading || state.login_open
                        || state.sources.sync.running() || state.sources.pending.is_some()
                        || state.sources.plugin_busy || state.sources.waiting_for_code
                        || matches!(state.sources.collection_load, crate::music_sources::CollectionLoad::Loading);
                    let error = if playback.output_reconnecting { None } else { playback.output_error.clone() };
                    if last_output_error != error {
                        last_output_error = error;
                        if let Some(error) = last_output_error.as_deref() && !output_visible {
                            let text = match error {
                                forma_audio::sink::STRICT_OUTPUT_ERROR => crate::i18n::text("严格独占未能打开，播放已暂停。可在设置中重试或选择共享。", "Exclusive mode failed. Playback paused. Retry in Settings or switch to shared mode."),
                                forma_audio::sink::DOP_OUTPUT_ERROR => crate::i18n::text("DoP 输出不可用，播放已暂停。请检查输出设备。", "DoP is unavailable. Playback paused. Check the output device."),
                                _ => crate::i18n::text("音频输出中断，播放已暂停。请检查输出设备。", "Playback paused. Check your audio device."),
                            };
                            state.show_toast(text, state.palette().error, cx);
                        }
                    }
                    let fallback = playback.output_open && playback.mode == forma_audio::OutputMode::Shared
                        && playback.route.exclusive_error.is_some();
                    if fallback && !used_fallback && !output_visible {
                        state.show_toast(crate::i18n::text("独占未能打开，已使用共享输出。可在输出详情中查看原因。", "Exclusive mode failed. Using shared output. See Audio for details."), state.palette().accent, cx);
                    }
                    used_fallback = fallback;
                    if last_track != playback.track { last_track.clone_from(&playback.track); }
                    last_position = playback.position;
                }).is_err() {
                    break;
                }
            }
        }).detach();

        engine.command(Command::SetDsp(cfg.dsp.clone()));
        let mut snap = engine.snapshot();
        // The audio thread may still be processing the initial volume command.
        snap.volume = cfg.volume;
        let slots = hub::MAX_SLOTS;
        let mut state = Self {
            timing: None,
            engine,
            #[cfg(target_os = "windows")]
            media_controls: None,
            audio_output: cfg.audio_output.clone(),
            last_audio_issue: None,
            device_profiles: cfg.device_profiles,
            download_template_input: None,
            download_search_input: None,
            profile_name_input: None,
            output_list: None,
            #[cfg(windows)]
            output_watch: None,
            output_list_loading: false,
            output_list_error: None,
            tracks: Vec::new(),
            album_shelf: Arc::default(),
            album_info: album_info::Library::load(),
            shelf_cache: Default::default(),
            artist_shelf: Arc::default(),
            folder_shelf: Arc::default(),
            library_nav: Default::default(),
            collection_view: hub::CollectionView::Albums,
            quality_filter: hub::QualityFilter::All,
            codec_filter: None,
            rate_filter: None,
            scan_rx: Some(scan_rx),
            #[cfg(test)]
            transport_polls: 0,
            transport_wake,
            library_scanner,
            session_catalog_is_partial: false,
            selected: None,
            theme_light: cfg.light,
            backdrop_path: cfg.backdrop.clone(),
            backdrop_image: None,
            hub_acoustic_mode: workspace_layout.active == hub::WorkspacePreset::Studio,
            backdrop_error: None,
            desktop_backdrop: cfg!(windows) && cfg.desktop_backdrop,
            video_backdrop_save_resources: cfg.video_backdrop_save_resources,
            applied_background: None,
            #[cfg(target_os = "windows")]
            caption_appearance: None,
            backdrop_generation: 0,
            #[cfg(target_os = "windows")]
            backdrop_video_task: None,
            #[cfg(target_os = "windows")]
            pending_video_backdrop: None,
            #[cfg(target_os = "windows")]
            backdrop_viewport: None,
            surfaces: cfg.surfaces,
            settings_surface: SurfaceTarget::default(),
            glass_drags: Default::default(),
            reduced: cfg.reduced,
            dock_display: cfg.dock_display,
            focus: FocusBank::new(),
            snap,
            playhead: MotionValue::new(0.0, MotionPreset::Precision),
            page_mix: hub::navigation::transition(0.0),
            pl_mix: hub::navigation::transition(0.0),
            bands: vec![0.0; BANDS],
            peaks: PeakHold::new(BANDS),
            meter: forma_audio::StereoMeter::default(),
            meter_peak_hold: [0.0; 2],
            meter_clip_hold: 0.0,
            stereo_tap: Vec::new(),
            dsp: cfg.dsp.clone(),
            last_crossfeed: forma_audio::CrossfeedMode::Default,
            autoeq_error: None,
            tap: Vec::new(),
            lyrics_view: false,
            lyrics_mix: hub::navigation::transition(0.0),
            lyric: None,
            progress_drag: Rc::new(Cell::new(false)),
            full_seek_preview: Rc::new(Cell::new(None)),
            seek_intent: None,
            volume_drag: Rc::new(Cell::new(false)),
            eq_band_drag: Rc::new(Cell::new(None)),
            preamp_drag: Rc::new(Cell::new(false)),
            eq_visual_gains: cfg
                .dsp
                .bands
                .iter()
                .map(|b| MotionValue::new(b.gain_db, MotionPreset::Precision).with_critical_damping())
                .collect(),
            eq_visual_preamp: MotionValue::new(cfg.dsp.preamp_db, MotionPreset::Precision)
                .with_critical_damping(),
            play_breath: MotionValue::new(0.0, MotionPreset::Gentle).with_bounded_spring(),
            play_motion: Default::default(),
            seek_ui: Default::default(),
            analysis: Default::default(),
            sonic: Default::default(),
            atlas: Default::default(),
            settings_section: 0,
            clips: Default::default(),
            versions: versions::Versions::load(),
            workshop: Default::default(),
            editor: hub::editor::Editor::new(cx),
            radio: Default::default(),
            auto_scene: track_visual::AutoScene::new(cfg.auto_scene),
            toast: ToastState::new(),
            toast_accent: 0x2fb36d,
            like_pop_gen: 0,
            collection_reveal: hub::navigation::transition(1.0),
            last: Instant::now(),
            frame_cadence: 1.0 / 60.0,
            #[cfg(test)]
            capture_step: None,
            last_render_animated: false,
            ambient_wake: None,
            library_dir,
            library_dirs,
            playlist_store,
            library_mgr: crate::library_mgr::LibraryManagerUi::default(),
            maintenance: maintenance::Maintenance::load(app_profile_dir()),
            vw: 1200.0,
            vh: 700.0,
            content_top: 0.0,
            flow_t: 0.0,
            local_artwork: RefCell::new(LocalArtwork::default()),
            hub_focus: cx.focus_handle(),
            hub_canvas: {
                let mut canvas = SpatialCanvas::new([1104.0, 604.0], 0.8, [0.0, 0.0], hub::ZMIN, 2.6);
                canvas.zoom = hub::navigation::PRESET.spring_from(canvas.zoom.position);
                canvas.center = canvas.center.map(|axis| hub::navigation::PRESET.spring_from(axis.position));
                canvas.with_bounded_springs()
            },
            hub_card_focus: None,
            hub_page_target: None,
            hub_page_open: false,
            hub_page_wheel_zoom: hub::PAGE_FOCUS_ZOOM,
            hub_returning: false,
            play_morph: None,
            play_closing: false,
            hub_play_handoff: None,
            play_return: None,
            hub_playlist: None,
            hub_album: None,
            album_tools: false,
            hub_detail_closing: false,
            recommendation_leave: None,
            recommendation_mix: hub::navigation::transition(1.0),
            studio_mix: hub::navigation::transition(1.0),
            hub_card_path: None,
            page_exchange: None,
            album_tracks_scroll: gpui::UniformListScrollHandle::new(),
            recommendation_tracks_scroll: gpui::UniformListScrollHandle::new(),
            album_wheel_close: None,
            content_wheel_scroll: None,
            hub_queue_scroll: gpui::UniformListScrollHandle::new(),
            hub_recommendations_scroll: gpui::ScrollHandle::new(),
            hub_shelf_scroll: gpui::ScrollHandle::new(),
            hub_compact_shelf_scroll: gpui::ScrollHandle::new(),
            settings_scrolls: std::array::from_fn(|_| gpui::ScrollHandle::new()),
            reveal_device_profiles: false,
            hub_stack: Vec::new(),
            hub_in: [hub::navigation::transition(1.0); hub::ENTITY_COUNT],
            hub_in_off: [[0.0, 0.0]; hub::ENTITY_COUNT],
            hub_in_delay: [0.0; hub::ENTITY_COUNT],
            hub_lib_kind: LibKind::Songs,
            hub_lib_sel: None,
            hub_lib_morph: {
                let mut m = MorphLayout::new();
                for (i, r) in hub::lib_pill_targets(0).into_iter().enumerate() {
                    m.add(i as u64, r, 6.0);
                }
                m
            },
            hub_fitted: false,
            hub_slots: vec![[
                hub::navigation::transition(0.0),
                hub::navigation::transition(0.0),
                hub::navigation::transition(0.0),
            ]; slots],
            hub_slot_tx: vec![0.0; slots],
            hub_slot_ty: vec![0.0; slots],
            hub_slot_to: vec![0.0; slots],
            hub_slot_delay: vec![0.0; slots],
            hub_slot_pending: vec![false; slots],
            hub_drag: None,
            hub_drag_moved: 0.0,
            hub_drag_vel: [0.0, 0.0],
            hub_drag_last: None,
            workspace_preset: workspace_layout.active,
            workspace_motion: hub::WorkspaceMotion::new(workspace_layout.active),
            workspace_layout,
            hub_edit_mode: false,
            hub_edit_drag: None,
            online_home: None,
            online_songs: Vec::new(),
            browsing_fm: false,
            fm: Default::default(),
            studio: Default::default(),
            online_title: String::new(),
            online_open: false,
            thumbnails: Default::default(),
            online_covers: HashMap::new(),
            online_status: crate::i18n::service_hint().into(),
            online_scroll: ScrollModel::new(320.0, 0.0),
            online_sel: None,
            online_queue: Vec::new(),
            online_queue_pos: 0,
            manual_queue: VecDeque::new(),
            track_visual: track_visual::TrackVisuals::new(cfg.lyric_style, cfg.stage_backdrop_mode),
            listening: listening_tools::ListeningTools::new(),
            itinerary: itinerary::Itinerary::load(),
            preferred_versions: preferred_versions::Preferences::load(),
            saved_queues: saved_queues::SavedQueues::load(),
            repair: playlist_repair::Review::default(),
            playlist_manager: None,
            collection: collection::Collection::load(),
            next_queue_id: 0,
            advance_guard: false,
            pending_online: None,
            online_buffering: false,
            online_wait_started: None,
            playback_generation: 0,
            stage_clock: Default::default(),
            active_online_request: None,
            online_prefetch: None,
            online_play_error: None,
            lyrics_pending: false,
            lyric_sources: LyricSources::default(),
            desktop_lyrics: None,
            desktop_lyrics_error: false,
            desktop_lyrics_dark_ink: cfg.desktop_lyrics_dark_ink,
            desktop_lyrics_backing: cfg.desktop_lyrics_backing,
            desktop_lyrics_locked: false,
            desktop_lyrics_topmost: cfg.desktop_lyrics_topmost,
            desktop_lyrics_two_line: cfg.desktop_lyrics_two_line,
            desktop_lyrics_font_scale: cfg.desktop_lyrics_font_scale,
            desktop_lyrics_theme: cfg.desktop_lyrics_theme,
            show_translation: cfg.show_translation,
            show_romanization: cfg.show_romanization,
            word_reveal: cfg.word_reveal,
            writing: cfg.writing,
            scenes: crate::scene_engine::SceneEngine::new(cfg.scenes),
            login_mix: hub::navigation::transition(0.0),
            settings_open: false,
            dialog_focus_pending: false,
            output_detail_scroll: gpui::ScrollHandle::new(),
            last_save: Instant::now(),
            last_checkpoint,
            history: PlaybackHistory::load(),
            online_resume_position: None,
            local_requested_at: None,
            lyric_browse: None,
            lyric_scroll_spring: MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
            audio_energy: (0.0, 0.0),
            audio_envelope: crate::lyric_backdrop::AudioEnvelope::default(),
            lyric_style: cfg.lyric_style,
            lyric_fonts: cfg.lyric_fonts,
            stage_backdrop_mode: cfg.stage_backdrop_mode,
            stage_backdrop: crate::lyric_backdrop::StageBackdropCache::default(),
            backdrop_suspended: false,
            wallpaper_backdrop: Default::default(),
            immersive: crate::immersive::ImmersiveState::new(cx),
            song_palette: NEUTRAL_ART_LIGHT,
            palette_motion: PaletteMotion::new(NEUTRAL_ART_LIGHT),
            stage_flow: crate::lyric_backdrop::StageFlow::default(),
            search_input: cx.new(|cx| {
                SearchInput::new(
                    gpui::ElementId::Name("hifi:search".into()),
                    crate::i18n::search_hint(),
                    base_palette(true),
                    cx,
                ).flat()
            }),
            search: String::new(),
            search_open: false,
            page_origin_camera: None,
            library_search_anchor: Rc::new(Cell::new(None)),
            search_origin: None,
            search_card_motion: None,
            search_from_library: false,
            search_mix: hub::navigation::transition(0.0),
            result_mix: hub::navigation::transition(0.0),
            local_result_mix: hub::navigation::transition(0.0),
            online_result_mix: hub::navigation::transition(0.0),
            version_mix: hub::navigation::transition(0.0),
            result_query: String::new(),
            search_update_pending: false,
            search_focus_pending: false,
            hub_focus_pending: false,
            search_return_focus: None,
            downloads: crate::downloads::Manager::open(app_profile_dir().map(|d| d.join("downloads-v1.json"))),
            download_status: String::new(),
            download_scan_pending: false,
            search_online: Vec::new(),
            results: Default::default(),
            known: Default::default(),
            relay: Default::default(),
            search_local: Vec::new(),
            search_clips: Vec::new(),
            search_lyrics: Vec::new(),
            search_scope: SearchScope::All,
            search_selected: None,
            search_keyboard_scroll: false,
            search_scroll: gpui::ScrollHandle::new(),
            search_loading: false,
            search_error: None,
            search_generation: 0,
            search_debounce: None,
            search_index: SearchIndex::default(),
            local_paths: HashMap::new(),
            offline: Default::default(),
            playing_download: false,
            local_search: None,
            now_online: None,
            liked_online_ids: HashSet::new(),
            muted_volume: None,
            volume_request: Some((cfg.volume, volume_sent)),
            online_quality: cfg.quality,
            now_quality: String::new(),
            shuffle: cfg.shuffle,
            shuffle_played: HashSet::new(),
            repeat: cfg.repeat,
            last_settings: Instant::now(),
            settings_store,
            sources,
            netease,
            login_open: false,
            login_qr: None,
            login_status: crate::i18n::signed_out().into(),
            login_confirmed: false,
            login_poll: 0.0,
            overlay: cx.new(|_| OverlayState::new()),
        };
        state.reload_scenes(false, cx);
        state.restore_queue(playback_queue, cx);
        if let Some(path) = state.backdrop_path.clone() {
            state.load_backdrop(path, cx);
        }
        if let Some(notice) = settings_notice {
            state.show_toast(notice.message(), state.palette().error, cx);
        }
        state
    }

    // Reuse the transport wakeup. Only watch while an output surface is open,
    // including when a paused engine has parked its own audio thread.
    fn has_output_details(&self, cx: &Context<Self>) -> bool {
        (self.hub_page_open && self.hub_page_target == Some(3) && self.settings_section == 0)
            || (self.immersive.sheet_open && self.immersive.sheet_tab == 4)
            || self.overlay.read(cx).is_visible()
    }

    #[cfg(windows)]
    fn poll_output_devices(&mut self, cx: &mut Context<Self>) {
        if !self.has_output_details(cx) {
            self.output_watch = None;
        } else if !self.output_list_loading
            && self.output_watch.as_ref().is_none_or(|watch| watch.take_change())
        {
            self.refresh_output_devices(cx);
        }
    }

    pub fn refresh_output_devices(&mut self, cx: &mut Context<Self>) {
        if self.output_list_loading { return; }
        // GPUI initializes OLE on the UI thread. Register before enumeration so
        // a change during the background read triggers another pass.
        #[cfg(windows)]
        self.output_watch.get_or_insert_with(forma_audio::wasapi_sink::OutputDeviceWatch::subscribe);
        self.output_list_loading = true;
        let enumerate = cx.background_executor().spawn(async { forma_audio::output_device_list() });
        cx.spawn(async move |this, cx| {
            let result = enumerate.await;
            let _ = this.update(cx, |state, cx| {
                state.output_list_loading = false;
                match result {
                    Ok(list) => {
                        state.output_list = Some(list);
                        state.output_list_error = None;
                    }
                    Err(error) => {
                        state.output_list = None;
                        state.output_list_error = Some(error);
                    }
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub fn apply_audio_output(&mut self, cx: &mut Context<Self>) {
        self.engine.configure_output(self.audio_output.clone());
        self.save_settings();
        if self.has_output_details(cx) {
            cx.notify();
            return;
        }
        let mode_lbl = match self.audio_output.mode {
            forma_audio::OutputMode::Exclusive if self.audio_output.requires_exclusive() => crate::i18n::text("已选择严格独占", "Strict exclusive mode selected"),
            forma_audio::OutputMode::Exclusive => crate::i18n::text("已选择独占优先", "Prefer exclusive mode"),
            forma_audio::OutputMode::Shared => crate::i18n::text("已选择 WASAPI 共享模式", "WASAPI shared mode selected"),
        };
        let accent = if self.audio_output.mode == forma_audio::OutputMode::Exclusive {
            0x9c6ade
        } else {
            0x2fb36d
        };
        self.show_toast(mode_lbl, accent, cx);
    }

    fn load_backdrop(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.backdrop_generation = self.backdrop_generation.wrapping_add(1);
        let generation = self.backdrop_generation;
        #[cfg(target_os = "windows")]
        {
            self.backdrop_video_task.take();
            self.backdrop_viewport.take();
            self.pending_video_backdrop.take();
            if crate::video_backdrop::is_video(&path) {
                self.pending_video_backdrop = Some(path);
                cx.notify();
                return;
            }
        }
        let source = path.clone();
        let decode = cx.background_executor().spawn(async move {
            crate::visual::load_backdrop_file(&source)
        });
        cx.spawn(async move |this, cx| {
            let image = decode.await;
            let _ = this.update(cx, |state, cx| {
                if generation != state.backdrop_generation { return; }
                if let Some(image) = image {
                    if let Some(old) = state.backdrop_image.replace(image) { cx.drop_image(old, None); }
                    state.backdrop_path = Some(path);
                    state.backdrop_error = None;
                    state.save_settings();
                } else {
                    state.backdrop_error = Some(crate::i18n::text("无法读取图片，请重新选择", "Can’t read this image. Choose another.").into());
                }
                cx.notify();
            });
        }).detach();
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn update_video_backdrop(&mut self, window: &Window, cx: &mut Context<Self>) {
        // A full-bleed static performance covers the wallpaper. Stop decoding
        // only after the transition, and resume on the first outgoing frame.
        let covered = self.immersive.phase() >= 1.0 && self.lyrics_view
            && self.lyric_style.has_performance() && self.reduced_stage_motion()
            && (self.lyric.is_some() || self.instrumental_active());
        if !window.is_visible() || covered || crate::desktop::mini_open(cx) {
            if let Some(sender) = &self.backdrop_viewport {
                sender.send_if_modified(|viewport| viewport.take().is_some());
            }
            return;
        }
        let logical = window.viewport_size();
        let dpr = window.scale_factor();
        let pixels = (
            (f32::from(logical.width) * dpr).round() as u32,
            (f32::from(logical.height) * dpr).round() as u32,
        );
        if pixels.0 == 0 || pixels.1 == 0 {
            return;
        }
        let viewport = crate::video_backdrop::Viewport {
            pixels,
            save_resources: self.video_backdrop_save_resources,
        };
        if let Some(sender) = &self.backdrop_viewport {
            sender.send_if_modified(|size| {
                if *size == Some(viewport) {
                    return false;
                }
                *size = Some(viewport);
                true
            });
        }
        let Some(path) = self.pending_video_backdrop.take() else { return; };
        let generation = self.backdrop_generation;
        let (sender, size) = tokio::sync::watch::channel(Some(viewport));
        self.backdrop_viewport = Some(sender);
        let mut frames = crate::video_backdrop::open(path.clone(), size);
        self.backdrop_video_task = Some(cx.spawn(async move |this, cx| {
            let mut first = true;
            while let Some(frame) = frames.recv().await {
                let active = this.update(cx, |state, cx| {
                    if generation != state.backdrop_generation {
                        return false;
                    }
                    match frame {
                        Ok(image) => {
                            if state.backdrop_viewport.as_ref().is_some_and(|viewport| viewport.borrow().is_none()) {
                                return true;
                            }
                            if let Some(old) = state.backdrop_image.replace(image) {
                                cx.drop_image(old, None);
                            }
                            if first {
                                first = false;
                                state.backdrop_path = Some(path.clone());
                                state.backdrop_error = None;
                                state.save_settings();
                            }
                        }
                        Err(error) => state.backdrop_error = Some(crate::ui_format!("无法播放视频背景（{error}）", "Video background unavailable ({error})")),
                    }
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        }));
    }

    pub fn pick_backdrop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true, directories: false, multiple: false, prompt: Some(crate::i18n::text("选择全景背景", "Choose background").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await && let Some(path) = paths.into_iter().next() {
                let _ = this.update(cx, |state, cx| state.load_backdrop(path, cx));
            }
        }).detach();
    }

    fn release_backdrop(&mut self, cx: &mut Context<Self>) {
        self.backdrop_generation = self.backdrop_generation.wrapping_add(1);
        #[cfg(target_os = "windows")]
        {
            self.backdrop_video_task.take();
            self.backdrop_viewport.take();
            self.pending_video_backdrop.take();
        }
        if let Some(image) = self.backdrop_image.take() { cx.drop_image(image, None); }
        self.backdrop_error = None;
    }

    pub fn toggle_desktop_backdrop(&mut self, cx: &mut Context<Self>) {
        self.desktop_backdrop = !self.desktop_backdrop;
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn hub_playback_exposes_desktop(&self) -> bool {
        cfg!(windows) && self.desktop_backdrop
    }

    fn playback_exposes_desktop(&self) -> bool {
        cfg!(windows) && self.desktop_backdrop
    }

    pub(crate) fn home_wallpaper_opacity(&self) -> f32 {
        if self.playback_exposes_desktop() { 0.62 } else { 1. }
    }

    pub(crate) fn surface_backdrop(&self, immersive: bool) -> Option<&forma_ui::GlassBackdropFrame> {
        if immersive {
            self.stage_backdrop.frame()
        } else if self.backdrop_path.is_some() || self.backdrop_image.is_some() {
            self.wallpaper_backdrop.frame()
        } else if self.hub_playback_exposes_desktop() || self.stage_backdrop_mode.is_stage_only() {
            None
        } else {
            self.stage_backdrop.frame()
        }
    }

    pub fn clear_backdrop(&mut self, cx: &mut Context<Self>) {
        self.release_backdrop(cx);
        self.backdrop_path = None;
        self.desktop_backdrop = false;
        self.save_settings();
        cx.notify();
    }

    fn login_send(&mut self, req: netease::Req) {
        self.transport_wake.notify_one();
        if self.netease.is_none() {
            self.netease = Some(Self::source_worker(&self.library_dir, &self.sources));
        }
        if !self.netease.as_ref().is_some_and(|w|w.tx.send(req).is_ok()) {
            self.sources.pending=None;
            self.sources.plugin_busy=false;
            self.sources.waiting_for_code=false;
            self.sources.sync = SyncStatus::Idle;
            self.login_status=crate::i18n::text("音乐源服务未启动，请重试", "Music service unavailable. Try again.").into();
            self.sources.message=Some(self.login_status.clone());
            self.netease=None;
        }
    }

    fn same_song(a: &netease::OnlineSong, b: &netease::OnlineSong) -> bool {
        a.provider == b.provider && a.id == b.id
    }

    fn queue_from_list(song: &netease::OnlineSong, list: &[netease::OnlineSong]) -> Option<usize> {
        list.iter().position(|s| Self::same_song(s, song))
    }

    pub fn play_online(&mut self, song: netease::OnlineSong, cx: &mut Context<Self>) {
        if !self.can_start_online(&song) {
            self.unavailable_song(cx);
            return;
        }
        // A song ID may occur in multiple sources. Only an explicit FM action starts a feed.
        let mut queue: Vec<netease::OnlineSong> = Vec::new();
        let mut pos = 0usize;
        if let Some(index) = Self::queue_from_list(&song, &self.online_songs).filter(|_| !self.browsing_fm) {
            queue = self.online_songs.clone();
            pos = index;
        } else if let Some(home) = &self.online_home {
            if let Some(index) = Self::queue_from_list(&song, &home.daily) {
                queue = home.daily.clone();
                pos = index;
            }
        }
        if queue.is_empty() {
            queue = vec![song.clone()];
            pos = 0;
        }
        self.start_online_order(song, true, cx, |state| {
            state.online_queue = queue;
            state.online_queue_pos = pos;
        });
    }

    fn online_prefetch_target(&self, current: &netease::OnlineSong) -> Option<OnlineId> {
        if self.listening.blocks_next()
            || self.repeat == RepeatMode::One
            || (self.itinerary.scoped && self.manual_queue.is_empty())
        {
            return None;
        }
        let next = match self.manual_queue.front().map(|entry| &entry.track) {
            Some(QueueTrack::Online(song)) => Some(song),
            Some(QueueTrack::Local(_, _)) => None,
            None if self.shuffle => None,
            None => self.sequential_next_index(self.online_queue_pos, self.online_queue.len())
                .and_then(|index| self.online_queue.get(index)),
        };
        next.filter(|next| !Self::same_song(next, current)
            && self.sources.selection.added.contains(&next.provider)
            && self.offline_for_play(next).is_none())
            .map(|next| OnlineId { provider: next.provider.clone(), id: next.id.clone() })
    }

    fn send_play(&mut self, song: netease::OnlineSong, open_player: bool, cx: &mut Context<Self>) -> bool {
        self.send_play_from(song, None, open_player, cx)
    }

    fn send_play_from(&mut self, song: netease::OnlineSong, resume: Option<f64>, open_player: bool, cx: &mut Context<Self>) -> bool {
        self.send_play_with_order(song, resume, open_player, cx, |_| {})
    }

    fn send_play_with_order(
        &mut self, song: netease::OnlineSong, resume: Option<f64>, open_player: bool,
        cx: &mut Context<Self>, install: impl FnOnce(&mut Self),
    ) -> bool {
        if (self.downloads.prefer_local || !self.sources.selection.added.contains(&song.provider))
            && let Some(i) = self.present_download(&song) {
            install(self);
            self.start_downloaded_song(song, i, resume, open_player, cx);
            return true;
        }
        if !self.sources.selection.added.contains(&song.provider) {
            self.unavailable_song(cx);
            return false;
        }
        if !self.request_online_audio_with_order(&song, open_player, cx, install) { return false; }
        self.relay = relay::Relay::new(&song);
        // The queue has advanced even if the new stream is still buffering.
        self.checkpoint_online_request(song, resume);
        true
    }

    // Retries and alternate sources belong to the same selection.
    fn request_online_audio(&mut self, song: &netease::OnlineSong, open_player: bool, cx: &mut Context<Self>) -> bool {
        self.request_online_audio_with_order(song, open_player, cx, |_| {})
    }

    fn request_online_audio_with_order(
        &mut self, song: &netease::OnlineSong, open_player: bool, cx: &mut Context<Self>,
        install: impl FnOnce(&mut Self),
    ) -> bool {
        self.transport_wake.notify_one();
        let requested = self.timing.as_ref().map(|_| Instant::now());
        let request = self.playback_generation.wrapping_add(1);
        let (prefetch, next_source) = tokio::sync::watch::channel(None);
        let sent = self.netease.as_ref().is_some_and(|worker| worker.playback.send(
            netease::PlaybackControl::Play(netease::PlaybackRequest {
                request,
                song: song.clone(),
                quality: self.online_quality,
                lyric_providers: if self.sources.selection.richer_lyrics { self.sources.selection.providers() } else { Vec::new() },
                next_source,
            }),
        ).is_ok());
        self.online_play_error = (!sent).then(|| crate::i18n::text("在线播放服务不可用", "Streaming unavailable").into());
        if sent {
            install(self);
            let _ = prefetch.send_replace(self.online_prefetch_target(song));
            self.online_prefetch = Some(prefetch);
            self.begin_song_request(song, request, requested, None, cx);
        }
        if sent && open_player {
            self.goto_play_room(cx);
        }
        cx.notify();
        sent
    }

    fn begin_song_request(&mut self, song: &netease::OnlineSong, request: u64, requested: Option<Instant>, local: Option<PathBuf>, cx: &mut Context<Self>) {
        self.playback_generation = request;
        self.fm.cancel_wait();
        self.listening.reset_marks();
        self.playing_download = local.is_some();
        if let (Some(timing), Some(at)) = (&mut self.timing, requested) {
            timing.playback_requested(if self.playing_download { "local_first_output" } else { "online_first_output" }, at);
        }
        self.local_requested_at = None;
        self.engine.command(Command::Stop);
        self.selected = None;
        self.now_online = None;
        self.now_quality.clear();
        self.active_online_request = Some(request);
        self.pending_online = Some(song.clone());
        self.online_status = crate::ui_format!("正在获取音频：{}", "Loading audio · {}", song.title);
        self.prepare_lyric_sources(request, TrackKey::online(song), LyricQuery::from(song), local, cx);
        if let Some(image) = self.online_covers.remove("now") {
            cx.drop_image(image, None);
        }
        self.song_palette = NEUTRAL_ART_LIGHT;
        self.full_seek_preview.set(None);
        self.seek_intent = None;
        self.ensure_fm_tail(cx);
    }

    fn cancel_online_request(&mut self) {
        self.playing_download = false;
        self.online_prefetch = None;
        if self.active_online_request.take().is_some() && let Some(worker) = &self.netease {
            let _ = worker.playback.send(netease::PlaybackControl::Cancel);
        }
        if self.pending_online.take().is_some() {
            // AudioReady may already have installed an unconfirmed alternate.
            self.now_online = self.online_queue.get(self.online_queue_pos).map(Self::paused_online_track);
            self.online_resume_position.get_or_insert(0.);
            self.now_quality.clear();
            self.seek_intent = None;
        }
        self.lyrics_pending = false;
    }

    fn update_online_stream(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if self.engine.take_stream_failure().is_some_and(|request| self.active_online_request == Some(request)) {
            let position = (playback.stream_ready == self.active_online_request && playback.position > 0.0)
                .then_some(playback.position);
            self.interrupted_stream(position, cx);
        } else if !self.relay.waiting && playback.stream_ready.is_some() && playback.stream_ready == self.active_online_request
            && let Some(song) = self.pending_online.take() {
            self.online_status = if self.playing_download {
                crate::ui_format!("离线播放 · {}", "Offline · {}", song.title)
            } else if self.now_online.as_ref().is_some_and(|track| track.preview) {
                crate::ui_format!("正在播放 {} · 试听片段（需会员或版权受限）", "Playing a preview of {} · Subscription or rights restrictions", song.title)
            } else {
                crate::ui_format!("正在播放 {}", "Playing {}", song.title)
            };
            // A speculative alternate must not replace the saved song on
            // failure, cancellation or exit before the stream is ready.
            let mut changed = false;
            if let Some(entry) = self.online_queue.get_mut(self.online_queue_pos)
                && !Self::same_song(entry, &song) {
                *entry = song;
                changed = true;
            }
            self.online_resume_position = None;
            self.checkpoint_playback(playback);
            let played = self.shuffle_played.len();
            self.remember_shuffled(self.online_queue_pos);
            self.fm.playing();
            if let Some(message) = self.relay.success() {
                self.show_toast(message, self.palette().accent, cx);
            }
            // The order was already saved when the request was accepted.
            if changed || played != self.shuffle_played.len() {
                self.save_queue(false);
            }
            cx.notify();
        }

        // A packet can briefly wait for the download even with enough samples
        // queued for the device. Only show buffering for a sustained shortage.
        let waiting = self.pending_online.is_none()
            && self.active_online_request.is_some()
            && playback.stream_ready == self.active_online_request
            && playback.playing && playback.stream_waiting && playback.buffered <= 0.04;
        let buffering = if waiting {
            self.online_wait_started.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(160)
        } else {
            self.online_wait_started = None;
            false
        };
        if buffering != self.online_buffering {
            self.online_buffering = buffering;
            cx.notify();
        }
    }

    fn restore_last_session(&mut self, i: usize, pos: f64, cx: &mut Context<Self>) {
        let t = &self.tracks[i];
        let path = t.path.clone();
        let query = LyricQuery { title: t.title.clone(), artist: t.artist.clone(), duration: t.duration };
        self.selected = Some(i);
        self.pending_online = None;
        self.active_online_request = None;
        self.online_play_error = None;
        self.lyrics_pending = false;
        self.lyric_browse = None;
        self.full_seek_preview.set(None);
        self.seek_intent = None;
        self.now_online = None;
        self.online_queue.clear();
        self.online_queue_pos = 0;
        self.now_quality.clear();
        self.song_palette = NEUTRAL_ART_LIGHT;
        let checkpoint = LastSession::Local(absolute_session_path(&path), pos, t.cue_start);
        let migrated = self.playback_generation == 0
            && self.last_checkpoint.as_ref().is_some_and(|old| !old.same_track(&checkpoint));
        self.playback_generation = self.playback_generation.wrapping_add(1);
        if migrated { checkpoint.save(false); }
        self.last_checkpoint = Some(checkpoint);
        if migrated { self.save_queue(false); }
        let range = t.cue_start.map(|start| (start, t.cue_end));
        self.engine.command(Command::SetTrackReplayGain(t.replay_gain()));
        self.resume_history(pos);
        self.prepare_lyric_sources(self.playback_generation, TrackKey::local(&path), query, Some(path.clone()), cx);
        self.engine.command(match range {
            Some((start, end)) => Command::LoadRangePaused { path, start, end, position: pos },
            None => Command::LoadPaused { path, position: pos },
        });
        self.refresh_playback_successor();
        cx.notify();
    }

    fn paused_online_track(song: &netease::OnlineSong) -> NowPlaying {
        NowPlaying {
            title: song.title.clone(),
            artist: song.artist.clone(),
            path: PathBuf::new(),
            preview: false,
            provider: Some(song.provider.clone()),
            id: Some(song.id.clone()),
        }
    }

    fn restore_online_session(&mut self, song: netease::OnlineSong, pos: f64, cx: &mut Context<Self>) {
        self.now_online = Some(Self::paused_online_track(&song));
        self.selected = None;
        if !self.online_queue.get(self.online_queue_pos).is_some_and(|s| Self::same_song(s, &song)) {
            if let Some(index) = Self::queue_from_list(&song, &self.online_queue) {
                self.online_queue_pos = index;
            } else {
                self.online_queue = vec![song.clone()];
                self.online_queue_pos = 0;
            }
        }
        let pos = if song.duration > 0.0 && pos >= song.duration { 0.0 } else { pos };
        self.online_resume_position = Some(pos);
        self.snap.position = pos;
        self.snap.duration = song.duration;
        self.playhead.jump_to(pos as f32);
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.prepare_lyric_sources(self.playback_generation, TrackKey::online(&song), LyricQuery::from(&song), None, cx);
        self.last_checkpoint = Some(LastSession::Online(song, pos));
        self.resume_history(pos);
        cx.notify();
    }

    pub(crate) fn step_playback(&mut self, delta: i64, cx: &mut Context<Self>) {
        let prior = self.stage_song_id();
        self.step_queue(delta, cx);
        let song = self.stage_song_id();
        if song != prior {
            self.play_motion.stepped(song, delta);
        }
    }

    fn step_queue(&mut self, delta: i64, cx: &mut Context<Self>) {
        if delta < 0 && self.play_previous_queued(cx) { return; }
        if delta > 0 && self.play_next_manual(cx) {
            return;
        }
        if self.itinerary.scoped {
            if delta > 0 && self.personal_fm_active() {
                self.await_fm_tail(true, cx);
            } else if delta > 0 && self.repeat == RepeatMode::All { self.cycle_scope(cx); }
            return;
        }
        if !self.online_queue.is_empty() {
            self.online_step(delta, cx);
        } else if self.shuffle && delta != 0 && self.selected.is_some() {
            if let Some(i) = self.next_shuffled(self.selected.unwrap_or(0), self.tracks.len(), true) {
                self.play_index_in(i, false, cx);
            }
        } else if let Some(index) = self.next_local_index(self.selected.unwrap_or(0), delta, true) {
            self.play_index_in(index, false, cx);
        }
    }

    pub(crate) fn can_step_playback(&self, direction: i64) -> bool {
        if direction < 0 && !self.itinerary.previous.is_empty() { return true; }
        if self.itinerary.scoped {
            return direction > 0 && (self.personal_fm_active() || !self.manual_queue.is_empty()
                || (self.repeat == RepeatMode::All && !self.itinerary.previous.is_empty()));
        }
        (direction > 0 && !self.manual_queue.is_empty())
            || if self.online_queue.is_empty() { self.tracks.len() > 1 } else { self.online_queue.len() > 1 }
    }

    pub(crate) fn queue_track(&mut self, track: QueueTrack, place: QueuePlacement, cx: &mut Context<Self>) {
        self.materialize_tail();
        self.saved_queues.invalidate_undo();
        self.next_queue_id = self.next_queue_id.wrapping_add(1);
        let entry = QueuedTrack { id: self.next_queue_id, track };
        let message = match place {
            QueuePlacement::Next => {
                self.manual_queue.push_front(entry);
                crate::i18n::text("将在下一首播放", "Playing next")
            }
            QueuePlacement::Tail => {
                self.manual_queue.push_back(entry);
                crate::i18n::text("已加入队尾", "Added to queue")
            }
        };
        self.refresh_playback_successor();
        self.save_queue(false);
        self.show_toast(message, self.palette().accent, cx);
    }

    pub(crate) fn edit_queue(&mut self, id: u64, move_by: Option<isize>, cx: &mut Context<Self>) {
        let Some(index) = self.manual_queue.iter().position(|entry| entry.id == id) else { return };
        if let Some(delta) = move_by {
            let Some(target) = index.checked_add_signed(delta).filter(|&i| i < self.manual_queue.len()) else { return };
            self.manual_queue.swap(index, target);
        } else {
            self.manual_queue.remove(index);
            self.ensure_fm_tail(cx);
        }
        self.save_queue(false);
        self.refresh_playback_successor();
        cx.notify();
    }

    pub(crate) fn play_manual_entry(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(index) = self.manual_queue.iter().position(|entry| entry.id == id) {
            self.play_manual_entry_at(index, cx);
            self.refresh_playback_successor();
            cx.notify();
        }
    }

    fn play_next_manual(&mut self, cx: &mut Context<Self>) -> bool {
        if self.manual_queue.is_empty() { return false; }
        // Keep missing files and removed providers in their original queue.
        let available = self.manual_queue.iter().position(|entry| self.queued_track_available(&entry.track));
        if let Some(index) = available {
            // A rejected request has already restored the item. Do not also
            // wrap the queue or fall through to a different song.
            self.play_manual_entry_at(index, cx);
            true
        } else if self.personal_fm_active()
            || (self.itinerary.scoped && self.repeat == RepeatMode::All
                && (self.itinerary.previous.iter().any(|t| self.queued_track_available(t))
                    || self.current_queue_track().is_some_and(|t| self.queued_track_available(&t)))) {
            // An unavailable tail should not block a new FM batch or repeat.
            false
        } else {
            self.show_toast(crate::i18n::text("待播曲目暂时不可用，已保留队列", "Queued track unavailable. Your queue was kept."), self.palette().text_muted, cx);
            true
        }
    }

    fn play_manual_entry_at(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        if let Some(QueueTrack::Local(path, cue)) = self.manual_queue.get(index).map(|e| &e.track)
            && self.find_local_track(path, *cue).is_none() {
            self.show_toast(crate::i18n::text("曲目暂时不可用，已保留队列", "Track unavailable. Your queue was kept."), self.palette().accent, cx);
            return true;
        }
        let Some(entry) = self.manual_queue.remove(index) else { return false };
        let back = self.itinerary.previous.len();
        self.remember_departure();
        match &entry.track {
            QueueTrack::Local(path, cue_start) => {
                let Some(index) = self.find_local_track(path, *cue_start) else { self.save_queue(false); return false };
                self.play_index_in(index, false, cx);
            }
            QueueTrack::Online(song) => {
                let previous_pos = self.online_queue_pos;
                let previous_queue = if let Some(index) = Self::queue_from_list(song, &self.online_queue) {
                    self.online_queue_pos = index;
                    None
                } else {
                    self.online_queue_pos = 0;
                    Some(std::mem::replace(&mut self.online_queue, vec![song.clone()]))
                };
                if !self.send_play(song.clone(), false, cx) {
                    if let Some(queue) = previous_queue {
                        self.online_queue = queue;
                    }
                    self.online_queue_pos = previous_pos;
                    self.manual_queue.insert(index, entry);
                    self.itinerary.previous.truncate(back);
                    return false;
                } else if previous_queue.is_some() {
                    self.shuffle_played.clear();
                }
            }
        }
        self.saved_queues.invalidate_undo();
        self.ensure_fm_tail(cx);
        if !self.online_queue.is_empty() { self.save_queue(false); }
        true
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn apply_system_media_command(
        &mut self,
        command: crate::media_controls::MediaCommand,
        cx: &mut Context<Self>,
    ) {
        use crate::media_controls::MediaCommand;
        self.refresh_transport_snapshot();
        let playing = self.engine.requested_playing();
        match command {
            MediaCommand::Play if !playing && self.pending_online.is_none() => {
                self.toggle_from_snapshot(false, false, cx);
            }
            MediaCommand::Pause if self.pending_online.is_some() => self.toggle_from_snapshot(false, playing, cx),
            MediaCommand::Pause if playing || self.fm.waiting() => {
                self.fm.cancel_wait();
                self.transport_wake.notify_one();
                self.engine.command(Command::Pause);
                self.checkpoint_playback(&self.engine.snapshot());
                cx.notify();
            }
            MediaCommand::Step(delta) if self.can_step_playback(delta) => self.step_playback(delta, cx),
            MediaCommand::Seek(time) => self.commit_seek(time, cx),
            _ => {}
        }
    }

    #[cfg(target_os = "windows")]
    fn sync_system_media(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if self.media_controls.is_none() {
            return;
        }
        let generation = self.playback_generation;
        let artwork = if self.pending_online.is_some() || self.now_online.is_some() {
            self.playing_online_cover()
        } else if let Some(index) = self.selected {
            let cover = self.cover_of(index);
            if cover.is_none() {
                self.load_visible_artwork(cx);
            }
            cover
        } else {
            None
        };
        let pending = self.pending_online.as_ref();
        let track = if let Some(song) = pending {
            Some((generation, song.title.as_str(), song.artist.as_str(), song.album.as_str()))
        } else if let Some(song) = &self.now_online {
            let album = self.online_queue.get(self.online_queue_pos)
                .filter(|queued| song.id.as_deref() == Some(queued.id.as_str()))
                .map_or("", |queued| queued.album.as_str());
            Some((generation, song.title.as_str(), song.artist.as_str(), album))
        } else {
            self.selected.and_then(|index| self.tracks.get(index))
                .map(|track| (generation, track.title.as_str(), track.artist.as_str(), track.album.as_str()))
        };
        let can_step = (self.can_step_playback(1), self.can_step_playback(-1));
        let ready = self.snapshot_matches_track(playback);
        let opening = pending.is_some() || (playback.playing
            && (playback.stream_waiting || playback.output_reconnecting));
        if let Some(session) = self.media_controls.as_mut() {
            let _ = session.update(track, can_step, opening, ready, playback);
            if let Some(artwork) = artwork {
                session.sync_artwork(generation, artwork, cx);
            }
        }
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        self.toggle_play_in(true, cx);
    }

    pub(crate) fn toggle_play_in(&mut self, open_player: bool, cx: &mut Context<Self>) {
        // All windows, including the tray and the lyric workshop, may receive
        // another gesture before a frame or a decoder acknowledgement arrives.
        self.refresh_transport_snapshot();
        self.toggle_from_snapshot(open_player, self.engine.requested_playing(), cx);
    }

    fn toggle_from_snapshot(&mut self, open_player: bool, playing: bool, cx: &mut Context<Self>) {
        // A transport gesture made after requesting a station takes priority,
        // including pause, which does not change the playback generation.
        if self.studio.pending == Some(netease::discover::Purpose::Start) {
            self.cancel_discovery(cx);
        }
        self.transport_wake.notify_one();
        // A slow or disconnected library is not an empty listening session.
        // Leave the checkpoint available for a rescan or explicit relink.
        if self.playback_generation == 0 && matches!(self.last_checkpoint, Some(LastSession::Local(..)))
            && (self.scan_rx.is_some() || self.manual_queue.is_empty()) {
            let message = if self.scan_rx.is_some() {
                crate::i18n::text("曲库扫描中，请稍后重试", "Library scan in progress. Try again soon.")
            } else {
                crate::i18n::text("曲库中找不到这首歌", "Track missing from library")
            };
            self.show_toast(message, self.palette().text_muted, cx);
            return;
        }
        // A play request at the end of an FM batch should continue with the
        // next recommendation even when the service is still responding.
        let ended = self.snap.ended && self.snapshot_matches_track(&self.snap);
        if self.personal_fm_active() && ended && !playing && self.repeat != RepeatMode::One {
            self.step_queue(1, cx);
            if open_player { self.goto_play_room(cx); }
            return;
        }
        self.fm.cancel_wait();
        if self.pending_online.is_some() {
            self.cancel_online_request();
            self.engine.command(Command::Stop);
            self.online_status = crate::i18n::text("已取消加载", "Loading cancelled").into();
        } else if (self.active_online_request.is_none() || ended)
            && let Some(song) = self.online_queue.get(self.online_queue_pos).cloned() {
            if ended { self.shuffle_played.clear(); }
            self.send_play_from(song, self.online_resume_position, open_player, cx);
        } else if playing {
            self.engine.command(Command::Pause);
            self.checkpoint_playback(&self.engine.snapshot());
        } else if ended {
            self.shuffle_played.clear();
            if let Some(i) = self.selected {
                self.play_index_in(i, open_player, cx);
            } else if !self.tracks.is_empty() {
                self.play_index_in(0, open_player, cx);
            }
        } else if let Some(index) = self.selected
            && self.snap.playback_error.is_some() && self.snap.first_output_at.is_none()
            && self.snap.duration == 0. && self.snapshot_matches_track(&self.snap) {
            // A failed open has no decoder to resume. A later explicit Play
            // retries the same range at its saved offset after a drive reconnects.
            let track = &self.tracks[index];
            let pos = match &self.last_checkpoint {
                Some(LastSession::Local(path, pos, cue))
                    if *path == absolute_session_path(&track.path) && cue_matches(*cue, track.cue_start) => *pos,
                _ => 0.,
            };
            self.restore_last_session(index, pos, cx);
            self.engine.command(Command::Resume);
        } else if self.selected.is_some() || self.now_online.is_some() {
            self.engine.command(Command::Resume);
        } else if self.play_next_manual(cx) {
            if open_player {
                self.goto_play_room(cx);
            }
        } else if !self.tracks.is_empty() {
            self.play_index_in(0, open_player, cx);
        }
        cx.notify();
    }

    pub fn open_search(&mut self, cx: &mut Context<Self>) {
        let library = self.hub_page_open && self.hub_page_target == Some(1) && self.page_mix.value() > 0.5;
        self.open_search_from(library, cx);
    }

    pub fn open_search_from(&mut self, library: bool, cx: &mut Context<Self>) {
        if self.search_open {
            self.search_focus_pending = true;
            cx.notify();
            return;
        }
        self.hub_drag = None;
        self.hub_drag_moved = 0.0;
        self.hub_canvas.stop_inertia();
        if self.search_mix.value() == 0.0 {
            self.search_card_motion = None;
            self.search_origin = self.search_anchor(library);
            self.search_return_focus = self.search_origin.map(|_| {
                self.focus.get(if library { hub::LIBRARY_SEARCH_FOCUS } else { hub::SEARCH_CARD_FOCUS }, cx)
            });
            self.search_from_library = library;
            self.results.single = (!self.sources.selection.combined_search && !self.sources.active().is_empty())
                .then(|| self.sources.active().to_owned());
            self.search_scope = if library { SearchScope::Local } else { SearchScope::All };
        }
        self.hub_focus_pending = false;
        self.search_open = true;
        self.search_focus_pending = true;
        self.search_changed(cx);
    }

    pub fn close_search(&mut self, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        self.search_update_pending = false;
        self.search_open = false;
        self.search_focus_pending = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_debounce = None;
        self.local_search = None;
        self.search_loading = false;
        self.hub_focus_pending = true;
        cx.notify();
    }

    pub fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_debounce = None;
        self.local_search = None;
        self.search_update_pending = true;
        cx.notify();
    }

    pub(crate) fn refresh_local_search(&mut self, cx: &mut Context<Self>) {
        let query = self.result_query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() { return; }
        let generation = self.search_generation;
        if matches!(self.search_scope, SearchScope::All | SearchScope::Local) && !self.search_index.is_empty() {
            let normalized = query.to_lowercase();
            let entries = self.search_index.clone();
            let cancelled = Arc::new(AtomicBool::new(false));
            let worker_cancelled = cancelled.clone();
            self.watch_lyric_index(generation, cx);
            let lookup = cx.background_executor().spawn(async move {
                entries.query(&normalized, &worker_cancelled)
            });
            let task = cx.spawn(async move |this, cx| {
                let results = lookup.await;
                let _ = this.update(cx, |state, cx| {
                    if !state.search_open || state.search_generation != generation {
                        return;
                    }
                    (state.search_local, state.search_lyrics) = results;
                    if state.search_keyboard_scroll
                        && let Some(selection @ SearchSelection::Online(_)) = state.search_selected
                    {
                        state.scroll_to_search_result(selection);
                    }
                    state.local_search = None;
                    state.local_result_mix.jump_to(0.0);
                    state.local_result_mix.retarget(1.0);
                    cx.notify();
                });
            });
            self.local_search = Some(LocalSearchJob { cancelled, _task: task });
        }
    }

    pub(crate) fn commit_search(&mut self, cx: &mut Context<Self>) {
        self.transport_wake.notify_one();
        self.search_update_pending = false;
        self.result_mix.retarget(1.0);
        self.result_query.clone_from(&self.search);
        let generation = self.search_generation;
        self.search_online.clear();
        self.results.clear();
        self.search_local.clear();
        self.search_clips.clear();
        self.search_lyrics.clear();
        self.search_selected = None;
        self.search_keyboard_scroll = false;
        self.search_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.search_loading = false;
        self.search_error = None;
        let query = self.search.split_whitespace().collect::<Vec<_>>().join(" ");
        let command = query.starts_with(['>', '＞']);
        if !command && self.search_scope != SearchScope::Online
            && (!query.is_empty() || self.search_scope == SearchScope::Clips)
        {
            self.search_clips = self.clip_hits(&query);
        }
        if command || query.is_empty() || self.search_scope == SearchScope::Clips {
            cx.notify();
            return;
        }
        self.refresh_local_search(cx);
        if self.sources.active().is_empty() && self.search_scope == SearchScope::Online {
            self.search_error = Some(crate::i18n::text("请先在设置中添加音乐源", "Add a music service in Settings first.").into());
        } else if !self.sources.active().is_empty() && (self.search_scope == SearchScope::Online
            || (self.search_scope == SearchScope::All && self.search_clips.is_empty()))
        {
            let providers = self.sources.selection.search_targets(self.results.single.as_deref());
            self.results.providers = providers.clone();
            self.search_loading = true;
            self.search_debounce = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(240)).await;
                let _ = this.update(cx, |state, cx| {
                    if !state.search_open || state.search_generation != generation { return; }
                    let sent = state.netease.as_ref().is_some_and(|worker| {
                        worker.tx.send(netease::Req::Search { generation, query, providers }).is_ok()
                    });
                    if !sent {
                        state.search_loading = false;
                        state.search_error = Some(crate::i18n::text("在线搜索暂不可用", "Online search is unavailable.").into());
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    pub(crate) fn local_search_pending(&self) -> bool {
        self.local_search.is_some() || self.search_update_pending
    }

    pub(crate) fn step_search_result(&mut self, direction: isize, cx: &mut Context<Self>) {
        if !self.search_open || self.search_update_pending { return; }
        let clips = self.search_clips.len();
        let local = clips + self.search_local.len();
        let len = local + self.search_online.len();
        if len == 0 { return; }
        let current = self.search_selected.map(|selection| match selection {
            SearchSelection::Clip(row) => row,
            SearchSelection::Local(row) => clips + row,
            SearchSelection::Online(row) => local + row,
        });
        let next = current.map_or_else(
            || if direction < 0 { len - 1 } else { 0 },
            |row| (row as isize + direction).rem_euclid(len as isize) as usize,
        );
        let selection = if next < clips { SearchSelection::Clip(next) }
            else if next < local { SearchSelection::Local(next - clips) }
            else { SearchSelection::Online(next - local) };
        self.search_selected = Some(selection);
        self.search_keyboard_scroll = true;
        self.scroll_to_search_result(selection);
        cx.notify();
    }

    fn scroll_to_search_result(&self, selection: SearchSelection) {
        let clips = self.search_clips.len() + usize::from(!self.search_clips.is_empty());
        let child = match selection {
            SearchSelection::Clip(row) => row + 1,
            SearchSelection::Local(row) => clips + row + 1,
            SearchSelection::Online(row) => clips + row + 1 + self.search_local.len()
                + usize::from(!self.search_local.is_empty()),
        };
        self.search_scroll.scroll_to_item(child);
    }

    fn selected_search_result(&self) -> SearchSelection {
        self.search_selected.unwrap_or_else(|| {
            if !self.search_clips.is_empty() { SearchSelection::Clip(0) }
            else if self.search_local.is_empty() { SearchSelection::Online(0) }
            else { SearchSelection::Local(0) }
        })
    }

    pub(crate) fn play_selected_search_result(&mut self, cx: &mut Context<Self>) {
        self.choose_search_result(self.selected_search_result(), cx);
    }

    pub(crate) fn queue_selected_search_result(&mut self, place: QueuePlacement, cx: &mut Context<Self>) {
        self.queue_search_result(self.selected_search_result(), place, cx);
    }

    pub(crate) fn queue_search_result(&mut self, selection: SearchSelection, place: QueuePlacement, cx: &mut Context<Self>) {
        if !self.search_open || self.search_update_pending { return; }
        let track = match selection {
            SearchSelection::Clip(_) => {
                self.show_toast(crate::i18n::text("按回车从收藏的时间开始播放", "Press Enter to play from the saved position."), self.palette().accent, cx);
                return;
            }
            SearchSelection::Local(index) => self.search_local.get(index)
                .and_then(|&index| self.tracks.get(index))
                .map(|track| QueueTrack::Local(track.path.clone(), track.cue_start)),
            SearchSelection::Online(index) => self.search_online.get(index).cloned().map(QueueTrack::Online),
        };
        if let Some(track) = track {
            self.queue_track(track, place, cx);
        }
    }

    pub(crate) fn has_online_item(&self) -> bool {
        self.online_queue.get(self.online_queue_pos).is_some()
            || self.now_online.as_ref().is_some_and(|song| song.id.is_some())
    }

    pub(crate) fn current_online_song(&self) -> Option<netease::OnlineSong> {
        if let Some(song) = self.pending_online.as_ref().or_else(|| self.online_queue.get(self.online_queue_pos)) {
            return Some(song.clone());
        }
        let now = self.now_online.as_ref()?;
        let id = now.id.clone()?;
        Some(netease::OnlineSong {
            provider: now.provider.clone().unwrap_or_else(|| "netease".into()),
            id,
            title: now.title.clone(),
            artist: now.artist.clone(),
            album: String::new(),
            album_id: None,
            duration: self.snap.duration,
            cover_url: None,
        })
    }

    pub fn download_current_online(&mut self, cx: &mut Context<Self>) {
        if let Some(song) = self.current_online_song() {
            self.download_online_track(song, cx);
        }
    }

    pub(crate) fn choose_search_result(&mut self, selection: SearchSelection, cx: &mut Context<Self>) {
        if !self.search_open || self.search_update_pending { return; }
        match selection {
            SearchSelection::Clip(row) => {
                if let Some(&(id, _, _)) = self.search_clips.get(row) {
                    self.search_return_focus = None;
                    self.close_search(cx);
                    self.play_clip(id, cx);
                }
            }
            SearchSelection::Local(index) => {
                if let Some(&track) = self.search_local.get(index) {
                    let seek = self.search_lyrics.get(index).and_then(Option::as_ref).and_then(|hit| hit.seconds);
                    self.search_return_focus = None;
                    self.close_search(cx);
                    // A timed lyric hit belongs to the exact file that supplied its text.
                    if seek.is_some() { self.play_exact_version(track, cx); }
                    else { self.play_index(track, cx); }
                    if let Some(seconds) = seek.filter(|v| v.is_finite() && *v >= 0.) {
                        let seq = self.engine.seek(seconds);
                        self.seek_intent = Some((seconds as f32, Instant::now(), seq));
                        self.playhead.jump_to(seconds as f32);
                    }
                }
            }
            SearchSelection::Online(index) => {
                if let Some(song) = self.search_online.get(index).cloned() {
                    if !self.can_start_online(&song) {
                        self.unavailable_song(cx);
                        return;
                    }
                    if self.start_online_order(song, true, cx, |state| {
                        state.online_queue.clone_from(&state.search_online);
                        state.online_queue_pos = index;
                    }) {
                        self.search_return_focus = None;
                        self.close_search(cx);
                    }
                }
            }
        }
    }

    pub fn online_step(&mut self, delta: i64, cx: &mut Context<Self>) {
        if self.online_queue.is_empty() {
            return;
        }
        let next = if self.shuffle && delta != 0 {
            self.next_shuffled(self.online_queue_pos, self.online_queue.len(), true)
        } else {
            self.online_neighbor(self.online_queue_pos, delta, true)
        };
        if let Some(next) = next.filter(|&i| delta == 0 || i != self.online_queue_pos) {
            self.play_online_at(next, false, cx);
        } else {
            self.show_toast(crate::i18n::text("队列中没有其他可播放的歌曲", "No more playable tracks in the queue."), self.palette().text_muted, cx);
        }
    }

    pub(crate) fn play_queued_online(&mut self, song: &netease::OnlineSong, cx: &mut Context<Self>) {
        if let Some(index) = Self::queue_from_list(song, &self.online_queue) {
            self.play_online_at(index, true, cx);
        }
    }

    /// Load the automatic lyric source when the current track still needs it.
    pub(crate) fn set_lyrics_view(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.lyrics_view = visible;
        self.lyrics_mix.set_reduced(self.reduced);
        self.lyrics_mix.retarget(if visible { 1.0 } else { 0.0 });
        if self.immersive.sheet_tab < 2 {
            self.immersive.sheet_tab = usize::from(visible);
        }
        if !visible {
            self.lyric_browse = None;
        } else if self.lyric.is_none() {
            self.request_lyrics(cx);
        }
        cx.notify();
    }

    pub fn request_lyrics(&mut self, cx: &mut Context<Self>) {
        self.transport_wake.notify_one();
        let sources = &self.lyric_sources;
        if !sources.ready || sources.automatic.is_some() || self.lyrics_pending || self.pending_online.is_some() {
            return;
        }
        let request = if sources.local {
            let Some(query) = &sources.query else { return; };
            netease::Req::RemoteLyrics { track: sources.track, query: query.clone(), providers: self.sources.selection.lyric_targets() }
        } else {
            let (Some(request), Some(now)) = (self.active_online_request, &self.now_online) else { return; };
            let (Some(provider), Some(id)) = (now.provider.clone(), now.id.clone()) else { return; };
            netease::Req::Lyrics(netease::LyricRequest::Playback(request), netease::OnlineSong {
                provider, id, title: now.title.clone(), artist: now.artist.clone(),
                album: String::new(), album_id: None, duration: 0.0, cover_url: None,
            })
        };
        self.lyrics_pending = self.netease.as_ref().is_some_and(|worker| worker.tx.send(request).is_ok());
        cx.notify();
    }

    fn pump_netease(&mut self, dt: f32, cx: &mut Context<Self>) {
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(w) = &self.netease {
            loop {
                match w.rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut dirty = false;
        let active_before = self.downloads.active.len();
        for ev in events {
            let ev=match ev{
                netease::Evt::Scoped{generation,event} if generation==self.sources.generation=>*event,
                netease::Evt::Scoped{..}=>continue,
                other=>other,
            };
            dirty = true;
            match ev {
                netease::Evt::Scoped{..}=>continue,
                netease::Evt::SignedOut=>self.signed_out(cx),
                netease::Evt::Plugins(snapshot)=>{
                    self.sources.plugins=snapshot;
                    self.sources.plugin_busy=false;
                }
                netease::Evt::Download(event) => self.on_download(event, cx),
                netease::Evt::Ready => {}
                netease::Evt::Qr(qr) => {
                    if !self.login_open || !self.sources.waiting_for_code { continue; }
                    self.sources.waiting_for_code=false;
                    self.login_qr = netease::qr_image(&qr, 6, 3);
                    self.login_status = if self.login_qr.is_some() {self.sources.scan_hint()}else{crate::i18n::text("二维码不可用，请刷新", "QR code unavailable. Refresh to try again.").into()};
                    self.login_poll = 1.2;
                    self.login_confirmed = false;
                }
                netease::Evt::State(st) => match st {
                    netease::LoginState::Waiting => {
                        self.login_status = self.sources.scan_hint();
                    }
                    netease::LoginState::Scanned => {
                        self.login_status = crate::i18n::text("已扫码，请在手机上确认", "Scanned. Confirm sign-in on your phone.").into();
                    }
                    netease::LoginState::Confirmed => {
                        self.login_confirmed = true;
                        self.login_status = crate::ui_format!("已登录{}", "Signed in to {}",self.sources.name());
                        self.login_qr = None;
                    }
                    netease::LoginState::Expired => {
                        self.login_qr = None;
                        self.login_status = crate::i18n::text("二维码已过期，请刷新", "QR code expired. Refresh to try again.").into();
                    }
                    netease::LoginState::Failed { code, message } => {
                        self.login_qr=None;
                        let _=message;
                        self.login_status = crate::ui_format!("登录未完成（{code}），请刷新二维码", "Sign-in incomplete ({code}). Refresh the QR code.");
                    }
                },
                netease::Evt::AccountChanged => self.clear_source_views(),
                netease::Evt::Account { nickname, vip } => {
                    self.sources.sync = SyncStatus::Loading;
                    self.login_confirmed = true;
                    self.login_qr=None;
                    self.sources.waiting_for_code=false;
                    self.sources.note_account(&nickname);
                    self.login_status = if nickname.trim().is_empty() {crate::ui_format!("已登录{}", "Signed in to {}",self.sources.name())}
                        else{crate::ui_format!("已登录{} · {nickname}", "Signed in to {} · {nickname}",self.sources.name())};
                    match &mut self.online_home {
                        Some(home) => {
                            home.nickname = nickname;
                            home.vip = vip;
                        }
                        None => {
                            self.online_home = Some(OnlineHome {
                                nickname,
                                vip,
                                ..Default::default()
                            });
                        }
                    }
                }
                netease::Evt::Discovered { serial, mode, page } => self.deliver_discovery(serial, mode, page, cx),
                netease::Evt::MoreFm { request, result } => self.accept_fm_batch(request, result, cx),
                netease::Evt::Home { sync_note, daily, fm, lists } => {
                    let nickname = self
                        .online_home
                        .as_ref()
                        .map(|h| h.nickname.clone())
                        .unwrap_or_default();
                    let vip = self.online_home.as_ref().map(|h| h.vip).unwrap_or(false);
                    let old_lists = self.online_home.as_ref().map(|home| home.lists.as_slice()).unwrap_or_default();
                    self.online_covers.retain(|key, image| {
                        let keep = key == "now"
                            || old_lists.iter().find(|item| &item.cover_key == key).is_some_and(|previous| {
                                lists.iter().any(|item| &item.cover_key == key && item.cover_url == previous.cover_url)
                            });
                        if !keep { cx.drop_image(image.clone(), None); }
                        keep
                    });
                    self.online_home = Some(OnlineHome {
                        nickname,
                        vip,
                        daily,
                        fm,
                        lists,
                    });
                    self.login_confirmed = true;
                    self.online_status = crate::i18n::text("点击封面或歌曲播放", "Choose an album or track to play.").into();
                    self.sources.sync = SyncStatus::Complete(sync_note);
                    self.refresh_collection();
                }
                netease::Evt::LikedIds(ids) => {
                    self.liked_online_ids = ids;
                }
                netease::Evt::LikeResult { id, liked, ok } => {
                    if !ok {
                        if liked {
                            self.liked_online_ids.remove(&id);
                        } else {
                            self.liked_online_ids.insert(id);
                        }
                    }
                }
                netease::Evt::Songs { key, songs } => {
                    if self.sources.collection_key.as_ref() != Some(&key) {
                        continue;
                    }
                    match songs {
                        Ok(songs) => {
                            self.sources.collection_load = CollectionLoad::Ready;
                            self.online_songs = songs;
                        }
                        Err(error) => {
                            self.online_status = error.clone();
                            if self.online_songs.is_empty() {
                                self.sources.collection_load = CollectionLoad::Failed(error);
                            } else {
                                self.sources.collection_load = CollectionLoad::Ready;
                                self.show_toast(crate::i18n::text("歌单更新失败，保留上次内容", "Couldn’t refresh. Showing the previous playlist."), self.palette().accent, cx);
                            }
                            continue;
                        }
                    }
                    self.browsing_fm = false;
                    self.recommendation_tracks_scroll = gpui::UniformListScrollHandle::new();
                    self.online_open = false;
                    self.online_sel = None;
                    self.online_scroll =
                        ScrollModel::new(320.0, self.online_songs.len() as f32 * 40.0);
                    self.online_scroll.scroll_to(0.0);
                    self.online_status = if self.online_songs.is_empty() { crate::i18n::text("歌单暂无歌曲", "This playlist is empty.") } else { crate::i18n::text("点击歌曲开始播放", "Select a track to play.") }.into();
                }
                netease::Evt::Lyrics { request, result } => {
                    let track = self.lyric_sources.track;
                    let automatic = match request {
                        netease::LyricRequest::Playback(id) => {
                            self.active_online_request == Some(id) && track == id && !self.lyric_sources.local
                        }
                        netease::LyricRequest::Local(id) => track == id && self.lyric_sources.local,
                        netease::LyricRequest::Preview { track: id, serial } => {
                            let sources = &mut self.lyric_sources;
                            if track == id && sources.version_serial == serial {
                                sources.preview_loading = false;
                                match result {
                                    Ok(Some(lyrics)) => {
                                        sources.preview = Some(SavedLyrics {
                                            label: sources.preview_label.clone(),
                                            lyrics: Arc::new(lyrics),
                                        });
                                    }
                                    Ok(None) => sources.status = Some(crate::i18n::text("该版本没有可显示的歌词", "No lyrics available for this version.").into()),
                                    Err(error) => sources.status = Some(error),
                                }
                            }
                            continue;
                        }
                    };
                    if automatic {
                        self.lyrics_pending = false;
                        if let Ok(Some(lyrics)) = result {
                            self.lyric_sources.automatic = Some(Arc::new(lyrics));
                            self.update_lyric_stage();
                        }
                    }
                }
                netease::Evt::LyricCandidates { track, serial, results } => {
                    let sources = &mut self.lyric_sources;
                    if sources.track != track || sources.search_serial != serial {
                        continue;
                    }
                    sources.searching = false;
                    match results {
                        Ok(candidates) => {
                            if candidates.is_empty() {
                                sources.status = Some(crate::i18n::text("未找到可选的在线歌词版本", "No other online lyrics found.").into());
                            }
                            sources.candidates = candidates;
                        }
                        Err(error) => sources.status = Some(error),
                    }
                }
                netease::Evt::Search { generation, provider, levels, results } => {
                    if !self.search_open || generation != self.search_generation { continue; }
                    if matches!(self.search_selected, Some(SearchSelection::Online(_))) {
                        self.results.pinned = true;
                    }
                    if !self.results.accept_with_splits(provider, levels, results, &self.result_query,
                        |song| self.preferred_versions.split_online(song)) { continue; }
                    self.apply_search_preferences();
                    self.search_loading = !self.results.finished();
                    if self.search_online.is_empty() && !self.results.groups.is_empty() {
                        self.online_result_mix.jump_to(0.0);
                        self.online_result_mix.retarget(1.0);
                    }
                    self.known.observe(self.results.groups.iter().flat_map(|g| &g.versions));
                    self.search_online = self.results.chosen();
                    self.search_error = self.results.issue_summary();
                }
                netease::Evt::Alternates { request, songs } => self.on_alternates(request, songs, cx),
                netease::Evt::CheckedPlaylist(row) => self.on_playlist_check(row, cx),
                netease::Evt::Thumbnail { url, image } => self.on_thumbnail(url, image, cx),
                netease::Evt::Cover { key, url, image } => {
                    if self.online_home.as_ref().is_some_and(|home| home.lists.iter().any(|item| {
                        item.cover_key == key && item.cover_url.as_deref() == Some(url.as_str())
                    })) {
                        if let Some(previous) = self.online_covers.insert(key, image) {
                            cx.drop_image(previous, None);
                        }
                        self.trim_online_covers(cx);
                    }
                }
                netease::Evt::PlaybackCover { request, image, palette } => {
                    if self.active_online_request == Some(request) {
                        self.song_palette = palette;
                        if let Some(previous) = self.online_covers.insert("now".into(), image) {
                            cx.drop_image(previous, None);
                        }
                        self.trim_online_covers(cx);
                    }
                }
                netease::Evt::PlaybackError { request, message } => {
                    if self.active_online_request == Some(request) {
                        self.recover_online(message, None, cx);
                    }
                }
                netease::Evt::AudioReady { request, input, duration, title, artist, quality, preview, provider, id } => {
                    if self.active_online_request != Some(request) {
                        continue;
                    }
                    let now = NowPlaying { title, artist, path: input.path.clone(), preview, provider: Some(provider), id: Some(id) };
                    self.start_song_stream(request, input, duration, quality, now);
                }
                netease::Evt::Error(e) => {
                    let message = format!("{} · {e}",self.sources.name());
                    self.sources.pending=None;
                    self.sources.plugin_busy=false;
                    self.sources.waiting_for_code=false;
                    self.sources.sync = SyncStatus::Idle;
                    self.sources.message=Some(message.clone());
                    self.login_status = message.clone();
                    if self.login_open{self.login_qr=None;}
                    self.online_status = message;
                }
            }
        }
        if self.login_open && !self.login_confirmed && self.login_qr.is_some() {
            self.login_poll -= dt;
            if self.login_poll <= 0.0 {
                self.login_poll = 1.8;
                if let Some(w) = &self.netease {
                    let _ = w.tx.send(netease::Req::Source{provider:self.sources.active().to_owned(),generation:self.sources.generation,action:netease::SourceAction::Poll});
                }
            }
        }
        if active_before > 0 && disconnected {
            if !self.downloads.active.is_empty() {
                self.download_worker_lost();
            } else {
                self.netease = None;
                let _ = self.downloads.pause_matching(|_| true);
            }
            dirty = true;
        } else if self.downloads.active.len() < active_before {
            self.dispatch_downloads();
        }
        if dirty {
            cx.notify();
        }
    }

    pub fn rescan_library(&mut self, cx: &mut Context<Self>) {
        self.transport_wake.notify_one();
        if self.library_dirs.is_empty() {
            self.library_dirs.push(self.library_dir.clone());
        }
        let _ = self.downloads.pause_matching(|spec| !self.library_dirs.contains(&spec.root));
        self.download_scan_pending = false;
        let resume = self.last_checkpoint.as_ref().and_then(LastSession::local_resume);
        self.scan_rx = Some(self.library_scanner.scan(self.library_dirs.clone(),
            if self.playback_generation == 0 { resume } else { None }));
        cx.notify();
    }

    pub fn set_library_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.library_dir = dir.clone();
        if self.library_dirs.is_empty() {
            self.library_dirs.push(dir);
        } else {
            self.library_dirs[0] = dir;
            // Deduplicate if the new primary folder was already mounted as secondary.
            let primary = self.library_dirs[0].clone();
            let mut rest: Vec<PathBuf> = self.library_dirs[1..]
                .iter()
                .filter(|d| *d != &primary)
                .cloned()
                .collect();
            self.library_dirs.truncate(1);
            self.library_dirs.append(&mut rest);
        }
        save_library_dirs(&self.library_dirs);
        self.rescan_library(cx);
    }

    pub fn add_library_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let dir = if dir.is_absolute() {
            dir
        } else {
            std::env::current_dir().map(|cwd| cwd.join(&dir)).unwrap_or(dir)
        };
        if self.library_dirs.iter().any(|existing| existing == &dir) {
            self.show_toast(crate::i18n::text("该目录已在曲库列表中", "This folder is already in your library."), 0xe59f24, cx);
            return;
        }
        self.library_dirs.push(dir);
        if self.library_dirs.len() == 1 {
            self.library_dir = self.library_dirs[0].clone();
        }
        save_library_dirs(&self.library_dirs);
        self.rescan_library(cx);
        self.show_toast(crate::i18n::text("已添加曲库目录并开始扫描", "Folder added. Scanning…"), 0x2fb36d, cx);
    }

    pub fn remove_library_dir(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.library_dirs.len() <= 1 {
            self.show_toast(crate::i18n::text("至少保留一个主曲库目录", "Keep at least one library folder."), 0xe59f24, cx);
            return;
        }
        if index >= self.library_dirs.len() {
            return;
        }
        self.library_dirs.remove(index);
        self.library_dir = self.library_dirs[0].clone();
        save_library_dirs(&self.library_dirs);
        self.rescan_library(cx);
        self.show_toast(crate::i18n::text("已移除曲库目录并重新扫描", "Folder removed. Rescanning…"), self.palette().accent, cx);
    }

    pub fn pick_add_library_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(crate::i18n::text("添加音乐文件夹到曲库", "Add a music folder").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |state, cx| state.add_library_dir(dir, cx));
            }
        })
        .detach();
    }

    pub(crate) fn select_stage_scene(
        &mut self,
        style: crate::lyrics_page::LyricStyle,
        cx: &mut Context<Self>,
    ) {
        if !self.choose_visual_style(style, cx) { return; }
        self.set_lyrics_view(true, cx);
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn rebuild_local_shelves(&mut self) {
        self.reset_sonic_catalog();
        self.refresh_local_metadata();
    }

    pub(crate) fn refresh_local_metadata(&mut self) {
        let catalog = LibraryCatalog::new(self.tracks.clone());
        self.shelf_cache = Default::default();
        self.album_shelf = Arc::new(catalog.albums);
        self.index_album_info();
        self.studio.favorites_changed();
        self.artist_shelf = Arc::new(catalog.artists);
        self.folder_shelf = Arc::new(catalog.folders);
        self.search_index = catalog.search;
        self.local_paths = catalog.paths;
        self.offline = catalog.offline;
        self.index_listening_catalog();
    }

    pub(crate) fn prune_deleted_local_tracks(
        &mut self,
        deleted_paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        if deleted_paths.is_empty() {
            return;
        }
        let current_key = self.current_track().map(|t| (t.path.clone(), t.cue_start));
        let removed_keys: Vec<forma_library::TrackKey> = self
            .tracks
            .iter()
            .filter(|t| deleted_paths.contains(&t.path))
            .map(forma_library::TrackKey::from_track)
            .collect();
        self.tracks.retain(|t| !deleted_paths.contains(&t.path));
        self.selected =
            current_key.and_then(|(p, cue)| self.find_local_track(&p, cue));
        self.clear_missing_local_lyrics();
        self.manual_queue.retain(|entry| match &entry.track {
            QueueTrack::Local(path, _) => !deleted_paths.contains(path),
            QueueTrack::Online(_) => true,
        });
        self.playlist_store
            .favorites
            .retain(|k| !removed_keys.contains(k));
        for pl in &mut self.playlist_store.playlists {
            pl.tracks.retain(|k| !removed_keys.contains(k));
        }
        self.persist_playlists();
        self.save_queue(false);
        if self.online_queue.is_empty() {
            self.shuffle_played.clear();
        }
        self.search_local.clear();
        self.search_lyrics.clear();
        self.rebuild_local_shelves();
        self.warm_sonic_catalog(cx);
        if self.atlas.open { self.prepare_atlas(cx); }
        if self.search_open {
            self.search_changed(cx);
        }
        self.invalidate_collection_return();
        self.hub_album = None;
        self.hub_detail_closing = false;
        self.hub_lib_sel = None;
        if self
            .hub_stack
            .iter()
            .any(|e| e.room == hub::Room::Library && e.entity.is_none())
        {
            self.layout_library(true);
        }
        self.library_mgr.duplicates = forma_library::find_duplicates(&self.tracks);
        self.library_mgr.pending_artwork_invalidation = true;
        self.library_mgr.tag_editor = None;
        self.library_mgr.playlist_picker = None;
    }

    pub(crate) fn persist_playlists(&self) {
        if let Some(path) = playlists_path() {
            let _ = self.playlist_store.save(&path);
        }
    }

    pub(crate) fn is_local_track_favorite(&self, track_index: usize) -> bool {
        self.tracks
            .get(track_index)
            .is_some_and(|t| self.playlist_store.is_favorite(&forma_library::TrackKey::from_track(t)))
            || self.offline.item_at(track_index).is_some_and(|item| {
                item.id.as_deref().is_some_and(|id| self.saved_song(Some(item.provider), id))
            })
    }

    pub(crate) fn toggle_local_favorite(&mut self, track_index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.tracks.get(track_index).cloned() else {
            return;
        };
        let key = forma_library::TrackKey::from_track(&track);
        if !self.playlist_store.is_favorite(&key) && let Some(song) = self.downloaded_song(track_index) {
            self.toggle_saved_song(song, cx);
            return;
        }
        let liked = self.playlist_store.toggle_favorite(key);
        self.date_favorite(&QueueTrack::Local(track.path.clone(), track.cue_start), liked);
        self.studio.favorites_changed();
        self.persist_playlists();
        self.like_pop_gen = self.like_pop_gen.wrapping_add(1);
        self.show_toast(
            if liked { crate::i18n::text("已添加到我喜欢", "Added to Liked Songs") } else { crate::i18n::text("已取消喜欢", "Removed from Liked Songs") },
            if liked { 0xe24a4a } else { self.palette().text_muted },
            cx,
        );
    }

    pub(crate) fn create_local_playlist(&mut self, name: String, cx: &mut Context<Self>) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        let id = self.playlist_store.create_playlist(trimmed);
        self.persist_playlists();
        self.show_toast(crate::ui_format!("已创建本地歌单「{trimmed}」", "Created “{trimmed}”"), 0x2fb36d, cx);
        Some(id)
    }

    pub(crate) fn rename_local_playlist(&mut self, id: &str, name: String, cx: &mut Context<Self>) {
        if self.playlist_store.rename_playlist(id, &name) {
            self.persist_playlists();
            self.show_toast(crate::ui_format!("已重命名为「{}」", "Renamed to “{}”", name.trim()), 0x2fb36d, cx);
        }
    }

    pub(crate) fn delete_local_playlist(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.playlist_store.delete_playlist(id) {
            self.persist_playlists();
            self.hub_album = None;
            self.hub_detail_closing = false;
            self.show_toast(crate::i18n::text("已删除本地歌单", "Local playlist deleted"), self.palette().text_muted, cx);
        }
    }

    pub(crate) fn add_track_to_playlist(&mut self, pl_id: &str, track_index: usize, cx: &mut Context<Self>) {
        let Some(track) = self.tracks.get(track_index).cloned() else {
            return;
        };
        let key = forma_library::TrackKey::from_track(&track);
        if self.playlist_store.add_track(pl_id, key) {
            self.persist_playlists();
            let pl_name = self
                .playlist_store
                .playlists
                .iter()
                .find(|p| p.id == pl_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| crate::i18n::text("歌单", "Playlist").into());
            self.show_toast(crate::ui_format!("已加入「{pl_name}」", "Added to “{pl_name}”"), 0x2fb36d, cx);
        } else {
            self.show_toast(crate::i18n::text("曲目已在该歌单中", "Already in this playlist"), self.palette().text_muted, cx);
        }
    }

    pub(crate) fn remove_track_from_playlist_by_index(
        &mut self,
        pl_id: &str,
        track_index: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.tracks.get(track_index) else {
            return;
        };
        let key = forma_library::TrackKey::from_track(track);
        let pos = self
            .playlist_store
            .playlists
            .iter()
            .find(|p| p.id == pl_id)
            .and_then(|p| p.tracks.iter().position(|k| k == &key));
        if let Some(pos) = pos {
            self.remove_track_from_playlist_at(pl_id, pos, cx);
        }
    }

    pub(crate) fn remove_track_from_playlist_at(
        &mut self,
        pl_id: &str,
        pos: usize,
        cx: &mut Context<Self>,
    ) {
        if self.playlist_store.remove_track(pl_id, pos) {
            self.persist_playlists();
            self.show_toast(crate::i18n::text("已从歌单移除", "Removed from playlist"), self.palette().text_muted, cx);
        }
    }

    pub(crate) fn move_playlist_track(
        &mut self,
        pl_id: &str,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        if self.playlist_store.move_track(pl_id, from, to) {
            self.persist_playlists();
            cx.notify();
        }
    }

    pub(crate) fn resolved_favorite_indices(&self) -> Vec<usize> {
        forma_library::PlaylistStore::resolve_indices(&self.playlist_store.favorites, &self.tracks)
    }

    pub(crate) fn resolved_playlist_indices(&self, pl_id: &str) -> Vec<usize> {
        self.playlist_store
            .playlists
            .iter()
            .find(|p| p.id == pl_id)
            .map(|p| forma_library::PlaylistStore::resolve_indices(&p.tracks, &self.tracks))
            .unwrap_or_default()
    }

    pub fn pick_library_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(crate::i18n::text("选择音乐文件夹", "Choose a music folder").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(dir) = paths.into_iter().next() {
                    this.update(cx, |state, cx| state.set_library_dir(dir, cx))
                        .ok();
                }
            }
        })
        .detach();
    }

    fn trim_online_covers(&mut self, cx: &mut Context<Self>) {
        const MAX_ONLINE_COVERS: usize = 24;
        while self.online_covers.len() > MAX_ONLINE_COVERS {
            let Some(victim) = self
                .online_covers
                .keys()
                .find(|k| k.as_str() != "now")
                .cloned()
            else {
                break;
            };
            if let Some(image) = self.online_covers.remove(&victim) {
                cx.drop_image(image, None);
            }
        }
    }

    pub fn palette(&self) -> ControlPalette {
        let base = base_palette(self.theme_light);
        let palette = if self.immersive.enabled && self.lyrics_view {
            self.stage_backdrop_mode.lyric_palette(base)
        } else {
            base
        };
        self.immersive.palette(palette, self.displayed_art_light()[2], !palette.is_dark())
    }

    pub fn metrics(&self) -> ControlMetrics {
        ControlMetrics {
            card_radius: forma_ui::RadiusScale::TILE,
            control_radius: forma_ui::RadiusScale::CONTROL,
            ..ControlMetrics::DEFAULT
        }
    }

    pub fn stage_song_id(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        if let Some(song) = &self.pending_online {
            ("online", song.provider.as_str(), song.id.as_str()).hash(&mut hash);
        } else if let Some(song) = &self.now_online {
            ("online", song.provider.as_deref().unwrap_or_default(),
                song.id.as_deref().unwrap_or(&song.title)).hash(&mut hash);
        } else if let Some(track) = self.current_track() {
            ("local", &track.path, track.cue_start.map(f64::to_bits)).hash(&mut hash);
        } else {
            return 0;
        }
        hash.finish()
    }

    pub fn current_track(&self) -> Option<&forma_library::Track> {
        self.selected.and_then(|i| self.tracks.get(i))
    }

    /// Space-local size of the hub viewport.
    pub fn space_size(&self) -> (f32, f32) {
        (
            (self.vw - hub::SPACE_INSET * 2.0).max(320.0),
            (self.vh - hub::SPACE_INSET - self.hub_bottom_inset()).max(240.0),
        )
    }

    #[cfg(windows)]
    pub(crate) fn load_audition_track(&mut self, track: forma_library::Track, window: &mut Window, cx: &mut Context<Self>) {
        self.scan_rx = None;
        // Auditions are local. An instrumental without a sidecar must not
        // wait for a remote search or unexpectedly acquire unrelated lyrics.
        self.netease = None;
        self.audio_output.mode = forma_audio::OutputMode::Shared;
        self.audio_output.strict_exclusive = false;
        self.engine.configure_output(self.audio_output.clone());
        self.engine.command(Command::Volume(0.35));
        self.apply_library_catalog(LibraryCatalog::new(vec![track]), window, cx);
    }

    #[cfg(windows)]
    pub(crate) fn preview_lyrics(&mut self, track: forma_library::Track, window: &mut Window, cx: &mut Context<Self>) {
        self.load_audition_track(track, window, cx);
        self.set_immersive(true, window, cx);
        self.select_local_track(0, cx);
        let generation = self.playback_generation;
        let song = self.stage_song_id();
        // The audition can begin on a vocal pickup. Prepare the opening
        // scene before starting its transport. Never gate ordinary playback.
        if crate::lyrics_page::reel_prepared(self.lyric_style) {
            self.start_local_output(0);
            return;
        }
        cx.spawn(async move |weak, cx| {
            let started = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(12)).await;
                let done = weak.update(cx, |state, cx| {
                    if state.playback_generation != generation || state.selected != Some(0)
                        || state.stage_song_id() != song || state.snap.playing
                    {
                        return true;
                    }
                    if started.elapsed() < Duration::from_secs(2)
                        && !crate::lyrics_page::reel_prepared(state.lyric_style)
                    {
                        cx.notify();
                        return false;
                    }
                    state.start_local_output(0);
                    cx.notify();
                    true
                });
                if done.unwrap_or(true) { break; }
            }
        }).detach();
    }

    pub fn play_index(&mut self, i: usize, cx: &mut Context<Self>) {
        self.play_exact_version(self.preferred_version(i), cx);
    }

    fn play_exact_version(&mut self, i: usize, cx: &mut Context<Self>) {
        self.leave_scope();
        self.shuffle_played.clear();
        self.play_index_in(i, true, cx);
    }

    pub(crate) fn play_index_in(&mut self, i: usize, open_player: bool, cx: &mut Context<Self>) {
        if i >= self.tracks.len() {
            return;
        }
        self.select_local_track(i, cx);
        self.start_local_output(i);
        if open_player {
            self.goto_play_room(cx);
        }
    }

    fn start_local_output(&mut self, i: usize) {
        self.transport_wake.notify_one();
        let track = &self.tracks[i];
        if let Some(timing) = &mut self.timing {
            timing.playback_requested("local_first_output", Instant::now());
        }
        self.engine.command(Command::SetTrackReplayGain(track.replay_gain()));
        if let Some(start) = track.cue_start {
            self.engine.command(Command::PlayRange {
                path: track.path.clone(),
                start,
                end: track.cue_end,
            });
        } else {
            self.engine.command(Command::Play(track.path.clone()));
        }
        self.refresh_playback_successor();
    }

    fn select_local_track(&mut self, i: usize, cx: &mut Context<Self>) {
        self.fm.cancel_wait();
        self.listening.reset_marks();
        let track = &self.tracks[i];
        let path = track.path.clone();
        let query = LyricQuery { title: track.title.clone(), artist: track.artist.clone(), duration: track.duration };
        let cue = track.cue_start;
        if !self.online_queue.is_empty() { self.shuffle_played.clear(); }
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.cancel_online_request();
        self.selected = Some(i);
        self.online_play_error = None;
        self.lyrics_pending = false;
        self.online_queue.clear();
        self.online_queue_pos = 0;
        self.lyric_browse = None;
        self.full_seek_preview.set(None);
        self.seek_intent = None;
        self.now_online = None;
        self.now_quality.clear();
        self.online_status.clear();
        self.local_requested_at = Some(Instant::now());
        self.online_resume_position = None;
        self.last_save = Instant::now();
        let checkpoint = LastSession::Local(absolute_session_path(&path), 0.0, cue);
        checkpoint.save(false);
        self.last_checkpoint = Some(checkpoint);
        self.remember_shuffled(i);
        self.save_queue(false);
        self.song_palette = NEUTRAL_ART_LIGHT;
        self.prepare_lyric_sources(self.playback_generation, TrackKey::local(&path), query, Some(path), cx);
        cx.notify();
    }

    pub(crate) fn next_gapless_local_index(&self) -> Option<usize> {
        if self.itinerary.scoped || self.listening.blocks_next() { return None; }
        if !self.online_queue.is_empty()
            || self.now_online.is_some()
            || self.pending_online.is_some()
            || self.shuffle
        {
            return None;
        }
        let cur = self.selected?;
        match self.repeat {
            RepeatMode::One => Some(cur),
            RepeatMode::All => self.next_local_index(cur, 1, true),
            RepeatMode::Off => self.next_local_index(cur, 1, false),
        }
    }

    pub(crate) fn refresh_playback_successor(&self) {
        if let Some(prefetch) = &self.online_prefetch
            && let Some(current) = self.online_queue.get(self.online_queue_pos)
        {
            let next = self.online_prefetch_target(current);
            prefetch.send_if_modified(move |target| {
                if *target == next { return false; }
                *target = next;
                true
            });
            return;
        }
        // An enqueued file can start in the decoder before advance_playback
        // sees the boundary. Never prime the manual tail during repeat-one.
        let successor = if self.listening.blocks_next()
            || (self.repeat == RepeatMode::One && !self.manual_queue.is_empty())
        {
            None
        } else if let Some(entry) = self.manual_queue.front() {
            match &entry.track {
                QueueTrack::Local(path, cue_start) if self.selected.is_some() && self.online_queue.is_empty()
                    && self.now_online.is_none() && self.pending_online.is_none() =>
                        self.find_local_track(path, *cue_start).and_then(|i| self.tracks.get(i)),
                _ => None,
            }
        } else {
            self.next_gapless_local_index()
                .and_then(|index| self.tracks.get(index))
        };
        // DSD transport is negotiated on open. Do not turn a DoP selection
        // into PCM just because it became the next item in the queue.
        let command = successor.filter(|t| !forma_library::is_ncm(&t.path)
            && !forma_audio::dsd::is_dsd_path(&t.path))
            .map_or(Command::ClearNext, |track| Command::QueueLocal {
                path: track.path.clone(),
                origin: self.playback_generation,
                start: track.cue_start,
                end: track.cue_end,
                gain: track.replay_gain(),
            });
        self.engine.command(command);
    }

    pub(crate) fn toggle_platform_song(&mut self, song: &netease::OnlineSong, cx: &mut Context<Self>) {
            let (provider, id) = (song.provider.clone(), song.id.clone());
            if provider!=self.sources.active() {
                self.show_toast(crate::ui_format!("请先切换到{}", "Switch to {} first",crate::music_sources::name(&provider)),0xca8651,cx);
                return;
            }
            if !self.login_confirmed{self.open_login(cx);return;}
            let liked = !self.liked_online_ids.contains(&id);
            if liked {
                self.liked_online_ids.insert(id.clone());
            } else {
                self.liked_online_ids.remove(&id);
            }
            if let Some(worker) = &self.netease {
                let _ = worker.tx.send(netease::Req::Like { provider, id, liked });
            }
            self.like_pop_gen = self.like_pop_gen.wrapping_add(1);
            self.show_toast(
                if liked { crate::i18n::text("已添加到我喜欢", "Added to Liked Songs") } else { crate::i18n::text("已取消喜欢", "Removed from Liked Songs") },
                if liked { 0xe24a4a } else { self.palette().text_muted },
                cx,
            );
    }

    pub(crate) fn show_toast(&mut self, msg: impl Into<String>, accent: u32, cx: &mut Context<Self>) {
        self.toast_accent = accent;
        self.toast.set_reduced_motion(self.reduced);
        self.toast.show(msg);
        cx.notify();
    }

    pub(crate) fn trigger_collection_reveal(&mut self) {
        self.collection_reveal.set_reduced(self.reduced);
        if self.reduced {
            self.collection_reveal.jump_to(1.0);
        } else {
            self.collection_reveal.jump_to(0.0);
            self.collection_reveal.retarget(1.0);
        }
    }

    pub(crate) fn visual_dsp_config(&self) -> forma_audio::DspConfig {
        let mut cfg = self.dsp.clone();
        for (i, b) in cfg.bands.iter_mut().enumerate() {
            if let Some(mv) = self.eq_visual_gains.get(i) {
                b.gain_db = mv.value();
            }
        }
        cfg.preamp_db = self.eq_visual_preamp.value();
        cfg
    }

    pub(crate) fn playing_bar_levels(&self) -> [f32; 3] {
        if !self.snap.playing {
            return [0.22, 0.22, 0.22];
        }
        let bass = self.bands.get(3).copied().unwrap_or(0.0);
        let mid = self.bands.get(20).copied().unwrap_or(0.0);
        let treb = self.bands.get(36).copied().unwrap_or(0.0);
        if (bass + mid + treb) > 0.05 {
            [
                (0.28 + bass * 0.72).clamp(0.25, 1.0),
                (0.32 + mid * 0.68).clamp(0.28, 1.0),
                (0.24 + treb * 0.76).clamp(0.22, 1.0),
            ]
        } else {
            let e = self.audio_energy.0.max(0.25);
            let p = self.flow_t * 6.0;
            [
                (0.30 + e * 0.55 * (0.5 + 0.5 * p.sin())).clamp(0.25, 1.0),
                (0.35 + e * 0.60 * (0.5 + 0.5 * (p * 1.3 + 1.2).sin())).clamp(0.30, 1.0),
                (0.26 + e * 0.55 * (0.5 + 0.5 * (p * 0.9 + 2.4).sin())).clamp(0.22, 1.0),
            ]
        }
    }

    fn sync_eq_visual_targets(&mut self, snap: bool) {
        if self.eq_visual_gains.len() != self.dsp.bands.len() {
            self.eq_visual_gains = self
                .dsp
                .bands
                .iter()
                .map(|b| MotionValue::new(b.gain_db, MotionPreset::Precision).with_critical_damping())
                .collect();
        }
        for (mv, band) in self.eq_visual_gains.iter_mut().zip(&self.dsp.bands) {
            mv.set_reduced(self.reduced);
            if snap {
                mv.jump_to(band.gain_db);
            } else {
                mv.retarget(band.gain_db);
            }
        }
        self.eq_visual_preamp.set_reduced(self.reduced);
        if snap {
            self.eq_visual_preamp.jump_to(self.dsp.preamp_db);
        } else {
            self.eq_visual_preamp.retarget(self.dsp.preamp_db);
        }
    }

    pub(crate) fn find_local_track(&self, path: &std::path::Path, cue_start: Option<f64>) -> Option<usize> {
        if let Some(&i) = self.local_paths.get(path)
            && let Some(track) = self.tracks.get(i)
            && track.path == path && cue_matches(cue_start, track.cue_start) {
            return Some(i);
        }
        // CUE siblings share a path. A partial catalog may also be replaced
        // before the live selection is remapped.
        self.tracks.iter().position(|track| track.path == path && cue_matches(cue_start, track.cue_start))
    }

    pub(crate) fn set_dsp(&mut self, dsp: forma_audio::DspConfig, cx: &mut Context<Self>) {
        if self.dsp.crossfeed != forma_audio::CrossfeedMode::Off {
            self.last_crossfeed = self.dsp.crossfeed;
        }
        self.dsp = dsp.clone();
        self.autoeq_error = None;
        self.sync_eq_visual_targets(false);
        self.engine.command(Command::SetDsp(dsp));
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn cancel_eq_drag(&self) {
        self.eq_band_drag.set(None);
        self.preamp_drag.set(false);
    }

    pub(crate) fn set_eq_band_gain(&mut self, idx: usize, gain_db: f32, cx: &mut Context<Self>) {
        if !gain_db.is_finite() {
            return;
        }
        let mut next = self.dsp.clone();
        let Some(band) = next.bands.get_mut(idx) else {
            return;
        };
        let quantized = ((gain_db * 2.0).round() * 0.5).clamp(-12.0, 12.0);
        if (band.gain_db - quantized).abs() < 0.01 && next.peq_enabled {
            if let Some(mv) = self.eq_visual_gains.get_mut(idx) {
                mv.jump_to(band.gain_db);
            }
            cx.notify();
            return;
        }
        band.gain_db = quantized;
        next.peq_enabled = true;
        next.peq_preset_name = "自定义".into();
        self.set_dsp(next, cx);
        if let Some(mv) = self.eq_visual_gains.get_mut(idx) {
            mv.jump_to(quantized);
        }
    }

    pub(crate) fn set_eq_preamp(&mut self, db: f32, cx: &mut Context<Self>) {
        if !db.is_finite() {
            return;
        }
        let mut next = self.dsp.clone();
        let quantized = ((db * 2.0).round() * 0.5).clamp(-12.0, 6.0);
        if (next.preamp_db - quantized).abs() < 0.01 && (next.peq_enabled || quantized == 0.) {
            self.eq_visual_preamp.jump_to(next.preamp_db);
            cx.notify();
            return;
        }
        next.preamp_db = quantized;
        next.peq_enabled = true;
        next.peq_preset_name = "自定义".into();
        self.set_dsp(next, cx);
        self.eq_visual_preamp.jump_to(quantized);
    }

    pub(crate) fn apply_auto_preamp(&mut self, cx: &mut Context<Self>) {
        let mut next = self.dsp.clone();
        let val = next.auto_preamp_db();
        next.preamp_db = val;
        if val != 0. {
            next.peq_enabled = true;
            next.peq_preset_name = "自定义".into();
        }
        self.set_dsp(next, cx);
        self.show_toast(crate::ui_format!("已自动校准前置增益至 {val:+.1} dB", "Preamp adjusted to {val:+.1} dB"), 0x2fb36d, cx);
    }

    pub(crate) fn reset_eq_bands(&mut self, cx: &mut Context<Self>) {
        let mut next = self.dsp.clone();
        for band in &mut next.bands {
            band.gain_db = 0.0;
        }
        next.preamp_db = 0.0;
        next.peq_enabled = false;
        next.peq_preset_name = "直通".into();
        self.set_dsp(next, cx);
        self.show_toast(crate::i18n::text("已归零全部均衡频段", "All EQ bands reset"), self.palette().text_muted, cx);
    }

    pub(crate) fn play_local_collection(&mut self, indices: &[usize], shuffle: bool, cx: &mut Context<Self>) {
        let mut order: Vec<usize> = indices.iter().copied().filter(|&i| i < self.tracks.len()).collect();
        if order.is_empty() {
            return;
        }
        if shuffle && order.len() > 1 {
            let mut seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9_7f4a_7c15_u64, |d| d.as_nanos() as u64);
            for i in (1..order.len()).rev() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let j = (seed >> 32) as usize % (i + 1);
                order.swap(i, j);
            }
        }
        let total = order.len();
        self.shuffle = shuffle;
        self.shuffle_played.clear();
        self.reset_order();
        for &idx in &order[1..] {
            if let Some(track) = self.tracks.get(idx) {
                self.next_queue_id = self.next_queue_id.wrapping_add(1);
                self.manual_queue.push_back(QueuedTrack {
                    id: self.next_queue_id,
                    track: QueueTrack::Local(track.path.clone(), track.cue_start),
                });
            }
        }
        self.play_index_in(order[0], false, cx);
        self.show_toast(
            format!("{} · {}", if shuffle { crate::i18n::text("随机播放", "Shuffle") } else { crate::i18n::text("开始播放", "Play") }, crate::i18n::tracks(total)),
            self.palette().accent,
            cx,
        );
    }

    pub(crate) fn queue_local_collection(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        self.materialize_tail();
        self.saved_queues.invalidate_undo();
        let mut added = 0usize;
        for &idx in indices {
            if let Some(track) = self.tracks.get(idx) {
                self.next_queue_id = self.next_queue_id.wrapping_add(1);
                self.manual_queue.push_back(QueuedTrack {
                    id: self.next_queue_id,
                    track: QueueTrack::Local(track.path.clone(), track.cue_start),
                });
                added += 1;
            }
        }
        if added > 0 {
            self.save_queue(false);
            self.refresh_playback_successor();
            self.show_toast(crate::ui_format!("已将 {}曲目加入排队", "Added {} to the queue", crate::i18n::tracks(added)), self.palette().accent, cx);
        }
    }

    pub(crate) fn play_online_collection(&mut self, songs: &[netease::OnlineSong], shuffle: bool, cx: &mut Context<Self>) {
        if songs.is_empty() {
            return;
        }
        // An open FM detail may contain many previous batches. Restart from
        // the latest recommendations, not the oldest visible history row.
        let mut queue = if self.browsing_fm {
            self.online_home.as_ref().map(|home| &home.fm)
                .filter(|batch| !batch.is_empty()).cloned().unwrap_or_else(|| songs.to_vec())
        } else {
            songs.to_vec()
        };
        if shuffle && queue.len() > 1 {
            let mut seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x517c_c1b7_2722_0a95_u64, |d| d.as_nanos() as u64);
            for i in (1..queue.len()).rev() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let j = (seed >> 32) as usize % (i + 1);
                queue.swap(i, j);
            }
        }
        if self.browsing_fm {
            self.start_personal_fm(queue, 0, false, cx);
            return;
        }
        let Some(start) = queue.iter().position(|song| self.can_start_online(song)) else {
            self.unavailable_song(cx);
            return;
        };
        self.start_online_order(queue[start].clone(), false, cx, |state| {
            state.shuffle = shuffle;
            state.online_queue = queue;
            state.online_queue_pos = start;
        });
        cx.notify();
    }

    pub(crate) fn import_autoeq_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::text("选择 AutoEQ / EqualizerAPO (.txt)", "Choose an AutoEQ or Equalizer APO file (.txt)").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                let _ = this.update(cx, |state, cx| match forma_audio::DspConfig::parse_autoeq_txt(&text) {
                    Ok(mut parsed) => {
                        parsed.crossfeed = state.dsp.crossfeed;
                        parsed.replay_gain = state.dsp.replay_gain;
                        parsed.rg_prevent_clipping = state.dsp.rg_prevent_clipping;
                        parsed.dsd_mode = state.dsp.dsd_mode;
                        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                            parsed.peq_preset_name = stem.chars().take(16).collect();
                        }
                        let preset_label = parsed.peq_preset_name.clone();
                        state.set_dsp(parsed, cx);
                        state.show_toast(crate::ui_format!("已导入 AutoEQ · {preset_label}", "Imported AutoEQ · {preset_label}"), 0x2fb36d, cx);
                    }
                    Err(err) => {
                        state.autoeq_error = Some(err);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn refresh_transport_snapshot(&mut self) {
        self.engine.update_snapshot(&mut self.snap);
        // The engine applies volume commands asynchronously. A stale snapshot
        // must not undo a tick or turn a second mute click into another mute.
        if let Some((value, sent)) = self.volume_request {
            if self.snap.volume == value || sent.elapsed() > Duration::from_millis(400) {
                self.volume_request = None;
            } else {
                self.snap.volume = value;
            }
        }
    }

    fn set_transport_volume(&mut self, next: f32, cx: &mut Context<Self>) {
        self.volume_request = Some((next, Instant::now()));
        self.snap.volume = next;
        self.engine.command(Command::Volume(next));
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn adjust_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.snap.volume + delta).clamp(0.0, 1.0);
        if next > 0.001 {
            self.muted_volume = None;
        }
        self.set_transport_volume(next, cx);
    }

    pub(crate) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let next = if self.snap.volume > 0.001 {
            self.muted_volume = Some(self.snap.volume);
            0.0
        } else {
            self.muted_volume.take().unwrap_or(0.6).clamp(0.05, 1.0)
        };
        self.set_transport_volume(next, cx);
    }

    pub(crate) fn lyric_time(&self) -> f64 {
        self.stage_position().map_or(0., |t| self.lyric_time_for_position(t))
    }

    // Instrumentals and the acoustic map run on transport time. A per-track
    // text correction must not move the downbeat in a lyric-free scene.
    pub(crate) fn stage_position(&self) -> Option<f64> {
        if let Some(pos) = self.online_resume_position && self.pending_online.is_none() {
            return Some(pos);
        }
        if !self.snapshot_matches_track(&self.snap) {
            return None;
        }
        if (self.lyric_style.has_performance() || self.lyric_style.is_scrolling()
                || self.lyric_style == crate::lyrics_page::LyricStyle::Doom)
            && !self.reduced_stage_motion() && self.snap.playing
            && !self.lyric_seek_pending(&self.snap)
        {
            let position = self.stage_clock.position(self.snap.position);
            Some(position.min(self.snap.duration.max(self.snap.position)))
        } else {
            Some(self.position_with_seek(&self.snap))
        }
    }

    pub(crate) fn snapshot_matches_track(&self, snapshot: &Snapshot) -> bool {
        if self.pending_online.is_some() {
            return false;
        }
        if let Some(track) = &self.now_online {
            return snapshot.stream_ready.is_some() && snapshot.stream_ready == self.active_online_request
                && track.path == snapshot.track;
        }
        // A paused CUE sibling may share the path and have no first-output timestamp.
        // A gapless transition belongs to its successor after sync_gapless_track.
        if snapshot.source != self.engine.current_source()
            || snapshot.gapless_origin == Some(self.playback_generation) {
            return false;
        }
        if let (Some(requested), Some(output)) = (self.local_requested_at, snapshot.first_output_at)
            && output < requested { return false; }
        self.current_track().is_some_and(|track| track.path == snapshot.track)
    }

    pub(crate) fn transport_duration(&self) -> f64 {
        if self.online_resume_position.is_some() && self.pending_online.is_none() {
            return self.online_queue.get(self.online_queue_pos).map_or(0.0, |song| song.duration.max(0.0));
        }
        if self.snapshot_matches_track(&self.snap) { self.snap.duration.max(0.0) } else { 0.0 }
    }

    pub(crate) fn lyric_seek_pending(&self, snapshot: &Snapshot) -> bool {
        self.seek_intent.is_some_and(|(_, since, seek)| {
            snapshot.completed_seek < seek && since.elapsed() <= Duration::from_millis(650)
        })
    }

    pub(crate) fn lyric_time_at(&self, snapshot: &Snapshot) -> f64 {
        if !self.snapshot_matches_track(snapshot) {
            return 0.0;
        }
        self.lyric_time_for_position(self.position_with_seek(snapshot))
    }

    fn position_with_seek(&self, snapshot: &Snapshot) -> f64 {
        self.seek_intent.filter(|_| self.lyric_seek_pending(snapshot))
            .map_or(snapshot.position, |(position, _, _)| f64::from(position))
    }

    pub(crate) fn lyric_time_for_position(&self, position: f64) -> f64 {
        position - f64::from(self.lyric_sources.preferences.source().offset_ms) / 1000.0
    }

    pub(crate) fn commit_lyric_seek(&mut self, time: f64, cx: &mut Context<Self>) {
        if !time.is_finite() || (!self.snapshot_matches_track(&self.snap)
            && (self.online_resume_position.is_none() || self.pending_online.is_some())) {
            return;
        }
        let position = (time + f64::from(self.lyric_sources.preferences.source().offset_ms) / 1000.0).max(0.0);
        let position = if self.snap.duration > 0.0 { position.min(self.snap.duration) } else { position };
        self.commit_seek(position as f32, cx);
    }

    fn seek_seconds(value: f32, duration: f64) -> f64 {
        // The slider is f32. Restore the exact frame boundary when it reaches
        // its maximum, even if the displayed duration rounded down.
        if duration > 0.0 && value >= duration as f32 {
            duration
        } else {
            f64::from(value.max(0.0))
        }
    }

    pub(crate) fn commit_seek(&mut self, value: f32, cx: &mut Context<Self>) {
        self.fm.cancel_wait();
        self.transport_wake.notify_one();
        // A restored online song is still offline until the user presses play.
        if value.is_finite() && self.online_resume_position.is_some() && self.pending_online.is_none()
            && let Some(song) = self.online_queue.get(self.online_queue_pos) {
            let pos = Self::seek_seconds(value, song.duration);
            self.online_resume_position = Some(pos);
            self.snap.position = pos;
            self.playhead.jump_to(pos as f32);
            self.full_seek_preview.set(None);
            let checkpoint = LastSession::Online(song.clone(), pos);
            checkpoint.save(false);
            self.last_checkpoint = Some(checkpoint);
            cx.notify();
            return;
        }
        if !value.is_finite() || !self.snapshot_matches_track(&self.snap) {
            return;
        }
        let seconds = Self::seek_seconds(value, self.snap.duration);
        let value = seconds as f32;
        self.lyric_browse = None;
        if let Some(stage) = &self.lyric {
            let time = self.lyric_time_for_position(seconds);
            self.lyric_scroll_spring.jump_to(stage.lyrics.active(time).unwrap_or(0) as f32);
        }
        self.full_seek_preview.set(None);
        if self.listening.b.is_some() {
            self.listening.reset_marks();
            if let Some(t) = self.current_track() {
                self.engine.command(Command::LoadRangePaused {
                    path: t.path.clone(), start: t.cue_start.unwrap_or_default(),
                    end: t.cue_end, position: seconds,
                });
                if self.snap.playing { self.engine.command(Command::Resume); }
                self.refresh_playback_successor();
            }
        }
        let seek = self.engine.seek(seconds);
        self.seek_intent = Some((value, Instant::now(), seek));
        self.playhead.jump_to(value);
        cx.notify();
    }

    fn sync_gapless_track(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if playback.gapless_origin != Some(self.playback_generation)
            || playback.source != self.engine.current_source()
            || !self.online_queue.is_empty() || self.now_online.is_some() || self.pending_online.is_some()
        {
            return;
        }
        let Some(index) = self.find_local_track(&playback.track, playback.gapless_start) else {
            return;
        };
        if matches!(self.manual_queue.front().map(|entry| &entry.track),
            Some(QueueTrack::Local(path, start)) if path == &playback.track
                && cue_matches(*start, playback.gapless_start))
        {
            self.remember_departure();
            self.saved_queues.invalidate_undo();
            self.manual_queue.pop_front();
        }
        let keep_lyrics = self.selected == Some(index) && self.lyric.is_some();
        self.listening.reset_marks();
        let track = &self.tracks[index];
        let path = track.path.clone();
        let query = (!keep_lyrics).then(|| LyricQuery {
            title: track.title.clone(),
            artist: track.artist.clone(),
            duration: track.duration,
        });
        self.selected = Some(index);
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.lyric_browse = None;
        self.lyric_scroll_spring.jump_to(0.0);
        self.full_seek_preview.set(None);
        self.seek_intent = None;
        self.playhead.jump_to(playback.position as f32);
        self.local_requested_at = None;
        self.checkpoint_playback(playback);
        self.remember_shuffled(index);
        self.save_queue(false);
        if let Some(query) = query {
            self.song_palette = NEUTRAL_ART_LIGHT;
            self.prepare_lyric_sources(self.playback_generation, TrackKey::local(&path), query, Some(path), cx);
        } else {
            self.apply_track_visual();
        }
        self.refresh_playback_successor();
        cx.notify();
    }

    fn advance_playback(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if playback.ended && !playback.playing && !self.advance_guard && self.snapshot_matches_track(playback)
            && !self.seek_intent.is_some_and(|(_, _, serial)| playback.completed_seek < serial)
            && !(self.online_queue.is_empty() && self.session_catalog_is_partial)
            && (self.online_queue.is_empty() || playback.stream_ready == self.active_online_request) {
            self.advance_guard = true;
            if self.sleep_at_boundary(cx) { return; }
            if self.repeat == RepeatMode::One {
                if let Some(i) = self.selected { self.play_index_in(i, false, cx); }
                else if let Some(song) = self.current_online_song() { self.send_play(song, false, cx); }
                return;
            }
            if self.play_next_manual(cx) { return; }
            if self.personal_fm_active() {
                self.await_fm_tail(false, cx);
                return;
            }
            if self.itinerary.scoped {
                if self.repeat == RepeatMode::All {
                    self.cycle_scope(cx);
                }
                return;
            }
            if !self.online_queue.is_empty() {
                if let Some(next) = self.next_automatic_index(self.online_queue_pos, self.online_queue.len()) {
                    self.play_online_at(next, false, cx);
                }
            } else if let Some(current) = self.selected
                && let Some(next) = self.next_automatic_index(current, self.tracks.len()) {
                self.play_index_in(next, false, cx);
            }
        }
        if !playback.ended {
            self.advance_guard = false;
        }
    }

    fn apply_library_catalog(&mut self, catalog: LibraryCatalog, window: &mut Window, cx: &mut Context<Self>) {
        let LibraryCatalog { tracks, albums, artists, folders, search, paths, offline } = catalog;
        self.offline = offline;
        self.local_paths = paths;
        self.selected = self.current_track().and_then(|current|
            tracks.iter().position(|track| track.path == current.path && cue_matches(current.cue_start, track.cue_start)));
        self.tracks = tracks;
        self.reset_sonic_catalog();
        self.warm_sonic_catalog(cx);
        self.clear_missing_local_lyrics();
        self.index_listening_catalog();
        if self.selected.is_some() || self.active_online_request.is_some() { self.refresh_playback_successor(); }
        if self.atlas.open { self.prepare_atlas(cx); }
        self.search_index = search;
        self.search_local.clear();
        self.search_lyrics.clear();
        if self.search_open { self.search_changed(cx); }
        self.shelf_cache = Default::default();
        self.album_shelf = Arc::new(albums);
        self.index_album_info();
        self.studio.favorites_changed();
        self.refresh_album_info(cx);
        self.artist_shelf = Arc::new(artists);
        self.folder_shelf = Arc::new(folders);
        self.invalidate_collection_return();
        self.hub_album = None;
        self.invalidate_local_artwork(window);
        if self.hub_stack.iter().any(|e| e.room == hub::Room::Library && e.entity.is_none()) {
            self.layout_library(true);
        }
        cx.notify();
    }

    pub(crate) fn set_backdrop_visibility(&mut self, visible: bool, window: &mut Window) {
        // A hidden player can still receive transport events. Do not let a
        // queued redraw rebuild the rain targets before the window returns.
        self.backdrop_suspended = !visible;
        if !visible {
            self.stage_backdrop.clear(window);
            self.wallpaper_backdrop.clear(window);
        }
    }

    pub(crate) fn reset_visual_clock(&mut self) {
        self.stage_clock = Default::default();
        if let Some(timing) = &mut self.timing {
            timing.stage_frame(None);
        }
        self.last = Instant::now();
        self.last_render_animated = false;
        self.ambient_wake = None;
    }

    fn poll_catalogue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.scan_rx.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(LibraryScan::Resume(track, position))) if self.playback_generation == 0 => {
                self.session_catalog_is_partial = true;
                self.apply_library_catalog(LibraryCatalog::new(vec![track]), window, cx);
                self.restore_last_session(0, position, cx);
            }
            Some(Ok(LibraryScan::Complete(catalog, restore, report))) => {
                self.maintenance.update(report, &catalog.tracks);
                self.scan_rx = None;
                self.session_catalog_is_partial = false;
                self.apply_library_catalog(catalog, window, cx);
                self.timing_event("library_ready");
                if self.playback_generation == 0 && let Some((index, position)) = restore {
                    self.restore_last_session(index, position, cx);
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_rx = None;
                self.session_catalog_is_partial = false;
                cx.notify();
            }
            _ => {}
        }
        if self.download_scan_pending && self.scan_rx.is_none() {
            self.rescan_library(cx);
        }
    }

    fn schedule_ambient_frame(&mut self, now: Instant, interval: Duration, cx: &mut Context<Self>) {
        if self.ambient_wake.as_ref().is_some_and(|(deadline, _)| *deadline > now && *deadline <= now + interval) {
            return;
        }
        let task = cx.spawn(async move |state, cx| {
            cx.background_executor().timer(interval).await;
            let _ = state.update(cx, |_, cx| cx.notify());
        });
        self.ambient_wake = Some((now + interval, task));
    }

    pub fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Duration> {
        let vs = window.viewport_size();
        self.vw = f32::from(vs.width);
        self.content_top = 0.0;
        #[cfg(target_os = "windows")]
        if !window.is_fullscreen() {
            self.content_top = crate::window_chrome::HEIGHT;
        }
        self.vh = (f32::from(vs.height) - self.content_top).max(0.0);
        if self.search_focus_pending && self.search_open {
            self.search_focus_pending = false;
            let fh = self.search_input.read(cx).focus_handle(cx);
            fh.focus(window, cx);
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f32();
        #[cfg(test)]
        let elapsed = self.capture_step.unwrap_or(elapsed);
        let dt = hub::navigation::frame_step(elapsed, self.last_render_animated, &mut self.frame_cadence);
        #[cfg(test)]
        let dt = self.capture_step.unwrap_or(dt);
        self.last = now;
        if self.lyric_browse.is_some_and(|(_, since)| since.elapsed() >= Duration::from_secs(4)) {
            self.lyric_browse = None;
        }
        let mut animate = self.editor.tick(dt, self.reduced);

        self.search_mix.retarget(if self.search_open { 1.0 } else { 0.0 });
        self.login_mix.retarget(if self.login_open { 1.0 } else { 0.0 });
        let result_geometry = [self.local_result_mix.value(), self.online_result_mix.value()];
        for motion in [
            &mut self.search_mix,
            &mut self.result_mix,
            &mut self.local_result_mix,
            &mut self.online_result_mix,
            &mut self.version_mix,
            &mut self.login_mix,
        ] {
            motion.set_reduced(self.reduced);
            if motion.step(dt) { animate = true; }
        }
        if self.search_open && self.search_keyboard_scroll
            && result_geometry != [self.local_result_mix.value(), self.online_result_mix.value()]
            && let Some(selection) = self.search_selected
        {
            self.scroll_to_search_result(selection);
        }
        if self.hub_page_open && self.hub_page_wheel_zoom < hub::PAGE_FOCUS_ZOOM - 0.002 {
            let amount = if self.reduced { 1. } else { -(-dt * 6.).exp_m1() };
            self.hub_page_wheel_zoom += (hub::PAGE_FOCUS_ZOOM - self.hub_page_wheel_zoom) * amount;
            if (hub::PAGE_FOCUS_ZOOM - self.hub_page_wheel_zoom).abs() < 0.002 {
                self.hub_page_wheel_zoom = hub::PAGE_FOCUS_ZOOM;
            } else {
                animate = true;
            }
        }
        if self.hub_focus_pending && !self.editor.open && !self.scenes.editing() && !self.search_open && self.search_mix.value() == 0.0 {
            self.hub_focus_pending = false;
            let source = self.search_return_focus.take()
                .filter(|_| self.search_anchor(self.search_from_library).is_some());
            source.unwrap_or_else(|| self.hub_focus.clone()).focus(window, cx);
        }
        if self.search_update_pending {
            // Fade the old results within 80 ms, including when typing continuously.
            let remaining = (self.result_mix.value() - dt / 0.08).max(0.0);
            self.result_mix.jump_to(remaining);
            if remaining == 0.0 || self.reduced { self.commit_search(cx); }
            animate = true;
        }
        // Slider and MediaScrubber now own their capture and cancel on the
        // activation edge. A polling reset here also discarded legitimate
        // pointer input before the platform finished activating a window.
        if !window.is_window_active() {
            self.cancel_eq_drag();
        }
        self.refresh_transport_snapshot();
        animate |= self.tick_dock(now, dt, window, cx);
        if self.snap.gapless_origin == Some(self.playback_generation) {
            self.sync_gapless_track(&self.snap.clone(), cx);
        }
        animate |= self.hub_tick(dt, cx);
        animate |= self.immersive.tick(dt, self.reduced);

        // Fluid EQ fader & preamp morphing
        for mv in &mut self.eq_visual_gains {
            mv.set_reduced(self.reduced);
            if mv.step(dt) {
                animate = true;
            }
        }
        self.eq_visual_preamp.set_reduced(self.reduced);
        if self.eq_visual_preamp.step(dt) {
            animate = true;
        }
        self.collection_reveal.set_reduced(self.reduced);
        if self.collection_reveal.step(dt) {
            animate = true;
        }
        self.toast.set_reduced_motion(self.reduced);
        if self.toast.tick(dt) {
            animate = true;
        }

        let stage_visible = self.immersive.stage_visible() || self.play_card_lyrics_mix() > 0.002;
        let home_uses_wallpaper = !stage_visible && (self.backdrop_path.is_some()
            || self.backdrop_image.is_some() || self.hub_playback_exposes_desktop());
        let stage_reduced = self.reduced_stage_motion();
        let dynamic_background = !self.backdrop_suspended
            && !self.stage_backdrop_mode.is_static() && !home_uses_wallpaper;
        let foreground_stage = stage_visible || self.card_page_progress(2) > 0.05;
        let animate_stage = (foreground_stage || dynamic_background) && !stage_reduced;
        if let Some(pos) = self.online_resume_position && self.pending_online.is_none() {
            self.snap.position = pos;
            self.snap.duration = self.transport_duration();
            self.playhead.jump_to(pos as f32);
        } else if !self.snapshot_matches_track(&self.snap) {
            self.playhead.jump_to(0.0);
        } else if let Some((position, _, _)) = self.seek_intent.filter(|_| self.lyric_seek_pending(&self.snap)) {
            self.playhead.jump_to(position);
            animate = true;
        } else if self.snap.playing && animate_stage {
            self.playhead.retarget(self.snap.position as f32);
            self.playhead.step(dt);
        } else {
            // A moving spring would keep a static library redrawing at display
            // refresh rate. At clock cadence use the exact audio position.
            self.playhead.jump_to(self.snap.position as f32);
        }
        if self.last_settings.elapsed().as_secs_f32() > 10.0 {
            self.save_settings();
            self.last_settings = now;
        }
        self.poll_catalogue(window,cx);

        let acoustic_meters = self.hub_acoustic_mode && !self.hub_page_open;
        let meters_visible = acoustic_meters
            || (self.immersive.sheet_open
                && self.immersive.sheet_tab == 4
                && self.immersive.quality_subtab == 0)
            || self.overlay.read(cx).is_visible();
        self.engine.set_meters_active(meters_visible);
        let audible = self.snap.playing && self.snap.output_open && !self.snap.output_reconnecting
            && !self.snap.stream_waiting && !self.lyric_seek_pending(&self.snap)
            && self.pending_online.is_none() && self.snapshot_matches_track(&self.snap);
        let smooth_stage = animate_stage && audible
            && (self.lyric_style.has_performance() || self.lyric_style.is_scrolling()
                || self.lyric_style == crate::lyrics_page::LyricStyle::Doom);
        self.stage_clock.tick(
            smooth_stage.then_some((self.playback_generation, self.snap.completed_seek)),
            self.snap.position, f64::from(elapsed),
        );
        if self.snap.playing {
            if meters_visible {
                animate = true;
                self.engine.tap_mono(&mut self.tap);
            } else if animate_stage && audible {
                // The background consumes only the last 20 ms. Keep full display
                // cadence for live lyrics and user interactions on top of it.
                animate |= foreground_stage;
                let samples = crate::lyric_backdrop::AudioEnvelope::window(self.snap.spec.sample_rate);
                self.engine.tap_mono_tail(&mut self.tap, samples);
            } else {
                self.tap.clear();
            }
            if meters_visible {
                let rate = self.snap.spec.sample_rate.max(44_100);
                let mut raw_bands = [0.0f32; BANDS];
                forma_audio::bands::compute(&self.tap, rate, &mut raw_bands);
                for (dst, &src) in self.bands.iter_mut().zip(&raw_bands) {
                    *dst = if src > *dst {
                        *dst * 0.25 + src * 0.75
                    } else {
                        *dst * 0.45 + src * 0.55
                    };
                }
                self.peaks.step(&self.bands, dt);
                self.engine.tap_stereo(&mut self.stereo_tap);
                self.meter = self.engine.stereo_meter();
                let decay = (-dt * 1.6).exp();
                let levels = [self.meter.peak_l, self.meter.peak_r];
                for (hold, lvl) in self.meter_peak_hold.iter_mut().zip(levels) {
                    *hold = if lvl > *hold { lvl } else { *hold * decay };
                }
                self.meter_clip_hold = if self.meter.clipped {
                    2.0
                } else {
                    (self.meter_clip_hold - dt).max(0.0)
                };
            }
        } else {
            self.tap.clear();
            self.stereo_tap.clear();
            self.meter = forma_audio::StereoMeter::default();
            if meters_visible {
                let decay = (-dt * 2.5).exp();
                for v in &mut self.bands {
                    *v *= decay;
                }
                self.peaks.step(&self.bands, dt);
                for hold in &mut self.meter_peak_hold {
                    *hold *= decay;
                }
                self.meter_clip_hold = (self.meter_clip_hold - dt).max(0.0);
                if self.meter_peak_hold.iter().any(|&v| v > 0.005)
                    || self.bands.iter().any(|&v| v > 0.005)
                    || self.meter_clip_hold > 0.0
                {
                    animate = true;
                }
            }
        }
        let releasing = self.audio_envelope.step(
            &self.tap,
            audible,
            stage_reduced,
            self.snap.spec.sample_rate,
            elapsed,
        );
        animate |= releasing && !audible && animate_stage;
        let target_energy = if audible && !stage_reduced {
            (self.audio_envelope.bass, self.audio_envelope.vocal)
        } else {
            (0.0, 0.0)
        };
        let blend_e = if stage_reduced { 1. } else { -(-elapsed.min(0.12) * 15.).exp_m1() };
        self.audio_energy.0 += (target_energy.0 - self.audio_energy.0) * blend_e;
        self.audio_energy.1 += (target_energy.1 - self.audio_energy.1) * blend_e;
        if !audible && (self.audio_energy.0 > 0.004 || self.audio_energy.1 > 0.004) {
            animate = true;
        } else if !audible {
            self.audio_energy = (0.0, 0.0);
        }
        self.stage_backdrop
            .step_time(self.audio_envelope, audible && dynamic_background, stage_reduced, elapsed);
        self.stage_backdrop.poll_worker(now, window);
        if self.stage_backdrop.step_transition(dt, self.reduced, window) {
            animate = true;
        }

        if let Some(stage) = &self.lyric
            && self.lyric_style.is_scrolling()
        {
            let time = self.lyric_time();
            animate |= stage.lyrics.follow(
                &mut self.lyric_scroll_spring, time, self.lyric_browse.map(|(p,_)| p),
                stage_reduced || !stage_visible, dt,
            );
        }

        if self.dialog_focus_pending && self.overlay.read(cx).is_visible() {
            self.dialog_focus_pending = false;
            self.output_detail_scroll.set_offset(Default::default());
            self.focus.get("hub.dlg", cx).focus(window, cx);
        }
        self.overlay.update(cx, |o, cx| {
            o.set_reduced_motion(self.reduced);
            if o.tick(window, cx) {
                animate = true;
            }
        });
        self.play_breath.set_reduced(self.reduced);
        self.play_breath.retarget(if self.snap.playing { 1.0 } else { 0.0 });
        animate |= self.play_breath.step(dt);
        let song = self.stage_song_id();
        let cover = self.active_play_cover();
        let print=if cover.is_none(){self.current_sleeve()}else{None};
        animate |= self.play_motion.update(
            song, cover, print, self.snap.playing, self.hub_acoustic_mode, self.reduced, dt,
        );
        self.update_music_map(song, cx);
        self.update_scene_plan(song, cx);
        self.index_playing(cx);
        self.update_seek_preview(song, window, cx);
        let visible = window.is_visible();
        self.last_render_animated = visible && animate;
        if visible && !self.reduced && audible {
            self.flow_t = (self.flow_t + elapsed.min(0.05)) % 96.0;
        }
        if self.last_render_animated {
            window.request_animation_frame();
            None
        } else if visible && animate_stage && audible {
            // Align passive playback with the 33 ms background shader cadence.
            Some(Duration::from_millis(33))
        } else if visible && self.snap.playing {
            Some(Duration::from_millis(100))
        } else if visible && let Some((_, since)) = self.lyric_browse {
            Some(Duration::from_secs(4).saturating_sub(since.elapsed()))
        } else {
            None
        }
    }
}

fn lyric_scene_opacity(stage_phase: f32, has_wallpaper: bool, desktop_opacity: Option<f32>) -> f32 {
    match desktop_opacity {
        Some(opacity) => stage_phase * opacity,
        None if has_wallpaper => stage_phase,
        None => 1.0,
    }
}

impl AppState {
    /// Follow the same stacking order as the overlays in render(). The
    /// winning scope is re-evaluated when a nested prompt closes or is added.
    fn modal_tab_scope(&self, cx: &gpui::App) -> Option<&'static str> {
        let library = &self.library_mgr;
        Some(if self.playlist_manager.is_some() {
            "mgr.sheet"
        } else if self.versions_open() {
            "hub.versions.dialog"
        } else if self.album_info_open() {
            "album.info.dialog"
        } else if self.maintenance_open() {
            "repair:dialog"
        } else if library.delete_confirm.is_some() {
            "hub.del.confirm"
        } else if library.playlist_prompt.is_some() {
            "hub.pl.prompt"
        } else if library.playlist_picker.is_some() {
            "hub.pl.picker"
        } else if library.tag_editor.is_some() {
            "hub.tag.dialog"
        } else if library.tools_open {
            "hub.tools.dialog"
        } else if self.overlay.read(cx).is_visible() {
            "hub.dlg"
        } else if self.search_open {
            "hub.search.panel"
        } else if self.online_open {
            "hub.online.panel"
        } else if self.login_open {
            "hub.login.panel"
        } else if self.naming_district() {
            "atlas.editor"
        } else {
            return None;
        })
    }

    // A pointer click can leave focus on the lyrics toggle, a transport
    // button or a slider. Claim Space before GPUI arms a second click on
    // key-up, but leave explicit keyboard navigation and text entry alone.
    fn capture_player_space(
        &mut self,
        event: &gpui::KeyDownEvent,
        keyboard_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key != "space" || event.keystroke.modifiers.modified()
            || window.default_prevented() || self.immersive.sheet_open
            || self.scenes.editing() || self.editor.visible() || self.modal_tab_scope(cx).is_some()
        {
            return;
        }
        let stage = self.immersive.enabled;
        let dock = self.immersive.dock_focus();
        let in_dock = dock.contains_focused(window, cx);
        let dock_focused = dock.is_focused(window);
        let page = stage || self.player_showing_lyrics()
            || (self.hub_page_open && self.hub_page_target == Some(2));
        let background = self.immersive.stage_focus.is_focused(window)
            || self.hub_focus.is_focused(window) || window.focused(cx).is_none();
        if !page && !in_dock && !(background && self.hub_stack.is_empty()
            && (self.hub_page_open || self.hub_card_focus.is_none())
            && (self.selected.is_some() || self.now_online.is_some()))
        {
            return;
        }
        if self.navigation_key(event, window, cx) {
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if keyboard_focus && !background && !dock_focused
            && !self.focus.get("dock.seek", cx).is_focused(window)
            && !self.focus.get("dock.volume", cx).is_focused(window)
        {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        if !keyboard_focus && !background {
            let owner = if stage { &self.immersive.stage_focus } else { &self.hub_focus };
            owner.focus(window, cx);
        }
        self.immersive.wake();
        self.toggle_play_in(false, cx);
    }

    /// Handle an unclaimed Tab only after the focused control has seen it.
    /// The stage, studio and navigation menu each have their own focus order.
    pub(crate) fn handle_main_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        // Printable keys must reach GPUI's text dispatcher. Stopping them in
        // a field's key listener would suppress both typing and shortcuts.
        let settings = self.hub_page_target == Some(3);
        let field = if settings {
            self.profile_name_input.iter().chain(&self.download_template_input)
                .find_map(|input| {
                    let field = input.read(cx);
                    field.focus_handle().is_focused(window).then(|| field.is_composing())
                })
        } else {
            None
        };
        let search = if settings {
            self.download_search_input.as_ref()
        } else {
            self.song_search_input().or_else(|| self.history_search_input(cx))
        };
        if let Some(composing) = field.or_else(|| {
            let search = search?.read(cx);
            search.focus_handle(cx).is_focused(window).then(|| search.is_composing(cx))
        }) {
            if key.key != "tab" {
                return;
            }
            if composing {
                // Keep the candidate list active and avoid inserting a tab.
                cx.stop_propagation();
                return;
            }
        }
        let plain_tab = key.key == "tab" && !modifiers.control && !modifiers.alt && !modifiers.platform;
        if (plain_tab || key.key == "escape") && !window.default_prevented()
            && !self.editor.visible() && !self.scenes.editing()
            && let Some(key_scope) = self.modal_tab_scope(cx)
        {
            if plain_tab {
                let scope = self.focus.get(key_scope, cx);
                window.focus_tab_within(&scope, modifiers.shift, cx);
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            if matches!(key_scope, "hub.login.panel" | "hub.online.panel") {
                if !event.is_held {
                    if key_scope == "hub.login.panel" {
                        self.close_login(cx);
                    } else {
                        self.online_open = false;
                    }
                    self.hub_focus.focus(window, cx);
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
        }
        if !plain_tab
            || self.immersive.enabled || self.immersive.sheet_open || self.scenes.editing()
        {
            return self.handle_stage_key(event, window, cx);
        }
        if window.default_prevented() {
            return;
        }
        if self.navigation_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if self.editor.visible() {
            return;
        }
        let entering_settings = self.hub_page_open && self.hub_page_target == Some(3)
            && (self.hub_focus.is_focused(window) || self.immersive.stage_focus.is_focused(window)
                || window.focused(cx).is_none());
        if entering_settings && !modifiers.shift {
            self.focus.get("prefs.nav", cx).focus(window, cx);
        } else if modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Shared controls and the detached mini player follow the same setting.
        cx.set_reduce_motion(self.reduced);
        #[cfg(windows)]
        if crate::desktop::mini_open(cx) {
            // The mini player has no comparison controls. Leave any audition
            // paused with the normal DSP policy before hiding its dialog.
            if self.versions_open() { self.close_versions(cx); }
            self.refresh_transport_snapshot();
            self.poll_catalogue(window,cx);
            self.index_playing(cx);
            self.update_video_backdrop(window,cx);
            if let Some(surface) = crate::desktop::mini::render_mode(self,window,cx) {
                return surface;
            }
            self.caption_appearance = None;
            self.applied_background = None;
            self.reset_visual_clock();
        }
        let clock_delay = self.tick(window, cx);
        if self.library_mgr.pending_artwork_invalidation {
            self.library_mgr.pending_artwork_invalidation = false;
            self.invalidate_local_artwork(window);
        }
        self.begin_artwork_frame(window);
        #[cfg(target_os = "windows")]
        if self.pending_video_backdrop.is_some() || self.backdrop_viewport.is_some() {
            self.update_video_backdrop(window, cx);
        }
        let desktop_visible = self.playback_exposes_desktop();
        let normal_desktop = self.hub_playback_exposes_desktop();
        // Only one system effect. A second theme-coloured acrylic layer
        // would change the apparent opacity independently of the glass sliders.
        let appearance = if !desktop_visible {
            gpui::WindowBackgroundAppearance::Opaque
        } else if self.surfaces.desktop_blur {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Transparent
        };
        if self.applied_background != Some(appearance) {
            window.set_background_appearance(appearance);
            self.applied_background = Some(appearance);
        }
        let palette = self.palette();
        let stage_phase = self.immersive.phase();
        if let Some(timing) = &mut self.timing {
            #[cfg(windows)]
            if self.stage_backdrop.take_night_update() && self.immersive.enabled && self.snap.playing {
                timing.event("rain_native");
            }
            let frame = if !cfg!(windows) || !self.immersive.enabled {
                None
            } else if self.stage_backdrop_mode == crate::lyric_backdrop::StageBackdropMode::CinemaBokeh {
                Some(if desktop_visible { "cinema_transparent_frame" } else { "cinema_opaque_frame" })
            } else if self.lyric_style.has_performance()
                && self.lyrics_view && self.snap.playing && !self.reduced
            {
                Some(match self.lyric_style {
                    crate::lyrics_page::LyricStyle::Monet => "monet_frame",
                    crate::lyrics_page::LyricStyle::Mad => "mad_frame",
                    crate::lyrics_page::LyricStyle::Coast => "coast_frame",
                    crate::lyrics_page::LyricStyle::Orbit => "orbit_frame",
                    crate::lyrics_page::LyricStyle::Journal => "journal_frame",
                    crate::lyrics_page::LyricStyle::Roma => "roma_frame",
                    _ => "sleeve_frame",
                })
            } else {
                None
            };
            timing.stage_frame(frame);
        }
        #[cfg(target_os = "windows")]
        if self.caption_appearance != Some(self.theme_light) {
            crate::window_chrome::main_frame(window, palette, self.theme_light);
            self.caption_appearance = Some(self.theme_light);
        }
        // GPUI switches input modality before dispatching KeyDown. Retain
        // the modality that gave the currently rendered control its focus.
        let keyboard_focus = window.last_input_was_keyboard();
        let mut root = div().id("forma-root").size_full().relative()
            .when(!desktop_visible, |root| root.bg(gpui::rgb(palette.canvas)))
            .track_focus(&self.immersive.stage_focus)
            .capture_key_down(cx.listener(move |s, event, w, cx| {
                s.capture_player_space(event, keyboard_focus, w, cx)
            }))
            .on_key_down(cx.listener(Self::handle_main_key));
        if self.scenes.editing() {
            #[cfg(target_os = "windows")]
            if self.content_top>0. && !self.immersive.enabled {
                root=root.child(crate::window_chrome::titlebar(
                    window,palette,normal_desktop,self.reduced,self.navigation_trigger(cx),self.workspace_switcher(cx),
                ));
            }
            root=root.child(self.render_theme_studio(window,cx));
            if let Some(delay)=clock_delay {
                self.schedule_ambient_frame(Instant::now(),delay,cx);
            }
            return root;
        }
        // Paint the Home layer throughout the transition. The lyric scene fades
        // over it using the same phase as the immersive workspace.
        if let Some(image) = self.backdrop_image.clone() {
            if stage_phase < 1.0 && !self.backdrop_suspended {
                self.wallpaper_backdrop.sync(&image, window);
            }
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(self.home_wallpaper_opacity())
                    .child(gpui::img(image).size_full().object_fit(gpui::ObjectFit::Cover)),
            );
        } else if self.wallpaper_backdrop.frame().is_some() {
            self.wallpaper_backdrop.clear(window);
        }
        let play_card_lyrics = self.play_card_lyrics_mix();
        let rain_mode = matches!(
            self.stage_backdrop_mode,
            crate::lyric_backdrop::StageBackdropMode::NebbiaCover
                | crate::lyric_backdrop::StageBackdropMode::NebbiaNight
        );
        let nebbia_writing = rain_mode
            && self.lyric_style == crate::lyrics_page::LyricStyle::Nebbia
            && !self.reduced
            && ((self.lyrics_view && stage_phase > 0.002) || play_card_lyrics > 0.002);
        let has_wallpaper = self.backdrop_path.is_some() || self.backdrop_image.is_some();
        let desktop_opacity = desktop_visible.then_some(
            if nebbia_writing {
                0.90
            } else if rain_mode {
                0.72
            } else if self.theme_light {
                0.64
            } else {
                0.70
            },
        );
        // Keep the type composition inside the player instead of also tinting the
        // workspace. Leave the rest of the user's canvas and wallpaper intact.
        let kinetic = self.stage_backdrop_mode.is_stage_only();
        let stage_alpha = if kinetic {
            stage_phase
        } else {
            lyric_scene_opacity(stage_phase, has_wallpaper, desktop_opacity)
        };
        if !self.backdrop_suspended && (stage_alpha > 0.002 || play_card_lyrics > 0.002) {
            let song_id = self.stage_song_id();
            let art = self.displayed_art_light();
            let cover = self.active_play_cover();
            let composition = self
                .stage_flow
                .composition()
                .unwrap_or_else(|| crate::lyric_backdrop::Composition::from_seed(song_id));
            let in_card=stage_phase<0.5 && play_card_lyrics>0.002;
            let (ink_height,ink_bottom)=if in_card {
                let h=self.play_card_size().1;
                (h,(h*0.026).clamp(10.,20.))
            }else{
                (f32::from(window.viewport_size().height), self.hub_bottom_inset()+3.)
            };
            let ink_scale=crate::lyric_ink::writing_scale(ink_height,ink_bottom);
            let nebbia_lyrics = if nebbia_writing {
                self.lyric.as_ref().map(|l| crate::lyric_backdrop::Writing {
                    lyrics: l.lyrics.clone(),
                    time:self.lyric_time(),
                    mode:self.writing.glass,
                    scale:ink_scale,
                })
            } else {
                None
            };
            let card_size = (nebbia_writing && in_card)
                .then(|| self.play_card_size());
            if kinetic {
                self.stage_backdrop.light = crate::lyric_backdrop::atmosphere::Light::at(
                    self.lyric.as_ref().map(|stage| stage.lyrics.as_ref()),
                    self.lyric_time(), self.reduced_stage_motion(),
                );
            }
            let performance = self.scenes.performance(self.stage_backdrop_mode,
                self.stage_position().unwrap_or(0.), self.transport_duration(), self.reduced_stage_motion());
            self.stage_backdrop.configure_scene(
                performance,
                self.scenes.active(self.stage_backdrop_mode).cloned(),
                self.scenes.prefs.quality,
                self.stage_position().unwrap_or(0.),
                self.transport_duration(),
                self.reduced_stage_motion(),
            );
            #[cfg(windows)]
            if self.stage_backdrop_mode == crate::lyric_backdrop::StageBackdropMode::Relief {
                let show = (self.lyrics_view && stage_phase > 0.002) || play_card_lyrics > 0.002;
                let lyrics = self.lyric.as_ref().filter(|_| show).map(|l| &l.lyrics);
                self.stage_backdrop.relief.submit_scaled(
                    lyrics, self.stage_position().unwrap_or(0.), self.transport_duration(),
                    self.lyric_time(), self.writing.wall, self.reduced_stage_motion(), ink_scale,
                );
            }
            let stage_el = self.stage_backdrop.render_stage_element(
                self.stage_backdrop_mode,
                song_id,
                composition,
                art,
                cover.as_ref(),
                self.theme_light,
                if self.reduced_stage_motion() { 0.0 } else { self.flow_t },
                self.audio_envelope,
                self.reduced_stage_motion(),
                stage_phase,
                gpui::px(0.0),
                card_size,
                nebbia_lyrics,
                window,
            );
            if stage_alpha > 0.002 {
                root = root.child(
                    div().absolute().inset_0().opacity(stage_alpha).child(stage_el),
                );
            }
        } else {
            // The exit transition and the player-card preview have both
            // finished. Release the old stage and invalidate late frames.
            self.stage_backdrop.clear(window);
        }
        if stage_phase < 1.0 {
            // Apply the user's selected Canvas optical surface material over the
            // wallpaper / transparent desktop so the canvas itself shares Forma's
            // optical material system.
            let [c0, c1, _] = self.displayed_art_light();
            let canvas_cfg = self.surfaces.canvas(desktop_visible, self.reduced)
                .with_optics_intensity(0.70)
                .with_bloom_colors([c0, c1]);
            // The original image/video is already below us. Covering it
            // with the blurred glass feed would frost even the open gaps.
            let canvas_backdrop = None;
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(1.0 - stage_phase)
                    .when(canvas_cfg.tracks_pointer(), |d| d.on_mouse_move(
                        cx.listener(|_, _: &gpui::MouseMoveEvent, _, cx| cx.notify())))
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                forma_ui::paint_surface_material(
                                    window,
                                    bounds,
                                    0.0,
                                    canvas_cfg,
                                    palette,
                                    canvas_backdrop.as_ref(),
                                );
                            },
                        )
                        .size_full(),
                    ),
            );
        }
        let normal = div().id("home-workspace")
            .absolute().inset_0()
            .flex()
            .flex_col()
            .size_full()
            .when(self.content_top > 0.0, |root| {
                #[cfg(target_os = "windows")]
                let root = root.child(crate::window_chrome::titlebar(
                    window,
                    palette,
                    normal_desktop,
                    self.reduced,
                    self.navigation_trigger(cx),
                    self.workspace_switcher(cx),
                ));
                root
            })
            .opacity(1.0 - stage_phase);
        if stage_phase < 1.0 {
            let hub = self.render_hub(window, cx);
            root = root.child(normal
                .child(div().relative().w_full().flex_1().min_h_0().child(hub)));
        }
        if stage_phase > 0.0 || self.immersive.enabled {
            root = root.child(div().id("immersive-workspace").absolute().inset_0().opacity(stage_phase).occlude()
                .child(self.render_immersive_scene(window, cx)));
        }
        // The stage occludes the root hitbox. Observe motion at the window
        // without intercepting clicks or scrolls meant for the lyrics.
        {
            let motion = cx.listener(Self::dock_pointer_moved);
            root = root.child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Capture && bounds.contains(&event.position) {
                        motion(event, window, cx);
                    }
                });
            }).absolute().inset_0());
        }
        // Keep the shared transport above the queue scrim, below modal dialogs.
        root = root.child(self.render_control_center(window, cx));
        root = root.child(div().absolute().left_0().right_0()
            .bottom(gpui::px(crate::immersive::DOCK_BOTTOM))
            .child(self.render_floating_dock(cx)));
        if let Some(hint) = self.seek_hint() {
            root = root.child(hint);
        }
        if let Some(menu) = self.navigation_menu(cx) {
            root = root.child(menu);
        }
        let overlay_top = if self.immersive.stage_visible() { 0.0 } else { self.content_top };
        root = root
            .child(div().absolute().top(gpui::px(overlay_top)).bottom_0().left_0().right_0()
                .child(self.render_login(cx))
                .child(self.render_online_list(cx))
                .child(self.render_search(cx))
                .child(self.render_output_dialog(window, cx))
                .child(self.render_library_modals(window, cx)));
        if self.editor.visible() {
            root = root.child(self.render_editor(window, cx));
        }
        if self.toast.is_visible() {
            root = root.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(gpui::px(crate::immersive::LINE_CLEARANCE + 8.0))
                    .flex()
                    .justify_center()
                    .child(
                        Toast::new("global-toast".into(), self.toast.message())
                            .progress(self.toast.progress())
                            .accent(self.toast_accent)
                            .glass(true)
                            .into_element(palette, self.metrics()),
                    ),
            );
        }
        self.load_visible_artwork(cx);
        // New background work can be registered during this very render.
        if let Some(delay) = ambient_delay(
            window.is_visible(),
            self.last_render_animated,
            self.stage_backdrop.has_inflight_work(),
            clock_delay,
        ) {
            self.schedule_ambient_frame(Instant::now(), delay, cx);
        } else {
            self.ambient_wake = None;
        }
        root
    }
}

pub(crate) fn app_profile_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("APPDATA")
        .map(|appdata| PathBuf::from(appdata).join("forma-hifi"))
}

fn config_path() -> Option<PathBuf> {
    app_profile_dir().map(|dir| dir.join("library.txt"))
}

fn playlists_path() -> Option<PathBuf> {
    app_profile_dir().map(|dir| dir.join("playlists.json"))
}

pub fn saved_library_dirs() -> Vec<PathBuf> {
    let Some(path) = config_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

#[allow(dead_code)]
pub fn saved_library_dir() -> Option<PathBuf> {
    saved_library_dirs().into_iter().next()
}

struct Settings {
    ui_language: crate::i18n::Language,
    audio_output: forma_audio::OutputPreferences,
    device_profiles: device_profiles::DeviceProfiles,
    lyric_style: crate::lyrics_page::LyricStyle,
    lyric_fonts: crate::lyrics_page::StageFonts,
    stage_backdrop_mode: crate::lyric_backdrop::StageBackdropMode,
    show_translation: bool,
    show_romanization: bool,
    word_reveal: bool,
    writing: crate::lyric_ink::WritingPreferences,
    scenes: crate::scene_engine::Preferences,
    backdrop: Option<PathBuf>,
    desktop_backdrop: bool,
    auto_scene: bool,
    video_backdrop_save_resources: bool,
    desktop_lyrics_dark_ink: bool,
    desktop_lyrics_backing: bool,
    desktop_lyrics_topmost: bool,
    desktop_lyrics_two_line: bool,
    desktop_lyrics_font_scale: f32,
    desktop_lyrics_theme: crate::desktop_lyrics::DesktopLyricsTheme,
    light: bool,
    surfaces: SurfacePreferences,
    reduced: bool,
    dock_display: crate::immersive::DockDisplay,
    volume: f32,
    quality: netease::Quality,
    shuffle: bool,
    repeat: RepeatMode,
    dsp: forma_audio::DspConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device_profiles: Default::default(),
            audio_output: forma_audio::OutputPreferences {
                mode: if std::env::var("FORMA_EXCLUSIVE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
                    forma_audio::OutputMode::Exclusive
                } else { forma_audio::OutputMode::Shared },
                device_id: None,
                ..Default::default()
            },
            backdrop: None,
            desktop_backdrop: false,
            auto_scene: false,
            video_backdrop_save_resources: false,
            desktop_lyrics_dark_ink: false,
            desktop_lyrics_backing: false,
            desktop_lyrics_topmost: true,
            desktop_lyrics_two_line: true,
            desktop_lyrics_font_scale: 1.0,
            desktop_lyrics_theme: crate::desktop_lyrics::DesktopLyricsTheme::default(),
            lyric_style: crate::lyrics_page::LyricStyle::Monet,
            lyric_fonts: Default::default(),
            stage_backdrop_mode: crate::lyrics_page::LyricStyle::Monet.paired_backdrop(),
            show_translation: true,
            show_romanization: false,
            word_reveal: true,
            writing: Default::default(),
            scenes: Default::default(),
            ui_language: Default::default(),
            light: true,
            surfaces: SurfacePreferences::default(),
            reduced: false,
            dock_display: Default::default(),
            volume: 1.0,
            quality: netease::Quality::Lossless,
            shuffle: false,
            repeat: RepeatMode::Off,
            dsp: forma_audio::DspConfig::default(),
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    app_profile_dir().filter(|dir| dir.is_absolute()).map(|dir| dir.join("settings.txt"))
}

fn quality_name(q: netease::Quality) -> &'static str {
    use netease::Quality::*;
    match q {
        Standard => "standard",
        High => "high",
        Lossless => "lossless",
        Ultra => "ultra",
        Hires => "hires",
    }
}

fn parse_quality(v: &str) -> netease::Quality {
    use netease::Quality::*;
    match v {
        "standard" => Standard,
        "high" => High,
        "ultra" => Ultra,
        "hires" => Hires,
        _ => Lossless,
    }
}

fn finite_setting(value: &str, default: f32) -> f32 {
    value.trim().parse::<f32>().ok().filter(|n| n.is_finite()).unwrap_or(default)
}

#[cfg(test)]
fn parse_settings(text: &str) -> Settings {
    decode_settings(text).unwrap_or_default()
}

fn decode_settings(text: &str) -> Option<Settings> {
    let mut s = Settings::default();
    let mut recognized = false;
    let (mut wall,mut glass)=(None,None);
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut it = line.splitn(2, '=');
        let (Some(k), Some(v)) = (it.next(), it.next()) else {
            continue;
        };
        match k.trim() {
            "audio_device" => s.audio_output.device_id = (!v.is_empty()).then(|| v.into()),
            "audio_strict" => s.audio_output.strict_exclusive = v.trim() == "1",
            "audio_resample" => s.audio_output.app_resample = v.trim() == "sinc",
            "device_profiles_v1" => s.device_profiles = device_profiles::DeviceProfiles::decode(v),
            "audio_mode" => s.audio_output.mode = if v == "exclusive" {
                forma_audio::OutputMode::Exclusive
            } else { forma_audio::OutputMode::Shared },
            "backdrop" => {
                s.backdrop = match v {
                    "" | "none" | "builtin:steampunk" => None,
                    path => Some(PathBuf::from(path)),
                };
            }
            "desktop_backdrop" => s.desktop_backdrop = v.trim() == "1",
            "auto_scene" => s.auto_scene = v.trim() == "1",
            "video_backdrop_save_resources" => s.video_backdrop_save_resources = v.trim() == "1",
            "desktop_lyrics_dark_ink" => s.desktop_lyrics_dark_ink = v.trim() == "1",
            "desktop_lyrics_backing" => s.desktop_lyrics_backing = v.trim() == "1",
            "desktop_lyrics_topmost" => s.desktop_lyrics_topmost = v.trim() != "0",
            "desktop_lyrics_two_line" => s.desktop_lyrics_two_line = v.trim() != "0",
            "desktop_lyrics_font_scale" => {
                s.desktop_lyrics_font_scale = finite_setting(v, 1.0).clamp(0.7, 1.5);
            }
            "desktop_lyrics_theme" => {
                s.desktop_lyrics_theme = crate::desktop_lyrics::DesktopLyricsTheme::from_id(v.trim());
            }
            "lyric_style" => {
                s.lyric_style = crate::lyrics_page::LyricStyle::from_id(v.trim()).current_scene();
            }
            key if key.starts_with("lyric_font.") => s.lyric_fonts.read_setting(key, v.trim()),
            "stage_backdrop" => {
                s.stage_backdrop_mode = crate::lyric_backdrop::StageBackdropMode::from_id(v.trim());
            }
            "lyric_translation" => s.show_translation = v.trim() != "0",
            "lyric_romanization" => s.show_romanization = v.trim() == "1",
            "lyric_word_reveal" => s.word_reveal = v.trim() != "0",
            key if key.starts_with("scene.") => s.scenes.read(key, v.trim()),
            "lyric_ink.doom" => wall=crate::lyric_ink::Reveal::parse(v.trim()),
            "lyric_ink.nebbia" => glass=crate::lyric_ink::Reveal::parse(v.trim()),
            "ui_language" => s.ui_language = crate::i18n::Language::parse(v.trim()),
            "theme" => s.light = v.trim() != "dark",
            key if key == "material" || key.starts_with("material.") => {
                s.surfaces.read_setting(key, v.trim());
            }
            "dock_display" => s.dock_display = crate::immersive::DockDisplay::parse(v.trim()),
            "flow" => s.reduced = v.trim() == "off",
            "volume" => s.volume = finite_setting(v, 1.0).clamp(0.0, 1.0),
            "quality" => s.quality = parse_quality(v.trim()),
            "shuffle" => s.shuffle = v.trim() == "1",
            "repeat" => {
                s.repeat = match v.trim() {
                    "all" => RepeatMode::All,
                    "one" => RepeatMode::One,
                    _ => RepeatMode::Off,
                }
            }
            "dsp_peq_enabled" => s.dsp.peq_enabled = v.trim() == "1",
            "dsp_preamp" => s.dsp.preamp_db = finite_setting(v, 0.0).clamp(-24.0, 12.0),
            "dsp_preset" if !v.trim().is_empty() => s.dsp.peq_preset_name = v.trim().to_owned(),
            "dsp_bands" if !v.trim().is_empty() => {
                let bands = forma_audio::DspConfig::decode_bands(v.trim());
                if bands.iter().all(|b| (1.0..48_000.0).contains(&b.freq) && b.gain_db.is_finite() && b.q.is_finite()) {
                    s.dsp.bands = bands;
                }
            }
            "dsp_crossfeed" => s.dsp.crossfeed = forma_audio::CrossfeedMode::from_id(v.trim()),
            "dsp_rg" => s.dsp.replay_gain = forma_audio::ReplayGainMode::from_id(v.trim()),
            "dsp_rg_clip" => s.dsp.rg_prevent_clipping = v.trim() != "0",
            "dsp_dsd" => s.dsp.dsd_mode = forma_audio::DsdMode::from_id(v.trim()),
            _ => continue,
        }
        recognized = true;
    }
    // Before independent ink controls the reveal switch was global.
    s.writing.wall=wall.unwrap_or_else(||s.word_reveal.into());
    s.writing.glass=glass.unwrap_or_else(||s.word_reveal.into());
    s.audio_output.strict_exclusive = s.audio_output.requires_exclusive();
    // Keep saved stage backdrop synced 1-to-1 with the unified lyric scene
    // (preserving NebbiaCover when Nebbia is selected).
    if !(s.lyric_style == crate::lyrics_page::LyricStyle::Nebbia
        && s.stage_backdrop_mode == crate::lyric_backdrop::StageBackdropMode::NebbiaCover)
    {
        s.stage_backdrop_mode = s.lyric_style.paired_backdrop();
    }
    recognized.then_some(s)
}

impl AppState {
    pub(crate) fn save_settings(&self) {
        self.write_settings(false);
    }

    pub(crate) fn flush_settings(&self) {
        self.write_settings(true);
    }

    fn write_settings(&self, wait_for_write: bool) {
        if let Some(store) = &self.settings_store {
            let mut text = format!(
                "theme={}\nflow={}\nvolume={:.3}\nquality={}\nshuffle={}\nrepeat={}\nlyric_style={}\nstage_backdrop={}\nlyric_translation={}\nlyric_romanization={}\nlyric_word_reveal={}\nbackdrop={}\ndesktop_backdrop={}\nauto_scene={}\nvideo_backdrop_save_resources={}\ndesktop_lyrics_dark_ink={}\ndesktop_lyrics_backing={}\ndesktop_lyrics_topmost={}\ndesktop_lyrics_two_line={}\ndesktop_lyrics_font_scale={:.2}\ndesktop_lyrics_theme={}\naudio_mode={}\naudio_device={}\ndsp_peq_enabled={}\ndsp_preamp={:.2}\ndsp_preset={}\ndsp_bands={}\ndsp_crossfeed={}\ndsp_rg={}\ndsp_rg_clip={}\ndsp_dsd={}\n",
                if self.theme_light { "light" } else { "dark" },
                if self.reduced { "off" } else { "on" },
                self.snap.volume,
                quality_name(self.online_quality),
                if self.shuffle { "1" } else { "0" },
                match self.repeat {
                    RepeatMode::All => "all",
                    RepeatMode::One => "one",
                    RepeatMode::Off => "off",
                },
                self.track_visual.global_style().id(),
                self.track_visual.global_backdrop().id(),
                u8::from(self.show_translation),
                u8::from(self.show_romanization),
                u8::from(self.word_reveal),
                self.backdrop_path.as_deref().unwrap_or(std::path::Path::new("")).display(),
                u8::from(self.desktop_backdrop),
                u8::from(self.auto_scene.enabled),
                u8::from(self.video_backdrop_save_resources),
                u8::from(self.desktop_lyrics_dark_ink),
                u8::from(self.desktop_lyrics_backing),
                u8::from(self.desktop_lyrics_topmost),
                u8::from(self.desktop_lyrics_two_line),
                self.desktop_lyrics_font_scale.clamp(0.7, 1.5),
                self.desktop_lyrics_theme.id(),
                if self.audio_output.mode == forma_audio::OutputMode::Exclusive { "exclusive" } else { "shared" },
                self.audio_output.device_id.as_deref().unwrap_or_default(),
                u8::from(self.dsp.peq_enabled),
                self.dsp.preamp_db,
                self.dsp.peq_preset_name.replace(['\r', '\n'], " "),
                self.dsp.encode_bands(),
                self.dsp.crossfeed.id(),
                self.dsp.replay_gain.id(),
                u8::from(self.dsp.rg_prevent_clipping),
                self.dsp.dsd_mode.id(),
            );
            self.device_profiles.write_settings(&mut text);
            text.push_str(&format!("audio_strict={}\naudio_resample={}\n",
                u8::from(self.audio_output.requires_exclusive()),
                if self.audio_output.app_resample { "sinc" } else { "system" }));
            self.lyric_fonts.write_settings(&mut text);
            self.writing.write_settings(&mut text);
            self.scenes.prefs.write(&mut text);
            text.push_str(&format!("ui_language={}\n", crate::i18n::current().code()));
            self.surfaces.write_settings(&mut text);
            text.push_str(&format!("dock_display={}\n", self.dock_display.id()));
            store.write(text, wait_for_write);
        }
    }

    pub(crate) fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.shuffle = !self.shuffle;
        self.shuffle_played.clear();
        self.refresh_playback_successor();
        self.save_settings();
        cx.notify();
    }

    fn shuffle_key(&self, index: usize) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut key = DefaultHasher::new();
        if let Some(song) = self.online_queue.get(index) {
            ("online", &song.provider, &song.id).hash(&mut key);
        } else if let Some(track) = self.tracks.get(index) {
            let cue_ms = track.cue_start.map(|s| (s * 1000.0).round() as u64);
            ("local", &track.path, cue_ms).hash(&mut key);
        }
        key.finish()
    }

    fn remember_shuffled(&mut self, index: usize) {
        if self.shuffle {
            let key = self.shuffle_key(index);
            self.shuffle_played.insert(key);
        }
    }

    fn next_shuffled(&mut self, cur: usize, len: usize, wrap: bool) -> Option<usize> {
        if cur >= len { return None; }
        let current = self.shuffle_key(cur);
        self.shuffle_played.insert(current);
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |t| t.as_nanos() as u64);
        // Choose uniformly among remaining entries, even near the end of a pass.
        let mut pick = |played: &HashSet<u64>| {
            if !self.online_queue.is_empty() {
                // Draw without replacement. Only the candidates actually drawn
                // need a filesystem check when their provider was removed.
                let mut candidates: Vec<_> = (0..len).filter(|&i| {
                    let key = self.shuffle_key(i);
                    key != current && !played.contains(&key)
                }).collect();
                while !candidates.is_empty() {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let index = candidates.swap_remove((seed >> 32) as usize % candidates.len());
                    if self.can_start_online(&self.online_queue[index]) {
                        return Some(index);
                    }
                }
                return None;
            }
            let mut choice = None;
            let mut remaining = 0_u64;
            for i in 0..len {
                let key = self.shuffle_key(i);
                if key == current || played.contains(&key) { continue; }
                remaining += 1;
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                if (seed >> 32) % remaining == 0 { choice = Some(i); }
            }
            choice
        };
        if let Some(next) = pick(&self.shuffle_played) { return Some(next); }
        if !wrap { return None; }
        let next = pick(&HashSet::new()).unwrap_or(cur);
        self.shuffle_played.clear();
        Some(next)
    }

    fn next_automatic_index(&mut self, current: usize, len: usize) -> Option<usize> {
        if current >= len { return None; }
        if self.repeat == RepeatMode::One { return Some(current); }
        if self.shuffle {
            return self.next_shuffled(current, len, self.repeat == RepeatMode::All);
        }
        if !self.online_queue.is_empty() {
            return self.online_neighbor(current, 1, self.repeat == RepeatMode::All);
        }
        self.sequential_next_index(current, len)
    }

    fn sequential_next_index(&self, current: usize, len: usize) -> Option<usize> {
        if current >= len {
            None
        } else if current + 1 < len {
            Some(current + 1)
        } else {
            (self.repeat == RepeatMode::All).then_some(0)
        }
    }

    pub(crate) fn next_local_index(&self, cur: usize, delta: i64, wrap: bool) -> Option<usize> {
        let len = self.tracks.len();
        if len == 0 {
            return None;
        }
        let n = cur as i64 + delta;
        if n >= 0 && (n as usize) < len {
            Some(n as usize)
        } else if wrap || self.repeat == RepeatMode::All {
            Some(n.rem_euclid(len as i64) as usize)
        } else {
            None
        }
    }
}

fn last_session_path() -> Option<PathBuf> {
    app_profile_dir().map(|dir| dir.join("last-session.txt"))
}

fn absolute_session_path(path: &std::path::Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

struct OrderedStateWriter {
    latest: std::sync::atomic::AtomicU64,
    serial: std::sync::Mutex<()>,
}

impl OrderedStateWriter {
    const fn new() -> Self {
        Self { latest: std::sync::atomic::AtomicU64::new(0), serial: std::sync::Mutex::new(()) }
    }

    fn write(&'static self, path: PathBuf, text: String, wait_for_write: bool) {
        self.write_with(path, move || Some(text), wait_for_write);
    }

    fn write_with(&'static self, path: PathBuf, encode: impl FnOnce() -> Option<String> + Send + 'static, wait_for_write: bool) {
        use std::io::Write;
        use std::sync::atomic::Ordering;
        let generation = self.latest.fetch_add(1, Ordering::Release) + 1;
        let write = move || {
            let _guard = self.serial.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if self.latest.load(Ordering::Acquire) != generation { return; }
            let Some(text) = encode() else { return };
            let Some(directory) = path.parent() else { return; };
            if std::fs::create_dir_all(directory).is_ok()
                && let Ok(mut temporary) = tempfile::NamedTempFile::new_in(directory)
                && temporary.write_all(text.as_bytes()).is_ok() {
                let _ = temporary.persist(path);
            }
        };
        if wait_for_write { write(); } else { std::thread::spawn(write); }
    }
}

fn save_library_dirs(dirs: &[PathBuf]) {
    if let Some(path) = config_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let body = dirs
            .iter()
            .map(|d| d.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(path, body.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn transport_seek_preserves_the_exact_right_edge() {
        let end = 11_291_805_f64 / 44_100.;
        let edge = end as f32;
        assert!(f64::from(edge) < end);
        assert_eq!(super::AppState::seek_seconds(edge, end), end);
        assert_eq!(super::AppState::seek_seconds(edge + 1., end), end);
        let before = f32::from_bits(edge.to_bits() - 1);
        assert_eq!(super::AppState::seek_seconds(before, end), f64::from(before));
        assert_eq!(super::AppState::seek_seconds(5., 0.), 5.);
        assert_eq!(super::AppState::seek_seconds(-1., end), 0.);
    }

    #[test]
    fn desktop_caption_polarity_is_independent_of_colour_and_backing() {
        use crate::desktop_lyrics::DesktopLyricsTheme;
        let original = super::parse_settings("desktop_lyrics_theme=blue\n");
        assert!(!original.desktop_lyrics_dark_ink);
        let ink = super::parse_settings("desktop_lyrics_theme=gold\ndesktop_lyrics_dark_ink=1\ndesktop_lyrics_backing=0\n");
        assert_eq!(ink.desktop_lyrics_theme, DesktopLyricsTheme::WarmGold);
        assert!(ink.desktop_lyrics_dark_ink && !ink.desktop_lyrics_backing);
    }

    #[test]
    fn pen_old_settings_and_separate_surface_choices_survive_round_trips() {
        use super::parse_settings;
        use crate::lyric_ink::{Reveal,WritingPreferences};
        let old=parse_settings("lyric_word_reveal=0\n");
        assert_eq!(old.writing.wall,Reveal::Line);
        assert_eq!(old.writing.glass,Reveal::Line);
        for wall in Reveal::ALL {
            for glass in Reveal::ALL {
                let prefs=WritingPreferences{wall,glass};
                let mut text=String::new();
                prefs.write_settings(&mut text);
                text.push_str("lyric_word_reveal=0\n");
                let parsed=parse_settings(&text);
                assert_eq!(parsed.writing,prefs);
                assert!(!parsed.word_reveal);
            }
        }
        assert_eq!(parse_settings("lyric_ink.doom=bad\n").writing.wall,Reveal::Auto);
    }

    #[test]
    fn playback_session_decodes_legacy_local_and_round_trips_online() {
        use super::*;
        let LastSession::Local(path, position, None) = LastSession::parse("music/雨夜.flac\n12.250").unwrap() else {
            panic!("legacy session must be local");
        };
        assert_eq!(path, PathBuf::from("music/雨夜.flac"));
        assert_eq!(position, 12.25);
        let session = LastSession::Online(netease::OnlineSong {
            provider: "netease".into(), id: "1234".into(), title: "雾窗".into(), artist: "测试".into(),
            album: "测试专辑".into(), album_id: None, duration: 90.0, cover_url: None,
        }, 0.0);
        let LastSession::Online(song, _) = LastSession::parse(&session.encode().unwrap()).unwrap() else {
            panic!("online session must restore its provider and track");
        };
        assert_eq!((song.provider.as_str(), song.id.as_str(), song.title.as_str()), ("netease", "1234", "雾窗"));
        assert!(LastSession::parse("forma-online-v1\n{}").is_none());
    }

    #[gpui::test]
    fn restoring_online_session_selects_the_song_without_starting_audio(cx: &mut TestAppContext) {
        let state = cx.new(|cx| AppState::new(cx, testlib()));
        state.update(cx, |state, cx| {
            state.restore_online_session(netease::OnlineSong {
                provider: "netease".into(), id: "42".into(), title: "雾窗".into(), artist: "测试".into(),
                album: String::new(), album_id: None, duration: 90.0, cover_url: None,
            }, 0.0, cx);
            assert_eq!(state.now_online.as_ref().unwrap().title, "雾窗");
            assert_eq!(state.online_queue[state.online_queue_pos].id, "42");
            assert!(state.active_online_request.is_none());
            assert!(!state.engine.snapshot().playing);
        });
    }
    use super::*;
    use gpui::TestAppContext;

    fn testlib() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/hifi-testlib")
    }

    #[test]
    fn unit_tests_do_not_use_the_real_profile() {
        assert!(settings_path().is_none());
        assert!(last_session_path().is_none());
        assert!(config_path().is_none());
        assert!(playlists_path().is_none());
    }

    #[test]
    fn lyric_scene_fades_with_workspace_over_wallpaper_and_desktop() {
        for phase in [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5] {
            assert_eq!(lyric_scene_opacity(phase, true, None), phase);
            assert_eq!(lyric_scene_opacity(phase, false, Some(0.8)), phase * 0.8);
            assert_eq!(lyric_scene_opacity(phase, false, None), 1.0);
        }
    }

    #[test]
    fn a_resize_registered_during_render_drains_without_a_permanent_timer() {
        let slow = Some(Duration::from_millis(100));
        let quick = Some(Duration::from_millis(16));
        assert_eq!(ambient_delay(true, false, false, None), None);
        assert_eq!(ambient_delay(true, false, true, None), quick);
        assert_eq!(ambient_delay(true, false, true, slow), quick);
        assert_eq!(ambient_delay(true, false, false, slow), slow);
        assert_eq!(ambient_delay(false, false, true, slow), None);
        assert_eq!(ambient_delay(true, true, true, slow), None);
        assert_eq!(ambient_delay(true, false, true, Some(Duration::ZERO)), Some(Duration::ZERO));
    }

    #[test]
    fn transport_backs_off_only_after_a_quiet_period() {
        let at = Instant::now();
        assert_eq!(transport_interval(at, at + Duration::from_secs(1), false).as_millis(), 45);
        assert_eq!(transport_interval(at, at, false).as_millis(), 250);
        let idle = at + Duration::from_secs(2);
        assert_eq!(transport_interval(idle, at, true).as_millis(), 250);
        assert_eq!(transport_interval(idle, at, false).as_millis(), 750);
    }

    #[gpui::test]
    fn transport_request_interrupts_the_pending_timer(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
        app.update(cx, |s, _| {
            s.scan_rx = None;
            s.netease = None;
            s.lyrics_pending = false;
        });
        cx.run_until_parked();
        let count = app.read_with(cx, |s, _| s.transport_polls);
        app.update(cx, |s, cx| s.rescan_library(cx));
        cx.run_until_parked();
        assert!(app.read_with(cx, |s, _| s.transport_polls) > count);
    }

    #[gpui::test]
    fn workspace_switch_can_reverse_and_restore_without_animation(cx: &mut TestAppContext) {
        use hub::WorkspacePreset::*;
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            s.hub_tick(0.016, cx);
            s.set_workspace_preset(Studio, cx);
            for _ in 0..6 { s.hub_tick(0.016, cx); }
            assert!(s.hub_acoustic_mode);
            s.set_workspace_preset(Focus, cx);
            for _ in 0..4 { s.hub_tick(0.016, cx); }
            assert!(!s.hub_acoustic_mode);
            assert_eq!(s.workspace_layout.active, Focus);
            s.reduced = true;
            s.set_workspace_preset(Listening, cx);
            s.hub_tick(0.016, cx);
            assert_eq!(s.workspace_preset, Listening);
            assert_eq!(s.workspace_layout.active, Listening);
        });
    }

    #[gpui::test]
    fn album_handoff_reverses_and_returns_to_the_same_detail(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            s.hub_tick(0.016, cx);
            s.hub_album = Some(2);
            s.hub_card_focus = Some(1);
            s.hub_page_target = Some(1);
            s.hub_page_open = true;
            s.page_mix.jump_to(1.0);
            s.pl_mix.jump_to(1.0);
            s.goto_play_room(cx);
            for _ in 0..5 { s.hub_tick(0.016, cx); }
            assert!(s.navigate_back(cx));
            for _ in 0..100 { s.hub_tick(0.016, cx); }
            assert_eq!(s.hub_album, Some(2));
            s.goto_play_room(cx);
            for _ in 0..100 { s.hub_tick(0.016, cx); }
            assert_eq!(s.hub_page_target, Some(2));
            assert!(s.play_return.is_some());
            assert!(s.navigate_back(cx));
            for _ in 0..100 { s.hub_tick(0.016, cx); }
            assert_eq!(s.hub_album, Some(2));
            assert_eq!(s.hub_page_target, Some(1));
            assert!(s.hub_play_handoff.is_none());
            assert!(s.play_return.is_none());
            assert_eq!(s.pl_mix.value(), 1.0);
        });
    }

    #[gpui::test]
    fn transport_keeps_focus_during_immersive_fade(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |state, _| {
            let transport = state.immersive.dock_focus().clone();
            state.immersive.enabled = true;
            assert_eq!(&transport, state.immersive.dock_focus());
        });
    }

    #[cfg(windows)]
    #[gpui::test]
    fn desktop_transparency_is_scoped_to_playback(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |state, _| {
            state.desktop_backdrop = false;
            assert!(!state.hub_playback_exposes_desktop());
            assert!(!state.playback_exposes_desktop());
            state.desktop_backdrop = true;
            assert!(state.hub_playback_exposes_desktop());
            assert!(state.playback_exposes_desktop());
            state.immersive.enabled = true;
            assert!(state.playback_exposes_desktop());
            state.desktop_backdrop = false;
            assert!(!state.playback_exposes_desktop());
        });
    }

    #[gpui::test]
    fn play_index_updates_engine_and_selection(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("02 - 林岸 - 慢速城.wav");
        // Write a tiny valid 44.1 kHz 16-bit stereo 0.25s silent WAV fixture.
        let frames: u32 = 11_025;
        let data_bytes: u32 = frames * 4;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&44_100u32.to_le_bytes());
        wav.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.resize(44 + data_bytes as usize, 0);
        std::fs::write(&wav_path, &wav).unwrap();

        let app = cx.new(|cx| AppState::new(cx, dir.path().to_path_buf()));
        app.update(cx, |s, cx| {
            s.tracks = forma_library::scan(dir.path());
            let i = s
                .tracks
                .iter()
                .position(|t| t.path.ends_with("02 - 林岸 - 慢速城.wav"))
                .unwrap();
            s.play_index(i, cx);
        });
        let mut snap = app.update(cx, |s, _| s.engine.snapshot());
        for _ in 0..100 {
            if snap.playing && snap.track.ends_with("02 - 林岸 - 慢速城.wav") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            snap = app.update(cx, |s, _| s.engine.snapshot());
        }
        assert!(snap.playing);
        assert!(snap.track.ends_with("02 - 林岸 - 慢速城.wav"));
        assert!(app.update(cx, |s, _| s.selected == Some(0)));
    }

    #[cfg(windows)]
    #[gpui::test]
    fn transport_reconciles_hidden_frames_toggles_and_media_keys(cx: &mut TestAppContext) {
        use crate::media_controls::MediaCommand;
        let dir = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new_silent_review(cx, dir.path().into()));
        app.update(cx, |s, cx| {
            s.scan_rx = None;
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/forma-audio/tests/fixtures/flac24.flac");
            s.tracks = vec![forma_library::read_catalog_track(&path).unwrap()];
            s.play_index_in(0, false, cx);
            let source = s.engine.current_source();
            // No intervening draws. A hidden window may still show the previous EOF.
            s.snap.playing = false;
            s.snap.ended = true;
            s.toggle_play_in(false, cx);
            assert!(!s.engine.requested_playing());
            for _ in 0..2 {
                s.apply_system_media_command(MediaCommand::Play, cx);
                assert!(s.engine.requested_playing());
            }
            s.toggle_play_in(false, cx);
            assert!(!s.engine.requested_playing());
            s.snap.playing = true;
            s.toggle_play_in(false, cx);
            assert!(s.engine.requested_playing());
            for _ in 0..2 {
                s.apply_system_media_command(MediaCommand::Pause, cx);
                assert!(!s.engine.requested_playing());
            }
            assert_eq!(s.engine.current_source(), source);
            assert_eq!(s.selected, Some(0));
        });
    }

    #[gpui::test]
    fn queue_next_precedes_existing_entries_and_tail_preserves_their_order(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            for (start, place) in [
                (6., QueuePlacement::Tail), (12., QueuePlacement::Tail),
                (42., QueuePlacement::Next), (58., QueuePlacement::Tail),
            ] {
                s.queue_track(QueueTrack::Local("a.flac".into(), Some(start)), place, cx);
            }
            let order = |s: &AppState| s.manual_queue.iter().map(|e| match e.track {
                QueueTrack::Local(_, Some(at)) => at,
                _ => panic!("lost cue identity"),
            }).collect::<Vec<_>>();
            assert_eq!(order(s), vec![42., 6., 12., 58.]);
            let id = s.manual_queue[0].id;
            s.edit_queue(id, None, cx);
            assert_eq!(order(s), vec![6., 12., 58.]);
        });
    }

    #[gpui::test]
    fn cue_successor_follows_the_section_and_its_own_gain(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            s.engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/forma-audio/tests/fixtures/flac24.flac");
            let first = forma_library::read_catalog_track(&source).unwrap();
            s.tracks = vec![first.clone(), first];
            s.selected = Some(0);
            s.shuffle = false;
            s.repeat = RepeatMode::Off;
            s.tracks[0].cue_start = Some(0.123);
            s.tracks[0].cue_end = Some(0.383);
            s.tracks[1].cue_start = Some(0.383);
            s.tracks[1].cue_end = Some(0.883);
            s.tracks[1].rg_track_gain = Some(-6.);
            s.dsp.replay_gain = forma_audio::ReplayGainMode::Track;
            s.engine.command(Command::SetDsp(s.dsp.clone()));
            s.start_local_output(0);
            let start = Instant::now();
            let playback = loop {
                let snap = s.engine.snapshot();
                if snap.gapless_origin.is_some() || snap.ended { break snap; }
                assert!(start.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(3));
            };
            assert_eq!(playback.gapless_origin, Some(s.playback_generation));
            assert!((playback.duration - 0.5).abs() < 1e-6);
            assert!(playback.dsp_summary.contains("-6.0 dB"));
            s.sync_gapless_track(&playback, cx);
            assert_eq!(s.selected, Some(1));
        });
    }

    #[gpui::test]
    fn gapless_and_volume_helpers_behave_cleanly(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            s.selected = Some(0);
            s.shuffle = false;
            s.repeat = RepeatMode::One;
            assert_eq!(s.next_gapless_local_index(), Some(0));
            s.shuffle = true;
            assert_eq!(s.next_gapless_local_index(), None);

            s.snap.volume = 0.5;
            s.adjust_volume(0.25, cx);
            assert!((s.snap.volume - 0.75).abs() < 1e-5);
            s.toggle_mute(cx);
            assert_eq!(s.snap.volume, 0.0);
            s.toggle_mute(cx);
            assert!((s.snap.volume - 0.75).abs() < 1e-5);
        });
    }

    #[gpui::test]
    fn cue_find_and_dsp_eq_helpers_work(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            let mk_cue = |title: &str, start: f64| forma_library::Track {
                path: PathBuf::from("D:/Music/Album.flac"),
                title: title.into(),
                artist: "Artist".into(),
                album: "Album".into(),
                online_album_id: None,
                album_artist: None,
                published: None,
                track_no: 1,
                disc_no: 1,
                genre: None,
                cue_start: Some(start),
                cue_end: None,
                rg_track_gain: None,
                rg_track_peak: None,
                rg_album_gain: None,
                rg_album_peak: None,
                dr: None,
                duration: 180.0,
                spec: forma_audio::AudioSpec {
                    sample_rate: 44_100,
                    channels: 2,
                    bit_depth: 16,
                    codec: "FLAC".into(),
                },
                lossless: true,
                cover: None,
            };
            s.tracks = vec![mk_cue("Track 01", 0.0), mk_cue("Track 02", 180.0)];
            assert_eq!(s.find_local_track(std::path::Path::new("D:/Music/Album.flac"), Some(180.0)), Some(1));
            assert_eq!(s.find_local_track(std::path::Path::new("D:/Music/Album.flac"), Some(0.0)), Some(0));

            let path = std::path::Path::new("D:/Music/Album.flac");
            let resolve = |cue, pos| playback::resolve_local_resume(&s.tracks, path, cue, pos, || false);
            assert_eq!(resolve(Some(180.0), 7.25), Some((1, 7.25)));
            assert_eq!(resolve(Some(90.0), 7.25), None);
            assert_eq!(resolve(None, 187.25), Some((1, 7.25)));
            assert_eq!(resolve(None, 180.0), Some((1, 0.0)));
            assert_eq!(resolve(None, 179.75), Some((0, 179.75)));
            assert_eq!(s.find_local_track(path, Some(90.0)), None);
            s.selected = Some(1);
            let mut snap = s.engine.snapshot();
            snap.track = path.to_path_buf();
            snap.position = 7.25;
            snap.first_output_at = Some(Instant::now());
            assert!(matches!(s.playback_checkpoint(&snap), Some(LastSession::Local(_, 7.25, Some(180.0)))));
            s.record_output(&snap, cx);
            let id = s.history_head().unwrap();
            s.selected = Some(0);
            s.replay_history(id, cx);
            assert_eq!(s.selected, Some(1));

            s.set_eq_band_gain(5, 5.26, cx);
            assert!(s.dsp.peq_enabled);
            assert_eq!(s.dsp.peq_preset_name, "自定义");
            assert!((s.dsp.bands[5].gain_db - 5.5).abs() < 1e-4);

            s.apply_auto_preamp(cx);
            assert!(s.dsp.preamp_db <= -5.5);

            s.reset_eq_bands(cx);
            assert_eq!(s.dsp.preamp_db, 0.0);
            assert_eq!(s.dsp.peq_preset_name, "直通");
            assert!(s.dsp.bands.iter().all(|b| b.gain_db == 0.0));
        });
    }

    #[gpui::test]
    fn eq_visual_morph_play_breath_and_toast_settle_cleanly(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            // Manual band drag snaps display gain immediately for 1:1 tracking
            s.set_eq_band_gain(5, 4.0, cx);
            assert!((s.eq_visual_gains[5].value() - 4.0).abs() < 1e-4);

            // Switching preset triggers fluid spring morph rather than hard-jumping
            s.set_dsp(forma_audio::DspConfig::preset_harman(), cx);
            assert!(!s.eq_visual_gains[0].is_settled());
            for _ in 0..120 {
                for mv in &mut s.eq_visual_gains {
                    mv.step(1.0 / 60.0);
                }
                s.eq_visual_preamp.step(1.0 / 60.0);
            }
            assert!(s.eq_visual_gains.iter().all(|mv| mv.is_settled()));
            assert!(s.eq_visual_preamp.is_settled());

            // Play breath & toast converge to rest (zero idle wakeups)
            s.play_breath.retarget(1.0);
            s.show_toast("测试提示", 0x2fb36d, cx);
            assert!(s.toast.is_holding());
            s.toast.tick(1.0 / 60.0);
            assert!(s.toast.is_visible());
            for _ in 0..300 {
                s.play_breath.step(1.0 / 60.0);
                s.toast.tick(1.0 / 60.0);
            }
            assert!(s.play_breath.is_settled());
            assert!(!s.toast.is_visible());
            assert!(!s.toast.tick(1.0 / 60.0));

            // Reduced motion snaps immediately
            s.reduced = true;
            s.palette_motion.set_reduced(true);
            s.palette_motion.retarget([0x123456, 0x654321, 0xabcdef]);
            assert!(s.palette_motion.is_settled());
        });
    }

    #[gpui::test]
    fn library_management_multi_folder_playlists_and_tag_sync(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            // Multi-folder invariant: dedupe + keep at least one primary folder
            let primary = s.library_dir.clone();
            let extra = primary.join("extra_hi_res");
            s.add_library_dir(extra.clone(), cx);
            assert_eq!(s.library_dirs.len(), 2);
            s.add_library_dir(extra.clone(), cx);
            assert_eq!(s.library_dirs.len(), 2);
            s.remove_library_dir(1, cx);
            assert_eq!(s.library_dirs.len(), 1);
            s.remove_library_dir(0, cx);
            assert_eq!(s.library_dirs.len(), 1);

            // Synthetic local tracks for playlists, favorites & in-memory tag sync
            let mk = |name: &str, title: &str| forma_library::Track {
                path: PathBuf::from(format!("D:/Music/{name}.flac")),
                title: title.into(),
                artist: "Artist A".into(),
                album: "Album One".into(),
                online_album_id: None,
                album_artist: None,
                published: None,
                track_no: 1,
                disc_no: 1,
                genre: None,
                cue_start: None,
                cue_end: None,
                rg_track_gain: None,
                rg_track_peak: None,
                rg_album_gain: None,
                rg_album_peak: None,
                dr: None,
                duration: 200.0,
                spec: forma_audio::AudioSpec {
                    sample_rate: 96_000,
                    channels: 2,
                    bit_depth: 24,
                    codec: "FLAC".into(),
                },
                lossless: true,
                cover: None,
            };
            s.tracks = vec![mk("01", "First Song"), mk("02", "Second Song")];
            s.rebuild_local_shelves();

            // Favorites + dock like works on local tracks
            s.selected = Some(0);
            s.toggle_like_current(cx);
            assert!(s.is_local_track_favorite(0));
            assert_eq!(s.resolved_favorite_indices(), vec![0]);
            s.toggle_like_current(cx);
            assert!(!s.is_local_track_favorite(0));

            // Local playlists CRUD & reorder
            let pl_id = s.create_local_playlist("试音精选".into(), cx).unwrap();
            s.add_track_to_playlist(&pl_id, 0, cx);
            s.add_track_to_playlist(&pl_id, 1, cx);
            assert_eq!(s.resolved_playlist_indices(&pl_id), vec![0, 1]);
            s.move_playlist_track(&pl_id, 1, 0, cx);
            assert_eq!(s.resolved_playlist_indices(&pl_id), vec![1, 0]);
            s.rename_local_playlist(&pl_id, "深夜试音".into(), cx);
            assert_eq!(
                s.playlist_store
                    .playlists
                    .iter()
                    .find(|p| p.id == pl_id)
                    .unwrap()
                    .name,
                "深夜试音"
            );
            s.remove_track_from_playlist_at(&pl_id, 0, cx);
            assert_eq!(s.resolved_playlist_indices(&pl_id), vec![0]);
            s.delete_local_playlist(&pl_id, cx);
            assert!(!s.playlist_store.playlists.iter().any(|p| p.id == pl_id));

            // In-memory tag patch updates tracks & album shelves immediately
            s.apply_tag_patch_in_memory(
                &[0, 1],
                &forma_library::TrackTagPatch {
                    album: Some("Remastered Album".into()),
                    genre: Some("Jazz".into()),
                    ..Default::default()
                },
            );
            assert_eq!(s.tracks[0].album, "Remastered Album");
            assert_eq!(s.tracks[1].genre.as_deref(), Some("Jazz"));
            assert_eq!(s.album_shelf[0].title, "Remastered Album");

            // In-app delete confirmation protects CUE slices and pruning keeps
            // selected index, manual queue, favorites, playlists, and search clean.
            let mut cue_track = mk("03", "Cue Slice");
            cue_track.cue_start = Some(12.0);
            s.tracks.push(cue_track);
            s.rebuild_local_shelves();
            s.request_delete_tracks(vec![2], "删除 CUE", cx);
            assert!(s.library_mgr.delete_confirm.as_ref().is_some_and(|c| c.has_cue));
            s.library_mgr.delete_confirm = None;

            s.selected = Some(1);
            s.toggle_local_favorite(0, cx);
            let pl2 = s.create_local_playlist("待删同步".into(), cx).unwrap();
            s.add_track_to_playlist(&pl2, 0, cx);
            s.add_track_to_playlist(&pl2, 1, cx);
            s.manual_queue.push_back(QueuedTrack {
                id: 99,
                track: QueueTrack::Local(s.tracks[0].path.clone(), None),
            });
            s.manual_queue.push_back(QueuedTrack {
                id: 100,
                track: QueueTrack::Local(s.tracks[1].path.clone(), None),
            });
            s.search_local = vec![0, 1];
            let first_path = s.tracks[0].path.clone();
            s.prune_deleted_local_tracks(&[first_path], cx);
            assert_eq!(s.tracks.len(), 2);
            assert_eq!(s.selected, Some(0));
            assert_eq!(s.tracks[0].title, "Second Song");
            assert!(s.resolved_favorite_indices().is_empty());
            assert_eq!(s.resolved_playlist_indices(&pl2), vec![0]);
            assert_eq!(s.manual_queue.len(), 1);
            assert!(s.search_local.is_empty());
        });
    }
}

//! App state: engine handle, library, hub camera/expansion, theme.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use folia_core::OnlineId;
use forma_audio::{Command, Engine, Snapshot};
use forma_library::CatalogIndex;
use forma_ui::{
    AetherPreset, ControlMetrics, ControlPalette, FocusBank, MorphLayout, MotionPreset,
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
use crate::lyric_sources::{LyricQuery, LyricSources, SavedLyrics, TrackKey};
use crate::visual::PeakHold;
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
pub enum SearchScope { All, Local, Online }

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchSelection {
    Local(usize),
    Online(usize),
}

#[derive(Clone)]
pub(crate) enum QueueTrack {
    Local(PathBuf, Option<f64>),
    Online(netease::OnlineSong),
}

pub(crate) struct QueuedTrack {
    pub id: u64,
    pub track: QueueTrack,
}

pub const NEUTRAL_ART_LIGHT: [u32; 3] = [0x737373, 0x929292, 0xc4c4c4];

struct SearchEntry {
    text: String,
    title_end: usize,
}

struct LocalSearchJob {
    cancelled: Arc<AtomicBool>,
    _task: gpui::Task<()>,
}

impl Drop for LocalSearchJob {
    fn drop(&mut self) {
        self.cancelled.store(true, AtomicOrdering::Relaxed);
    }
}

fn search_library(entries: &[SearchEntry], query: &str, cancelled: &AtomicBool) -> Vec<usize> {
    const LIMIT: usize = 48;
    let terms: Vec<_> = query.split_whitespace().collect();
    let mut ranks: [Vec<usize>; 4] = std::array::from_fn(|_| Vec::new());
    for (index, entry) in entries.iter().enumerate() {
        if index % 128 == 0 && cancelled.load(AtomicOrdering::Relaxed) {
            return Vec::new();
        }
        if !terms.iter().all(|term| entry.text.contains(term)) {
            continue;
        }
        let title = &entry.text[..entry.title_end];
        let rank = if title == query { 0 } else if title.starts_with(query) { 1 }
            else if title.contains(query) { 2 } else { 3 };
        if ranks[rank].len() < LIMIT {
            ranks[rank].push(index);
        }
        if ranks[0].len() == LIMIT {
            break;
        }
    }
    ranks.into_iter().flatten().take(LIMIT).collect()
}

pub(crate) struct LibraryCatalog {
    tracks: Vec<forma_library::Track>,
    albums: Vec<hub::AlbumGroup>,
    artists: Vec<hub::ArtistGroup>,
    folders: Vec<hub::FolderGroup>,
    search: Arc<[SearchEntry]>,
}

pub(crate) enum LibraryScan {
    Resume(forma_library::Track, f64),
    Complete(LibraryCatalog, Option<(usize, f64)>),
}

impl LibraryCatalog {
    fn new(tracks: Vec<forma_library::Track>) -> Self {
        let albums = hub::album_groups(&tracks);
        let artists = hub::artist_groups(&tracks);
        let folders = hub::folder_groups(&tracks);
        let search = tracks.iter().map(|track| {
            let mut text = track.title.to_lowercase();
            let title_end = text.len();
            text.push(' ');
            text.push_str(&track.artist.to_lowercase());
            text.push(' ');
            text.push_str(&track.album.to_lowercase());
            SearchEntry { text, title_end }
        }).collect();
        Self { tracks, albums, artists, folders, search }
    }
}

struct ScanRequest {
    generation: u64,
    dir: PathBuf,
    startup: bool,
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
            let index_path = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
                .map(|dir| dir.join("forma-hifi").join("library-index.json"));
            while let Ok(mut request) = work.recv() {
                for newer in work.try_iter() { request = newer; }
                let ScanRequest { generation, dir, startup, results } = request;
                let cancelled = || active.load(Ordering::Acquire) != generation;
                if cancelled() { continue; }
                let session = startup.then(load_last_session).flatten()
                    .map(|(path, pos)| (absolute_session_path(&path), pos));
                if let Some((path, position)) = &session
                    && let Some(track) = resume_catalog_track(&dir, path)
                    && (cancelled() || results.send(LibraryScan::Resume(track, *position)).is_err()) {
                    continue;
                }
                let previous = index_path.as_deref().and_then(load_library_index);
                let Some((tracks, replacement)) = CatalogIndex::scan(&dir, previous, cancelled) else { continue; };
                let restore = session.and_then(|(path, pos)| {
                    session_track_index(&tracks, &path, cancelled).map(|index| (index, pos))
                });
                if cancelled() {
                    continue;
                }
                let catalog = LibraryCatalog::new(tracks);
                if !cancelled() && results.send(LibraryScan::Complete(catalog, restore)).is_ok()
                    && let (Some(path), Some(index)) = (&index_path, replacement) {
                    // Publish the UI result before serializing the cache.
                    save_library_index(path, &index, cancelled);
                }
            }
        });
        Self { requests, latest }
    }

    fn scan(&self, dir: PathBuf, startup: bool) -> mpsc::Receiver<LibraryScan> {
        let generation = self.latest.fetch_add(1, std::sync::atomic::Ordering::Release) + 1;
        let (results, received) = mpsc::channel();
        let _ = self.requests.send(ScanRequest { generation, dir, startup, results });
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
    forma_library::read_catalog_track(path)
}

fn session_track_index(tracks: &[forma_library::Track], path: &std::path::Path, cancelled: impl Fn() -> bool) -> Option<usize> {
    tracks.iter().position(|track| track.path == path)
        .or_else(|| {
            let target = path.canonicalize().ok()?;
            tracks.iter().take_while(|_| !cancelled())
                .position(|track| track.path.canonicalize().is_ok_and(|path| path == target))
        })
        .or_else(|| {
            let name = path.file_name()?;
            let mut matches = tracks.iter().enumerate().filter(|(_, track)| track.path.file_name() == Some(name));
            let (index, _) = matches.next()?;
            matches.next().is_none().then_some(index)
        })
}

pub struct AppState {
    timing: Option<crate::timing::Timing>,
    pub engine: Engine,
    #[cfg(target_os = "windows")]
    pub(crate) media_controls: Option<crate::media_controls::MediaControls>,
    pub tracks: Vec<forma_library::Track>,
    pub album_shelf: Arc<Vec<hub::AlbumGroup>>,
    pub(crate) artist_shelf: Arc<Vec<hub::ArtistGroup>>,
    pub(crate) folder_shelf: Arc<Vec<hub::FolderGroup>>,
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
    pub backdrop_error: Option<String>,
    pub desktop_backdrop: bool,
    pub video_backdrop_save_resources: bool,
    desktop_backdrop_applied: bool,
    #[cfg(target_os = "windows")]
    caption_appearance: Option<bool>,
    backdrop_generation: u64,
    #[cfg(target_os = "windows")]
    backdrop_video_task: Option<gpui::Task<()>>,
    #[cfg(target_os = "windows")]
    pending_video_backdrop: Option<PathBuf>,
    #[cfg(target_os = "windows")]
    backdrop_viewport: Option<tokio::sync::watch::Sender<Option<crate::video_backdrop::Viewport>>>,
    pub material: AetherPreset,
    pub reduced: bool,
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
    pub prev_cover: Option<Arc<RenderImage>>,
    active_cover_ref: Option<Arc<RenderImage>>,
    cover_key: u64,
    pub cover_mix: MotionValue,
    pub toast: ToastState,
    pub toast_accent: u32,
    pub like_pop_gen: u64,
    pub collection_reveal: MotionValue,
    pub last: Instant,
    frame_cadence: f32,
    last_render_animated: bool,
    ambient_wake: Option<(Instant, gpui::Task<()>)>,
    pub library_dir: PathBuf,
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
    /// Playlist (index into online_home.lists) opened deeper inside the
    /// collection card.
    pub hub_playlist: Option<usize>,
    pub hub_album: Option<usize>,
    pub hub_detail_closing: bool,
    pub recommendation_leave: Option<(String, Vec<netease::OnlineSong>)>,
    pub recommendation_mix: MotionValue,
    pub hub_card_path: Option<hub::CardPath>,
    pub album_tracks_scroll: gpui::UniformListScrollHandle,
    pub recommendation_tracks_scroll: gpui::UniformListScrollHandle,
    pub album_wheel_close: Option<Instant>,
    pub content_wheel_scroll: Option<Instant>,
    pub hub_queue_scroll: gpui::UniformListScrollHandle,
    pub hub_recommendations_scroll: gpui::ScrollHandle,
    pub hub_shelf_scroll: gpui::ScrollHandle,
    pub hub_compact_shelf_scroll: gpui::ScrollHandle,
    pub hub_settings_scroll: gpui::ScrollHandle,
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

    // NetEase online wall + playback (worker thread + folia-omni).
    pub online_home: Option<OnlineHome>,
    pub online_songs: Vec<netease::OnlineSong>,
    pub online_title: String,
    pub online_open: bool,
    pub online_covers: HashMap<String, Arc<RenderImage>>,
    pub online_status: String,
    pub online_scroll: ScrollModel,
    pub online_sel: Option<usize>,
    pub online_queue: Vec<netease::OnlineSong>,
    pub online_queue_pos: usize,
    pub(crate) manual_queue: VecDeque<QueuedTrack>,
    next_queue_id: u64,
    pub advance_guard: bool,
    pub pending_online: Option<netease::OnlineSong>,
    pub(crate) online_buffering: bool,
    online_wait_started: Option<Instant>,
    pub(crate) playback_generation: u64,
    active_online_request: Option<u64>,
    online_prefetch: Option<tokio::sync::watch::Sender<Option<OnlineId>>>,
    pub online_play_error: Option<String>,
    pub lyrics_pending: bool,
    pub(crate) lyric_sources: LyricSources,
    pub(crate) desktop_lyrics: Option<WindowHandle<DesktopLyrics>>,
    pub(crate) desktop_lyrics_error: bool,
    pub(crate) desktop_lyrics_backing: bool,
    pub(crate) desktop_lyrics_locked: bool,
    pub(crate) desktop_lyrics_topmost: bool,
    pub(crate) desktop_lyrics_two_line: bool,
    pub(crate) desktop_lyrics_font_scale: f32,
    pub(crate) desktop_lyrics_theme: crate::desktop_lyrics::DesktopLyricsTheme,
    pub show_translation: bool,
    pub show_romanization: bool,
    pub word_reveal: bool,
    pub login_mix: MotionValue,
    pub settings_open: bool,
    pub dialog_focus_pending: bool,
    last_save: Instant,
    last_local_checkpoint: Option<(PathBuf, f64)>,
    pub lyric_browse: Option<(f32, Instant)>,
    pub lyric_scroll_spring: MotionValue,
    pub audio_energy: (f32, f32),
    pub(crate) audio_envelope: crate::lyric_backdrop::AudioEnvelope,
    pub lyric_style: crate::lyrics_page::LyricStyle,
    pub(crate) stage_backdrop_mode: crate::lyric_backdrop::StageBackdropMode,
    pub(crate) stage_backdrop: crate::lyric_backdrop::StageBackdropCache,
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
    pub result_query: String,
    search_update_pending: bool,
    pub search_focus_pending: bool,
    pub hub_focus_pending: bool,
    search_return_focus: Option<FocusHandle>,
    pub album_downloading: bool,
    pub album_download_status: String,
    pub search_online: Vec<netease::OnlineSong>,
    pub search_local: Vec<usize>,
    pub search_scope: SearchScope,
    pub(crate) search_selected: Option<SearchSelection>,
    pub(crate) search_keyboard_scroll: bool,
    pub search_scroll: gpui::ScrollHandle,
    pub search_loading: bool,
    pub search_error: Option<String>,
    pub(crate) search_generation: u64,
    search_debounce: Option<gpui::Task<()>>,
    search_index: Arc<[SearchEntry]>,
    local_search: Option<LocalSearchJob>,
    pub now_online: Option<NowPlaying>,
    pub liked_online_ids: HashSet<String>,
    pub muted_volume: Option<f32>,
    /// Requested online audio level and the level actually served.
    pub online_quality: netease::Quality,
    pub now_quality: String,
    pub shuffle: bool,
    shuffle_played: HashSet<usize>,
    pub repeat: RepeatMode,
    pub last_settings: Instant,

    // NetEase QR sign-in (worker thread + folia-omni).
    pub netease: Option<netease::Worker>,
    pub login_open: bool,
    pub login_qr: Option<Arc<RenderImage>>,
    pub login_status: String,
    pub login_confirmed: bool,
    pub login_poll: f32,

    pub audio_output: forma_audio::OutputPreferences,
    pub output_devices: Vec<forma_audio::OutputDevice>,
    pub output_list_loading: bool,
    pub output_list_error: Option<String>,

    // Output details dialog.
    pub overlay: Entity<OverlayState>,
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
        #[cfg(windows)]
        let engine = Engine::spawn(|| Box::new(forma_audio::wasapi_sink::WasapiSink::new()));
        #[cfg(not(windows))]
        let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));

        let netease = Some(netease::spawn(library_dir.join(".forma-online")));
        let cfg = load_settings();
        engine.command(Command::Volume(cfg.volume));
        engine.configure_output(cfg.audio_output.clone());

        let library_scanner = LibraryScanner::new();
        let scan_rx = library_scanner.scan(library_dir.clone(), true);

        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            let mut last_playing = false;
            let mut last_track = PathBuf::new();
            let mut last_position = 0.0_f64;
            loop {
                cx.background_executor().timer(Duration::from_millis(45)).await;
                let now = Instant::now();
                let elapsed = now.duration_since(last).as_secs_f32();
                last = now;
                if this.update(cx, |state, cx| {
                    state.pump_netease(elapsed, cx);
                    let playback = state.engine.snapshot();
                    state.update_online_stream(&playback, cx);
                    state.sync_gapless_track(&playback, cx);
                    if let Some(at) = playback.first_output_at
                        && state.snapshot_matches_track(&playback)
                        && let Some(timing) = &mut state.timing {
                        timing.output_started(at);
                    }
                    if playback.playing && state.last_save.elapsed() >= Duration::from_secs(5) {
                        state.checkpoint_local(&playback);
                    }
                    state.advance_playback(&playback, cx);
                    #[cfg(target_os = "windows")]
                    state.sync_system_media(&playback, cx);
                    if state.scan_rx.is_some() || last_playing != playback.playing || last_track != playback.track
                        || (!playback.playing && (last_position - playback.position).abs() > 0.001) {
                        cx.notify();
                    }
                    last_playing = playback.playing;
                    last_track = playback.track;
                    last_position = playback.position;
                }).is_err() {
                    break;
                }
            }
        }).detach();

        engine.command(Command::SetDsp(cfg.dsp.clone()));
        let snap = engine.snapshot();
        let slots = hub::MAX_SLOTS;
        let mut state = Self {
            timing: None,
            engine,
            #[cfg(target_os = "windows")]
            media_controls: None,
            audio_output: cfg.audio_output.clone(),
            output_devices: Vec::new(),
            output_list_loading: false,
            output_list_error: None,
            tracks: Vec::new(),
            album_shelf: Arc::default(),
            artist_shelf: Arc::default(),
            folder_shelf: Arc::default(),
            collection_view: hub::CollectionView::Albums,
            quality_filter: hub::QualityFilter::All,
            codec_filter: None,
            rate_filter: None,
            scan_rx: Some(scan_rx),
            library_scanner,
            session_catalog_is_partial: false,
            selected: None,
            theme_light: cfg.light,
            backdrop_path: cfg.backdrop.clone(),
            backdrop_image: None,
            backdrop_error: None,
            desktop_backdrop: cfg!(windows) && cfg.desktop_backdrop,
            video_backdrop_save_resources: cfg.video_backdrop_save_resources,
            desktop_backdrop_applied: false,
            #[cfg(target_os = "windows")]
            caption_appearance: None,
            backdrop_generation: 0,
            #[cfg(target_os = "windows")]
            backdrop_video_task: None,
            #[cfg(target_os = "windows")]
            pending_video_backdrop: None,
            #[cfg(target_os = "windows")]
            backdrop_viewport: None,
            material: cfg.material,
            reduced: cfg.reduced,
            focus: FocusBank::new(),
            snap,
            playhead: MotionValue::new(0.0, MotionPreset::Precision),
            page_mix: MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
            pl_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            bands: vec![0.0; BANDS],
            peaks: PeakHold::new(BANDS),
            meter: forma_audio::StereoMeter::default(),
            meter_peak_hold: [0.0; 2],
            meter_clip_hold: 0.0,
            stereo_tap: Vec::new(),
            dsp: cfg.dsp.clone(),
            autoeq_error: None,
            tap: Vec::new(),
            lyrics_view: false,
            lyrics_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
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
                .map(|b| MotionValue::new(b.gain_db, MotionPreset::Snappy).with_bounded_spring())
                .collect(),
            eq_visual_preamp: MotionValue::new(cfg.dsp.preamp_db, MotionPreset::Snappy)
                .with_bounded_spring(),
            play_breath: MotionValue::new(0.0, MotionPreset::Gentle).with_bounded_spring(),
            prev_cover: None,
            active_cover_ref: None,
            cover_key: 0,
            cover_mix: MotionValue::new(1.0, MotionPreset::Gentle).with_bounded_spring(),
            toast: ToastState::new(),
            toast_accent: 0x2fb36d,
            like_pop_gen: 0,
            collection_reveal: MotionValue::new(1.0, MotionPreset::Snappy).with_bounded_spring(),
            last: Instant::now(),
            frame_cadence: 1.0 / 60.0,
            last_render_animated: false,
            ambient_wake: None,
            library_dir,
            vw: 1200.0,
            vh: 700.0,
            content_top: 0.0,
            flow_t: 0.0,
            local_artwork: RefCell::new(LocalArtwork::default()),
            hub_focus: cx.focus_handle(),
            hub_canvas: {
                let mut canvas = SpatialCanvas::new([1104.0, 604.0], 0.8, [0.0, 0.0], hub::ZMIN, 2.6);
                canvas.zoom = MotionPreset::Natural.spring_from(canvas.zoom.position);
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
            hub_playlist: None,
            hub_album: None,
            hub_detail_closing: false,
            recommendation_leave: None,
            recommendation_mix: MotionValue::new(1.0, MotionPreset::Focus).with_bounded_spring(),
            hub_card_path: None,
            album_tracks_scroll: gpui::UniformListScrollHandle::new(),
            recommendation_tracks_scroll: gpui::UniformListScrollHandle::new(),
            album_wheel_close: None,
            content_wheel_scroll: None,
            hub_queue_scroll: gpui::UniformListScrollHandle::new(),
            hub_recommendations_scroll: gpui::ScrollHandle::new(),
            hub_shelf_scroll: gpui::ScrollHandle::new(),
            hub_compact_shelf_scroll: gpui::ScrollHandle::new(),
            hub_settings_scroll: gpui::ScrollHandle::new(),
            hub_stack: Vec::new(),
            hub_in: [MotionValue::new(1.0, MotionPreset::Natural); hub::ENTITY_COUNT],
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
                MotionValue::new(0.0, MotionPreset::Natural),
                MotionValue::new(0.0, MotionPreset::Natural),
                MotionValue::new(0.0, MotionPreset::Natural),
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
            online_home: None,
            online_songs: Vec::new(),
            online_title: String::new(),
            online_open: false,
            online_covers: HashMap::new(),
            online_status: "登录网易云后显示每日推荐与歌单".into(),
            online_scroll: ScrollModel::new(320.0, 0.0),
            online_sel: None,
            online_queue: Vec::new(),
            online_queue_pos: 0,
            manual_queue: VecDeque::new(),
            next_queue_id: 0,
            advance_guard: false,
            pending_online: None,
            online_buffering: false,
            online_wait_started: None,
            playback_generation: 0,
            active_online_request: None,
            online_prefetch: None,
            online_play_error: None,
            lyrics_pending: false,
            lyric_sources: LyricSources::default(),
            desktop_lyrics: None,
            desktop_lyrics_error: false,
            desktop_lyrics_backing: cfg.desktop_lyrics_backing,
            desktop_lyrics_locked: false,
            desktop_lyrics_topmost: cfg.desktop_lyrics_topmost,
            desktop_lyrics_two_line: cfg.desktop_lyrics_two_line,
            desktop_lyrics_font_scale: cfg.desktop_lyrics_font_scale,
            desktop_lyrics_theme: cfg.desktop_lyrics_theme,
            show_translation: cfg.show_translation,
            show_romanization: cfg.show_romanization,
            word_reveal: cfg.word_reveal,
            login_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            settings_open: false,
            dialog_focus_pending: false,
            last_save: Instant::now(),
            last_local_checkpoint: None,
            lyric_browse: None,
            lyric_scroll_spring: MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
            audio_energy: (0.0, 0.0),
            audio_envelope: crate::lyric_backdrop::AudioEnvelope::default(),
            lyric_style: cfg.lyric_style,
            stage_backdrop_mode: cfg.stage_backdrop_mode,
            stage_backdrop: crate::lyric_backdrop::StageBackdropCache::default(),
            immersive: crate::immersive::ImmersiveState::new(cx),
            song_palette: NEUTRAL_ART_LIGHT,
            palette_motion: PaletteMotion::new(NEUTRAL_ART_LIGHT),
            stage_flow: crate::lyric_backdrop::StageFlow::default(),
            search_input: cx.new(|cx| {
                SearchInput::new(
                    gpui::ElementId::Name("hifi:search".into()),
                    "搜索歌曲、歌手、专辑",
                    base_palette(true),
                    cx,
                )
            }),
            search: String::new(),
            search_open: false,
            page_origin_camera: None,
            library_search_anchor: Rc::new(Cell::new(None)),
            search_origin: None,
            search_card_motion: None,
            search_from_library: false,
            search_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            result_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            local_result_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            online_result_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            result_query: String::new(),
            search_update_pending: false,
            search_focus_pending: false,
            hub_focus_pending: false,
            search_return_focus: None,
            album_downloading: false,
            album_download_status: String::new(),
            search_online: Vec::new(),
            search_local: Vec::new(),
            search_scope: SearchScope::All,
            search_selected: None,
            search_keyboard_scroll: false,
            search_scroll: gpui::ScrollHandle::new(),
            search_loading: false,
            search_error: None,
            search_generation: 0,
            search_debounce: None,
            search_index: Arc::default(),
            local_search: None,
            now_online: None,
            liked_online_ids: HashSet::new(),
            muted_volume: None,
            online_quality: cfg.quality,
            now_quality: String::new(),
            shuffle: cfg.shuffle,
            shuffle_played: HashSet::new(),
            repeat: cfg.repeat,
            last_settings: Instant::now(),
            netease,
            login_open: false,
            login_qr: None,
            login_status: "未登录网易云".into(),
            login_confirmed: false,
            login_poll: 0.0,
            overlay: cx.new(|_| OverlayState::new()),
        };
        if let Some(path) = state.backdrop_path.clone() {
            state.load_backdrop(path, cx);
        }
        state
    }

    pub fn refresh_output_devices(&mut self, cx: &mut Context<Self>) {
        if self.output_list_loading { return; }
        self.output_list_loading = true;
        let enumerate = cx.background_executor().spawn(async { forma_audio::output_devices() });
        cx.spawn(async move |this, cx| {
            let result = enumerate.await;
            let _ = this.update(cx, |state, cx| {
                state.output_list_loading = false;
                match result {
                    Ok(devices) => {
                        state.output_devices = devices;
                        state.output_list_error = None;
                    }
                    Err(error) => state.output_list_error = Some(error),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub fn apply_audio_output(&mut self, cx: &mut Context<Self>) {
        self.engine.configure_output(self.audio_output.clone());
        self.save_settings();
        let mode_lbl = match self.audio_output.mode {
            forma_audio::OutputMode::Exclusive => "已切换 WASAPI 独占优先",
            forma_audio::OutputMode::Shared => "已切换 WASAPI 共享模式",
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
                    state.backdrop_error = Some("无法读取图片，请重新选择".into());
                }
                cx.notify();
            });
        }).detach();
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn update_video_backdrop(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_visible() {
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
                        Err(error) => state.backdrop_error = Some(format!("无法播放视频背景（{error}）")),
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
            files: true, directories: false, multiple: false, prompt: Some("选择全景背景".into()),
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

    pub fn clear_backdrop(&mut self, cx: &mut Context<Self>) {
        self.release_backdrop(cx);
        self.backdrop_path = None;
        self.desktop_backdrop = false;
        self.save_settings();
        cx.notify();
    }

    fn login_send(&mut self, req: netease::Req) {
        if self.netease.is_none() {
            self.netease = Some(netease::spawn(self.library_dir.join(".forma-online")));
        }
        if let Some(w) = &self.netease {
            let _ = w.tx.send(req);
        }
    }

    fn same_song(a: &netease::OnlineSong, b: &netease::OnlineSong) -> bool {
        a.provider == b.provider && a.id == b.id
    }

    fn queue_from_list(song: &netease::OnlineSong, list: &[netease::OnlineSong]) -> Option<usize> {
        list.iter().position(|s| Self::same_song(s, song))
    }

    pub fn play_online(&mut self, song: netease::OnlineSong, cx: &mut Context<Self>) {
        // Keep the list the song came from as the play queue (daily, radio or
        // an opened playlist), so next/previous and auto-advance work.
        let mut queue: Vec<netease::OnlineSong> = Vec::new();
        let mut pos = 0usize;
        if let Some(index) = Self::queue_from_list(&song, &self.online_songs) {
            queue = self.online_songs.clone();
            pos = index;
        } else if let Some(home) = &self.online_home {
            if let Some(index) = Self::queue_from_list(&song, &home.daily) {
                queue = home.daily.clone();
                pos = index;
            } else if let Some(index) = Self::queue_from_list(&song, &home.fm) {
                queue = home.fm.clone();
                pos = index;
            }
        }
        if queue.is_empty() {
            queue = vec![song.clone()];
            pos = 0;
        }
        self.online_queue = queue;
        self.online_queue_pos = pos;
        self.shuffle_played.clear();
        self.send_play(song, true, cx);
    }

    fn online_prefetch_target(&self, current: &netease::OnlineSong) -> Option<OnlineId> {
        let next = match self.manual_queue.front().map(|entry| &entry.track) {
            Some(QueueTrack::Online(song)) => Some(song),
            Some(QueueTrack::Local(_, _)) => None,
            None if self.shuffle || self.repeat == RepeatMode::One => None,
            None => self.sequential_next_index(self.online_queue_pos, self.online_queue.len())
                .and_then(|index| self.online_queue.get(index)),
        };
        next.filter(|next| !Self::same_song(next, current))
            .map(|next| OnlineId { provider: next.provider.clone(), id: next.id.clone() })
    }

    fn send_play(&mut self, song: netease::OnlineSong, open_player: bool, cx: &mut Context<Self>) -> bool {
        let requested = self.timing.as_ref().map(|_| Instant::now());
        let request = self.playback_generation.wrapping_add(1);
        let (prefetch, next_source) = tokio::sync::watch::channel(self.online_prefetch_target(&song));
        let sent = self.netease.as_ref().is_some_and(|worker| worker.playback.send(
            netease::PlaybackControl::Play(netease::PlaybackRequest {
                request,
                song: song.clone(),
                quality: self.online_quality,
                next_source,
            }),
        ).is_ok());
        self.online_play_error = (!sent).then(|| "在线播放服务不可用".into());
        if sent {
            self.playback_generation = request;
            self.online_prefetch = Some(prefetch);
            if let (Some(timing), Some(at)) = (&mut self.timing, requested) {
                timing.playback_requested("online_first_output", at);
            }
            self.checkpoint_local(&self.engine.snapshot());
            self.engine.command(Command::Stop);
            self.selected = None;
            self.now_online = None;
            self.now_quality.clear();
            self.active_online_request = Some(request);
            self.pending_online = Some(song.clone());
            self.online_status = format!("正在获取音频：{}", song.title);
            self.prepare_lyric_sources(request, TrackKey::online(&song), LyricQuery::from(&song), None, cx);
            if let Some(image) = self.online_covers.remove("now") {
                cx.drop_image(image, None);
            }
            self.song_palette = NEUTRAL_ART_LIGHT;
            self.full_seek_preview.set(None);
            self.seek_intent = None;
        }
        if open_player {
            self.goto_play_room(cx);
        }
        cx.notify();
        sent
    }

    fn cancel_online_request(&mut self) {
        self.online_prefetch = None;
        if self.active_online_request.take().is_some() && let Some(worker) = &self.netease {
            let _ = worker.playback.send(netease::PlaybackControl::Cancel);
        }
        self.pending_online = None;
        self.lyrics_pending = false;
    }

    fn update_online_stream(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if self.engine.take_stream_failure().is_some_and(|request| self.active_online_request == Some(request)) {
            self.cancel_online_request();
            let message = "在线播放中断，点击播放重试";
            self.online_play_error = Some(message.into());
            self.online_status = message.into();
            cx.notify();
        } else if playback.stream_ready.is_some() && playback.stream_ready == self.active_online_request
            && let Some(song) = self.pending_online.take() {
            self.online_status = if self.now_online.as_ref().is_some_and(|track| track.preview) {
                format!("正在播放 {} · 试听片段（需会员或版权受限）", song.title)
            } else {
                format!("正在播放 {}", song.title)
            };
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
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.last_local_checkpoint = Some((path.clone(), pos));
        self.prepare_lyric_sources(self.playback_generation, TrackKey::local(&path), query, Some(path.clone()), cx);
        self.engine.command(Command::LoadPaused { path, position: pos });
        cx.notify();
    }

    pub(crate) fn step_playback(&mut self, delta: i64, cx: &mut Context<Self>) {
        if delta > 0 && self.play_next_manual(cx) {
            return;
        }
        if !self.online_queue.is_empty() {
            self.online_step(delta, cx);
        } else if let Some(index) = self.next_local_index(self.selected.unwrap_or(0), delta, true) {
            self.play_index_in(index, false, cx);
        }
    }

    pub(crate) fn can_step_playback(&self, direction: i64) -> bool {
        (direction > 0 && !self.manual_queue.is_empty())
            || if self.online_queue.is_empty() { self.tracks.len() > 1 } else { self.online_queue.len() > 1 }
    }

    pub(crate) fn queue_track(&mut self, track: QueueTrack, cx: &mut Context<Self>) {
        self.next_queue_id = self.next_queue_id.wrapping_add(1);
        self.manual_queue.push_back(QueuedTrack { id: self.next_queue_id, track });
        self.refresh_playback_successor();
        self.show_toast("已加入下一首排队", self.palette().accent, cx);
    }

    pub(crate) fn edit_queue(&mut self, id: u64, move_by: Option<isize>, cx: &mut Context<Self>) {
        let Some(index) = self.manual_queue.iter().position(|entry| entry.id == id) else { return };
        if let Some(delta) = move_by {
            let Some(target) = index.checked_add_signed(delta).filter(|&i| i < self.manual_queue.len()) else { return };
            self.manual_queue.swap(index, target);
        } else {
            self.manual_queue.remove(index);
        }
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
        let had_entries = !self.manual_queue.is_empty();
        while !self.manual_queue.is_empty() {
            if self.play_manual_entry_at(0, cx) {
                return true;
            }
        }
        if had_entries {
            self.refresh_playback_successor();
            cx.notify();
        }
        false
    }

    fn play_manual_entry_at(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let Some(entry) = self.manual_queue.remove(index) else { return false };
        match &entry.track {
            QueueTrack::Local(path, cue_start) => {
                let Some(index) = self.find_local_track(path, *cue_start) else { return false };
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
                } else if previous_queue.is_some() {
                    self.shuffle_played.clear();
                }
            }
        }
        true
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn apply_system_media_command(
        &mut self,
        command: crate::media_controls::MediaCommand,
        cx: &mut Context<Self>,
    ) {
        use crate::media_controls::MediaCommand;
        self.engine.update_snapshot(&mut self.snap);
        match command {
            MediaCommand::Play if !self.snap.playing && self.pending_online.is_none() => {
                self.toggle_play_in(false, cx);
            }
            MediaCommand::Pause if self.pending_online.is_some() => self.toggle_play_in(false, cx),
            MediaCommand::Pause if self.snap.playing => {
                self.engine.command(Command::Pause);
                self.checkpoint_local(&self.engine.snapshot());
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
            self.online_covers.get("now").cloned()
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
        let opening = pending.is_some() || playback.stream_waiting || playback.output_reconnecting;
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
        if self.pending_online.is_some() {
            self.cancel_online_request();
            self.engine.command(Command::Stop);
            self.online_status = "已取消加载".into();
        } else if (self.active_online_request.is_none() || self.snap.ended)
            && let Some(song) = self.online_queue.get(self.online_queue_pos).cloned() {
            if self.snap.ended { self.shuffle_played.clear(); }
            self.send_play(song, open_player, cx);
        } else if self.snap.playing {
            self.engine.command(Command::Pause);
            self.checkpoint_local(&self.engine.snapshot());
        } else if self.snap.ended {
            self.shuffle_played.clear();
            if let Some(i) = self.selected {
                self.play_index_in(i, open_player, cx);
            } else if !self.tracks.is_empty() {
                self.play_index_in(0, open_player, cx);
            }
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

    fn commit_search(&mut self, cx: &mut Context<Self>) {
        self.search_update_pending = false;
        self.result_mix.retarget(1.0);
        self.result_query.clone_from(&self.search);
        let generation = self.search_generation;
        self.search_online.clear();
        self.search_local.clear();
        self.search_selected = None;
        self.search_keyboard_scroll = false;
        self.search_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.search_loading = false;
        self.search_error = None;
        let query = self.search.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() {
            cx.notify();
            return;
        }

        if self.search_scope != SearchScope::Online && !self.search_index.is_empty() {
            let normalized = query.to_lowercase();
            let entries = self.search_index.clone();
            let cancelled = Arc::new(AtomicBool::new(false));
            let worker_cancelled = cancelled.clone();
            let lookup = cx.background_executor().spawn(async move {
                search_library(&entries, &normalized, &worker_cancelled)
            });
            let task = cx.spawn(async move |this, cx| {
                let results = lookup.await;
                let _ = this.update(cx, |state, cx| {
                    if !state.search_open || state.search_generation != generation {
                        return;
                    }
                    state.search_local = results;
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

        if self.search_scope != SearchScope::Local {
            self.search_loading = true;
            self.search_debounce = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(240)).await;
                let _ = this.update(cx, |state, cx| {
                    if !state.search_open || state.search_generation != generation { return; }
                    let sent = state.netease.as_ref().is_some_and(|worker| {
                        worker.tx.send(netease::Req::Search { generation, query }).is_ok()
                    });
                    if !sent {
                        state.search_loading = false;
                        state.search_error = Some("在线搜索暂不可用".into());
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
        let local = self.search_local.len();
        let len = local + self.search_online.len();
        if len == 0 { return; }
        let current = self.search_selected.map(|selection| match selection {
            SearchSelection::Local(row) => row,
            SearchSelection::Online(row) => local + row,
        });
        let next = current.map_or_else(
            || if direction < 0 { len - 1 } else { 0 },
            |row| (row as isize + direction).rem_euclid(len as isize) as usize,
        );
        let selection = if next < local { SearchSelection::Local(next) }
            else { SearchSelection::Online(next - local) };
        self.search_selected = Some(selection);
        self.search_keyboard_scroll = true;
        self.scroll_to_search_result(selection);
        cx.notify();
    }

    fn scroll_to_search_result(&self, selection: SearchSelection) {
        let child = match selection {
            SearchSelection::Local(row) => row + 1,
            SearchSelection::Online(row) => row + 1 + self.search_local.len()
                + usize::from(!self.search_local.is_empty()),
        };
        self.search_scroll.scroll_to_item(child);
    }

    fn selected_search_result(&self) -> SearchSelection {
        self.search_selected.unwrap_or_else(|| {
            if self.search_local.is_empty() { SearchSelection::Online(0) }
            else { SearchSelection::Local(0) }
        })
    }

    pub(crate) fn play_selected_search_result(&mut self, cx: &mut Context<Self>) {
        self.choose_search_result(self.selected_search_result(), cx);
    }

    pub(crate) fn queue_selected_search_result(&mut self, cx: &mut Context<Self>) {
        self.queue_search_result(self.selected_search_result(), cx);
    }

    pub(crate) fn queue_search_result(&mut self, selection: SearchSelection, cx: &mut Context<Self>) {
        if !self.search_open || self.search_update_pending { return; }
        let track = match selection {
            SearchSelection::Local(index) => self.search_local.get(index)
                .and_then(|&index| self.tracks.get(index))
                .map(|track| QueueTrack::Local(track.path.clone(), track.cue_start)),
            SearchSelection::Online(index) => self.search_online.get(index).cloned().map(QueueTrack::Online),
        };
        if let Some(track) = track {
            self.queue_track(track, cx);
        }
    }

    pub fn download_online_album(&mut self, id: String, cx: &mut Context<Self>) {
        if self.album_downloading { return; }
        let req = netease::Req::DownloadAlbum { id, library: self.library_dir.clone(), quality: self.online_quality };
        self.album_downloading = self.netease.as_ref().is_some_and(|w| w.tx.send(req).is_ok());
        self.album_download_status = if self.album_downloading { "正在获取专辑信息…".into() } else { "网易云暂不可用".into() };
        cx.notify();
    }

    pub fn download_online_track(&mut self, song: netease::OnlineSong, cx: &mut Context<Self>) {
        if self.album_downloading { return; }
        let title = song.title.clone();
        let req = netease::Req::DownloadTrack { song, library: self.library_dir.clone(), quality: self.online_quality };
        self.album_downloading = self.netease.as_ref().is_some_and(|w| w.tx.send(req).is_ok());
        self.album_download_status = if self.album_downloading {
            format!("正在下载《{title}》…")
        } else {
            "网易云暂不可用".into()
        };
        if self.album_downloading {
            self.show_toast(format!("开始下载 · {title}"), 0x2fb36d, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn current_online_song(&self) -> Option<netease::OnlineSong> {
        if let Some(song) = self.online_queue.get(self.online_queue_pos) {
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
            SearchSelection::Local(index) => {
                if let Some(&track) = self.search_local.get(index) {
                    self.search_return_focus = None;
                    self.close_search(cx);
                    self.play_index(track, cx);
                }
            }
            SearchSelection::Online(index) => {
                if let Some(song) = self.search_online.get(index).cloned() {
                    self.online_queue.clone_from(&self.search_online);
                    self.online_queue_pos = index;
                    self.shuffle_played.clear();
                    self.search_return_focus = None;
                    self.close_search(cx);
                    self.send_play(song, true, cx);
                }
            }
        }
    }

    pub fn online_step(&mut self, delta: i64, cx: &mut Context<Self>) {
        if self.online_queue.is_empty() {
            return;
        }
        let len = self.online_queue.len() as i64;
        let next = (self.online_queue_pos as i64 + delta).rem_euclid(len) as usize;
        self.online_queue_pos = next;
        if let Some(song) = self.online_queue.get(next).cloned() {
            self.send_play(song, false, cx);
        }
    }

    pub(crate) fn play_queued_online(&mut self, song: &netease::OnlineSong, cx: &mut Context<Self>) {
        if let Some(index) = Self::queue_from_list(song, &self.online_queue) {
            self.online_queue_pos = index;
            self.send_play(song.clone(), true, cx);
        }
    }

    /// Load the automatic lyric source when the current track still needs it.
    pub fn request_lyrics(&mut self, cx: &mut Context<Self>) {
        let sources = &self.lyric_sources;
        if !sources.ready || sources.automatic.is_some() || self.lyrics_pending || self.pending_online.is_some() {
            return;
        }
        let request = if sources.local {
            let Some(query) = &sources.query else { return; };
            netease::Req::RemoteLyrics { track: sources.track, query: query.clone() }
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

    pub fn open_login(&mut self, cx: &mut Context<Self>) {
        self.login_open = true;
        if self.login_qr.is_none() && !self.login_confirmed {
            self.login_send(netease::Req::StartQr);
        }
        cx.notify();
    }

    pub fn refresh_login(&mut self, cx: &mut Context<Self>) {
        self.login_qr = None;
        self.login_confirmed = false;
        self.login_send(netease::Req::StartQr);
        cx.notify();
    }

    pub fn close_login(&mut self, cx: &mut Context<Self>) {
        self.login_open = false;
        cx.notify();
    }

    fn pump_netease(&mut self, dt: f32, cx: &mut Context<Self>) {
        let mut events = Vec::new();
        if let Some(w) = &self.netease {
            while let Ok(ev) = w.rx.try_recv() {
                events.push(ev);
            }
        }
        let mut dirty = false;
        for ev in events {
            dirty = true;
            match ev {
                netease::Evt::AlbumProgress(message) => self.album_download_status = message,
                netease::Evt::AlbumFinished { library, result } => {
                    self.album_downloading = false;
                    if result.is_ok() && self.library_dir == library { self.rescan_library(cx); }
                    self.album_download_status = result.unwrap_or_else(|error| format!("专辑下载失败：{error}"));
                }
                netease::Evt::TrackDownloadFinished { library, result } => {
                    self.album_downloading = false;
                    if result.is_ok() && self.library_dir == library { self.rescan_library(cx); }
                    self.album_download_status = result.unwrap_or_else(|error| format!("单曲下载失败：{error}"));
                }
                netease::Evt::Ready => {
                    if self.login_status.starts_with("正在连接") {
                        self.login_status = "已连接网易云".into();
                    }
                }
                netease::Evt::Qr(qr) => {
                    self.login_qr = netease::qr_image(&qr, 6, 2);
                    self.login_status = "用网易云音乐 App 扫描二维码".into();
                    self.login_poll = 1.2;
                    self.login_confirmed = false;
                }
                netease::Evt::State(st) => match st {
                    netease::LoginState::Waiting => {
                        self.login_status = "等待扫码…".into();
                    }
                    netease::LoginState::Scanned => {
                        self.login_status = "已扫码，请在手机上确认".into();
                    }
                    netease::LoginState::Confirmed => {
                        self.login_confirmed = true;
                        self.login_status = "已登录网易云".into();
                        self.login_qr = None;
                    }
                    netease::LoginState::Expired => {
                        self.login_status = "二维码已过期，请刷新".into();
                    }
                    netease::LoginState::Failed { code, message } => {
                        self.login_status =
                            format!("登录失败（{code}）{}", message.unwrap_or_default());
                    }
                },
                netease::Evt::Account { nickname, vip } => {
                    self.login_confirmed = true;
                    self.login_status = format!("已登录网易云 · {nickname}");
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
                netease::Evt::Home { daily, fm, lists } => {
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
                    self.online_status = "点击封面或歌曲播放".into();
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
                netease::Evt::Songs { index, title, songs } => {
                    if let Some(slot) = self.hub_playlist {
                        let is_current = self.online_home.as_ref()
                            .and_then(|home| home.lists.get(slot))
                            .is_some_and(|list| matches!(list.kind, netease::ListKind::Playlist) && list.index == index);
                        if !is_current {
                            continue;
                        }
                    }
                    self.online_title = title;
                    self.online_songs = songs;
                    self.recommendation_tracks_scroll = gpui::UniformListScrollHandle::new();
                    self.online_open = false;
                    self.online_sel = None;
                    self.online_scroll =
                        ScrollModel::new(320.0, self.online_songs.len() as f32 * 40.0);
                    self.online_scroll.scroll_to(0.0);
                    self.online_status = "点击歌曲开始播放".into();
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
                                    Ok(None) => sources.status = Some("该版本没有可显示的歌词".into()),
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
                                sources.status = Some("未找到可选的网易云歌词版本".into());
                            }
                            sources.candidates = candidates;
                        }
                        Err(error) => sources.status = Some(error),
                    }
                }
                netease::Evt::Search { generation, results } => {
                    if !self.search_open || generation != self.search_generation { continue; }
                    self.search_loading = false;
                    self.online_result_mix.jump_to(0.0);
                    self.online_result_mix.retarget(1.0);
                    match results {
                        Ok(songs) => self.search_online = songs,
                        Err(error) => self.search_error = Some(error),
                    }
                }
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
                        self.cancel_online_request();
                        self.lyric = None;
                        self.lyric_sources = LyricSources::default();
                        self.online_play_error = Some(message.clone());
                        self.online_status = message;
                    }
                }
                netease::Evt::AudioReady { request, input, duration, title, artist, quality, preview, provider, id } => {
                    if self.active_online_request != Some(request) {
                        continue;
                    }
                    self.online_play_error = None;
                    let path = input.path.clone();
                    self.engine.command(Command::PlayStream {
                        input: crate::online_audio::stream_input(input), request, duration_hint: duration,
                    });
                    self.selected = None;
                    self.now_quality = quality;
                    self.now_online = Some(NowPlaying {
                        title,
                        artist,
                        path,
                        preview,
                        provider: Some(provider),
                        id: Some(id),
                    });
                    self.online_open = false;
                    self.online_status = "正在缓冲音频".into();
                }
                netease::Evt::Error(e) => {
                    let message = format!("网易云：{e}");
                    if self.login_open {
                        self.login_status = message.clone();
                    }
                    self.online_status = message;
                }
            }
        }
        if !self.login_confirmed && self.login_qr.is_some() {
            self.login_poll -= dt;
            if self.login_poll <= 0.0 {
                self.login_poll = 1.8;
                if let Some(w) = &self.netease {
                    let _ = w.tx.send(netease::Req::Poll);
                }
            }
        }
        if dirty {
            cx.notify();
        }
    }

    pub fn rescan_library(&mut self, cx: &mut Context<Self>) {
        self.scan_rx = Some(self.library_scanner.scan(self.library_dir.clone(), false));
        cx.notify();
    }

    pub fn set_library_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.library_dir = dir.clone();
        save_library_dir(&dir);
        self.rescan_library(cx);
    }

    pub fn pick_library_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择音乐文件夹".into()),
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
        self.immersive.palette(
            base_palette(self.theme_light),
            self.displayed_art_light()[2],
            self.theme_light,
        )
    }

    pub fn metrics(&self) -> ControlMetrics {
        ControlMetrics::DEFAULT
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
            ("local", &track.path).hash(&mut hash);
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
            (self.vh - hub::SPACE_INSET * 2.0).max(240.0),
        )
    }

    pub fn play_index(&mut self, i: usize, cx: &mut Context<Self>) {
        self.shuffle_played.clear();
        self.play_index_in(i, true, cx);
    }

    pub(crate) fn play_index_in(&mut self, i: usize, open_player: bool, cx: &mut Context<Self>) {
        if i >= self.tracks.len() {
            return;
        }
        let track = &self.tracks[i];
        let path = track.path.clone();
        let rg = track.replay_gain();
        let cue_start = track.cue_start;
        let cue_end = track.cue_end;
        let query = LyricQuery { title: track.title.clone(), artist: track.artist.clone(), duration: track.duration };
        if !self.online_queue.is_empty() { self.shuffle_played.clear(); }
        self.playback_generation = self.playback_generation.wrapping_add(1);
        self.cancel_online_request();
        if let Some(timing) = &mut self.timing {
            timing.playback_requested("local_first_output", Instant::now());
        }
        self.engine.command(Command::SetTrackReplayGain(rg));
        if let Some(start) = cue_start {
            self.engine.command(Command::PlayRange {
                path: path.clone(),
                start,
                end: cue_end,
            });
        } else {
            self.engine.command(Command::Play(path.clone()));
        }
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
        save_last_session(&path, 0.0, false);
        self.last_save = Instant::now();
        self.last_local_checkpoint = Some((path.clone(), 0.0));
        self.song_palette = NEUTRAL_ART_LIGHT;
        self.prepare_lyric_sources(self.playback_generation, TrackKey::local(&path), query, Some(path), cx);
        self.refresh_playback_successor();
        if open_player {
            self.goto_play_room(cx);
        }
        cx.notify();
    }

    pub(crate) fn next_gapless_local_index(&self) -> Option<usize> {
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
        let path = if let Some(entry) = self.manual_queue.front() {
            match &entry.track {
                QueueTrack::Local(path, cue_start) if self.selected.is_some() && self.online_queue.is_empty()
                    && self.now_online.is_none() && self.pending_online.is_none()
                    && cue_start.is_none()
                    && self.tracks.iter().any(|track| &track.path == path && track.cue_start.is_none()) => Some(path),
                _ => None,
            }
        } else {
            self.next_gapless_local_index()
                .and_then(|index| self.tracks.get(index))
                .filter(|track| track.cue_start.is_none())
                .map(|track| &track.path)
        };
        let command = path.filter(|path| !forma_library::is_ncm(path))
            .map_or(Command::ClearNext, |path| Command::QueueNextTracked {
                path: path.clone(),
                origin: self.playback_generation,
            });
        self.engine.command(command);
    }

    pub(crate) fn toggle_like_current(&mut self, cx: &mut Context<Self>) {
        let Some(song) = &self.now_online else { return; };
        let (Some(provider), Some(id)) = (song.provider.clone(), song.id.clone()) else {
            return;
        };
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
            if liked { "已添加到我喜欢" } else { "已取消喜欢" },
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
                .map(|b| MotionValue::new(b.gain_db, MotionPreset::Snappy).with_bounded_spring())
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
        self.tracks
            .iter()
            .position(|track| {
                track.path == path
                    && match (cue_start, track.cue_start) {
                        (Some(a), Some(b)) => (a - b).abs() < 0.01,
                        (None, None) => true,
                        _ => false,
                    }
            })
            .or_else(|| self.tracks.iter().position(|track| track.path == path))
    }

    pub(crate) fn set_dsp(&mut self, dsp: forma_audio::DspConfig, cx: &mut Context<Self>) {
        self.dsp = dsp.clone();
        self.autoeq_error = None;
        self.sync_eq_visual_targets(false);
        self.engine.command(Command::SetDsp(dsp));
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn set_eq_band_gain(&mut self, idx: usize, gain_db: f32, cx: &mut Context<Self>) {
        let mut next = self.dsp.clone();
        let Some(band) = next.bands.get_mut(idx) else {
            return;
        };
        let quantized = ((gain_db * 2.0).round() * 0.5).clamp(-12.0, 12.0);
        if (band.gain_db - quantized).abs() < 0.01 && next.peq_enabled {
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
        let mut next = self.dsp.clone();
        let quantized = ((db * 2.0).round() * 0.5).clamp(-12.0, 6.0);
        if (next.preamp_db - quantized).abs() < 0.01 {
            return;
        }
        next.preamp_db = quantized;
        self.set_dsp(next, cx);
        self.eq_visual_preamp.jump_to(quantized);
    }

    pub(crate) fn apply_auto_preamp(&mut self, cx: &mut Context<Self>) {
        let mut next = self.dsp.clone();
        let val = next.auto_preamp_db();
        next.preamp_db = val;
        self.set_dsp(next, cx);
        self.show_toast(format!("已自动校准前置增益至 {val:+.1} dB"), 0x2fb36d, cx);
    }

    pub(crate) fn reset_eq_bands(&mut self, cx: &mut Context<Self>) {
        let mut next = self.dsp.clone();
        for band in &mut next.bands {
            band.gain_db = 0.0;
        }
        next.preamp_db = 0.0;
        next.peq_preset_name = "直通".into();
        self.set_dsp(next, cx);
        self.show_toast("已归零全部均衡频段", self.palette().text_muted, cx);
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
        self.manual_queue.clear();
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
            format!("{} · {} 首曲目", if shuffle { "随机播放" } else { "开始播放" }, total),
            self.palette().accent,
            cx,
        );
    }

    pub(crate) fn queue_local_collection(&mut self, indices: &[usize], cx: &mut Context<Self>) {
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
            self.refresh_playback_successor();
            self.show_toast(format!("已将 {added} 首曲目加入排队"), self.palette().accent, cx);
        }
    }

    pub(crate) fn play_online_collection(&mut self, songs: &[netease::OnlineSong], shuffle: bool, cx: &mut Context<Self>) {
        if songs.is_empty() {
            return;
        }
        let mut queue = songs.to_vec();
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
        self.shuffle = shuffle;
        self.online_queue = queue;
        self.online_queue_pos = 0;
        self.shuffle_played.clear();
        let first = self.online_queue[0].clone();
        self.send_play(first, false, cx);
        cx.notify();
    }

    pub(crate) fn import_autoeq_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 AutoEQ / EqualizerAPO (.txt)".into()),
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
                        state.show_toast(format!("已导入 AutoEQ · {preset_label}"), 0x2fb36d, cx);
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

    pub(crate) fn adjust_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.snap.volume + delta).clamp(0.0, 1.0);
        if next > 0.001 {
            self.muted_volume = None;
        }
        self.snap.volume = next;
        self.engine.command(Command::Volume(next));
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let next = if self.snap.volume > 0.001 {
            self.muted_volume = Some(self.snap.volume);
            0.0
        } else {
            self.muted_volume.take().unwrap_or(0.6).clamp(0.05, 1.0)
        };
        self.snap.volume = next;
        self.engine.command(Command::Volume(next));
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn lyric_time(&self) -> f64 {
        self.lyric_time_at(&self.snap)
    }

    pub(crate) fn snapshot_matches_track(&self, snapshot: &Snapshot) -> bool {
        if self.pending_online.is_some() {
            return false;
        }
        if let Some(track) = &self.now_online {
            return snapshot.stream_ready.is_some() && track.path == snapshot.track;
        }
        self.current_track().is_some_and(|track| track.path == snapshot.track)
    }

    pub(crate) fn transport_duration(&self) -> f64 {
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
        let playback_time = self.seek_intent.filter(|_| self.lyric_seek_pending(snapshot))
            .map_or(snapshot.position, |(position, _, _)| f64::from(position));
        self.lyric_time_for_position(playback_time)
    }

    fn lyric_time_for_position(&self, position: f64) -> f64 {
        position - f64::from(self.lyric_sources.preferences.offset_ms) / 1000.0
    }

    pub(crate) fn commit_lyric_seek(&mut self, time: f64, cx: &mut Context<Self>) {
        if !self.snapshot_matches_track(&self.snap) {
            return;
        }
        let position = (time + f64::from(self.lyric_sources.preferences.offset_ms) / 1000.0).max(0.0);
        let position = if self.snap.duration > 0.0 { position.min(self.snap.duration) } else { position };
        self.commit_seek(position as f32, cx);
    }

    pub(crate) fn commit_seek(&mut self, value: f32, cx: &mut Context<Self>) {
        if !value.is_finite() || !self.snapshot_matches_track(&self.snap) {
            return;
        }
        let value = if self.snap.duration > 0.0 { value.clamp(0.0, self.snap.duration as f32) } else { value.max(0.0) };
        self.lyric_browse = None;
        if let Some(stage) = &self.lyric {
            let time = self.lyric_time_for_position(f64::from(value));
            self.lyric_scroll_spring.jump_to(stage.lyrics.active(time).unwrap_or(0) as f32);
        }
        self.full_seek_preview.set(None);
        let seek = self.engine.seek(f64::from(value));
        self.seek_intent = Some((value, Instant::now(), seek));
        self.playhead.jump_to(value);
        cx.notify();
    }

    fn checkpoint_local(&mut self, snapshot: &Snapshot) {
        self.last_save = Instant::now();
        if let Some(checkpoint) = self.local_checkpoint(snapshot) {
            save_last_session(&checkpoint.0, checkpoint.1, false);
            self.last_local_checkpoint = Some(checkpoint);
        }
    }

    fn local_checkpoint(&self, snapshot: &Snapshot) -> Option<(PathBuf, f64)> {
        let track = self.current_track().filter(|track| track.path == snapshot.track)?;
        let position = if self.lyric_seek_pending(snapshot) {
            self.seek_intent.map_or(snapshot.position, |(target, _, _)| f64::from(target))
        } else if snapshot.ended {
            0.0
        } else {
            snapshot.position
        };
        Some((track.path.clone(), position))
    }

    pub(crate) fn flush_last_session(&self) {
        let current = self.local_checkpoint(&self.engine.snapshot());
        if let Some((path, position)) = current.as_ref().or(self.last_local_checkpoint.as_ref()) {
            save_last_session(path, *position, true);
        }
    }

    fn sync_gapless_track(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if playback.gapless_origin != Some(self.playback_generation)
            || !self.online_queue.is_empty() || self.now_online.is_some() || self.pending_online.is_some()
        {
            return;
        }
        let Some(index) = self.tracks.iter().position(|track| track.path == playback.track) else {
            return;
        };
        if matches!(self.manual_queue.front().map(|entry| &entry.track),
            Some(QueueTrack::Local(path, None)) if path == &playback.track)
        {
            self.manual_queue.pop_front();
        }
        let keep_lyrics = self.selected == Some(index) && self.lyric.is_some();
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
        save_last_session(&path, playback.position, false);
        self.last_save = Instant::now();
        self.last_local_checkpoint = Some((path.clone(), playback.position));
        if let Some(query) = query {
            self.song_palette = NEUTRAL_ART_LIGHT;
            self.prepare_lyric_sources(self.playback_generation, TrackKey::local(&path), query, Some(path), cx);
        }
        self.refresh_playback_successor();
        cx.notify();
    }

    fn advance_playback(&mut self, playback: &Snapshot, cx: &mut Context<Self>) {
        if playback.ended && !playback.playing && !self.advance_guard && self.snapshot_matches_track(playback)
            && !(self.online_queue.is_empty() && self.session_catalog_is_partial)
            && (self.online_queue.is_empty() || playback.stream_ready == self.active_online_request) {
            self.advance_guard = true;
            if self.play_next_manual(cx) {
                return;
            } else if !self.online_queue.is_empty() {
                if let Some(next) = self.next_automatic_index(self.online_queue_pos, self.online_queue.len())
                    && let Some(song) = self.online_queue.get(next).cloned() {
                    self.online_queue_pos = next;
                    self.send_play(song, false, cx);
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
        let LibraryCatalog { tracks, albums, artists, folders, search } = catalog;
        self.selected = self.current_track().and_then(|current|
            tracks.iter().position(|track| track.path == current.path));
        self.tracks = tracks;
        if self.online_queue.is_empty() { self.shuffle_played.clear(); }
        self.search_index = search;
        self.search_local.clear();
        if self.search_open { self.search_changed(cx); }
        self.album_shelf = Arc::new(albums);
        self.artist_shelf = Arc::new(artists);
        self.folder_shelf = Arc::new(folders);
        self.hub_album = None;
        self.invalidate_local_artwork(window);
        if self.hub_stack.iter().any(|e| e.room == hub::Room::Library && e.entity.is_none()) {
            self.layout_library(true);
        }
        cx.notify();
    }

    pub(crate) fn reset_visual_clock(&mut self) {
        self.last = Instant::now();
        self.last_render_animated = false;
        self.ambient_wake = None;
    }

    fn schedule_ambient_frame(&mut self, now: Instant, cx: &mut Context<Self>) {
        const AMBIENT_FRAME_INTERVAL: Duration = Duration::from_millis(33);
        if self.ambient_wake.as_ref().is_some_and(|(deadline, _)| *deadline > now) {
            return;
        }
        let task = cx.spawn(async move |state, cx| {
            cx.background_executor().timer(AMBIENT_FRAME_INTERVAL).await;
            let _ = state.update(cx, |_, cx| cx.notify());
        });
        self.ambient_wake = Some((now + AMBIENT_FRAME_INTERVAL, task));
    }

    pub fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vs = window.viewport_size();
        self.vw = f32::from(vs.width);
        self.content_top = 0.0;
        #[cfg(target_os = "windows")]
        if !window.is_fullscreen() {
            self.content_top = crate::window_chrome::HEIGHT;
        }
        self.vh = (f32::from(vs.height) - self.content_top - crate::immersive::DOCK_RESERVE).max(0.0);
        if self.search_focus_pending && self.search_open {
            self.search_focus_pending = false;
            let fh = self.search_input.read(cx).focus_handle(cx);
            fh.focus(window, cx);
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f32();
        // After a pause, reuse the recent active cadence. A fixed 1/45 cap is
        // four frames on a 180 Hz display, so the first step would move the
        // card tens of pixels at once and read as a jolt.
        // Decorative repaints run at a lower cadence and must not seed the springs.
        let stalled = !self.last_render_animated || elapsed > 0.05;
        let dt = if stalled {
            self.frame_cadence
        } else {
            elapsed.min(1.0 / 45.0)
        };
        if !stalled {
            self.frame_cadence = (self.frame_cadence * 0.85
                + elapsed.min(0.05) * 0.15)
                .clamp(1.0 / 240.0, 0.05);
        }
        self.last = now;
        if self.lyric_browse.is_some_and(|(_, since)| since.elapsed() >= Duration::from_secs(4)) {
            self.lyric_browse = None;
        }
        let mut animate = false;
        if self.lyric_browse.is_some() && !self.snap.playing {
            animate = true;
        }

        self.search_mix.retarget(if self.search_open { 1.0 } else { 0.0 });
        self.login_mix.retarget(if self.login_open { 1.0 } else { 0.0 });
        let result_geometry = [self.local_result_mix.value(), self.online_result_mix.value()];
        for motion in [
            &mut self.search_mix,
            &mut self.result_mix,
            &mut self.local_result_mix,
            &mut self.online_result_mix,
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
            self.hub_page_wheel_zoom += (hub::PAGE_FOCUS_ZOOM - self.hub_page_wheel_zoom) * (dt * 6.0).min(1.0);
            if (hub::PAGE_FOCUS_ZOOM - self.hub_page_wheel_zoom).abs() < 0.002 {
                self.hub_page_wheel_zoom = hub::PAGE_FOCUS_ZOOM;
            } else {
                animate = true;
            }
        }
        if self.hub_focus_pending && !self.search_open && self.search_mix.value() == 0.0 {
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
        if self.hub_tick(dt, cx) {
            animate = true;
        }

        // Play/pause breathing scale & cover crossfade
        self.play_breath.set_reduced(self.reduced);
        self.play_breath.retarget(if self.snap.playing { 1.0 } else { 0.0 });
        if self.play_breath.step(dt) {
            animate = true;
        }

        let cur_song = self.stage_song_id();
        let cur_cover = self.active_play_cover();
        if cur_song != self.cover_key {
            if self.active_cover_ref.is_some()
                && cur_cover
                    .as_ref()
                    .zip(self.active_cover_ref.as_ref())
                    .is_none_or(|(a, b)| !Arc::ptr_eq(a, b))
            {
                self.prev_cover = self.active_cover_ref.take();
                self.cover_mix.set_reduced(self.reduced);
                if self.reduced {
                    self.cover_mix.jump_to(1.0);
                } else {
                    self.cover_mix.jump_to(0.0);
                    self.cover_mix.retarget(1.0);
                }
            }
            self.cover_key = cur_song;
        } else if cur_cover
            .as_ref()
            .is_some_and(|c| self.active_cover_ref.as_ref().is_none_or(|old| !Arc::ptr_eq(c, old)))
        {
            if self.active_cover_ref.is_some() {
                self.prev_cover = self.active_cover_ref.take();
            }
            self.cover_mix.set_reduced(self.reduced);
            if self.reduced {
                self.cover_mix.jump_to(1.0);
            } else {
                self.cover_mix.jump_to(0.0);
                self.cover_mix.retarget(1.0);
            }
        }
        self.active_cover_ref = cur_cover;
        self.cover_mix.set_reduced(self.reduced);
        if self.cover_mix.step(dt) {
            animate = true;
        } else if self.cover_mix.is_settled() {
            self.prev_cover = None;
        }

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

        self.engine.update_snapshot(&mut self.snap);
        if !window.is_window_active() {
            self.full_seek_preview.set(None);
        }
        if !self.lyric_seek_pending(&self.snap) {
            if let Some((_, _, seek)) = self.seek_intent.take()
                && self.snap.completed_seek >= seek
                && let Some((path, position)) = self.local_checkpoint(&self.snap) {
                save_last_session(&path, position, false);
                self.last_local_checkpoint = Some((path, position));
                self.last_save = Instant::now();
            }
        }
        if !self.snapshot_matches_track(&self.snap) {
            self.playhead.jump_to(0.0);
        } else if let Some((position, _, _)) = self.seek_intent {
            self.playhead.jump_to(position);
            animate = true;
        } else if self.snap.playing {
            self.playhead.retarget(self.snap.position as f32);
            if self.playhead.step(dt) {
                animate = true;
            }
        } else {
            self.playhead.jump_to(self.snap.position as f32);
        }
        if self.last_settings.elapsed().as_secs_f32() > 10.0 {
            self.save_settings();
            self.last_settings = now;
        }
        match self.scan_rx.as_ref().map(mpsc::Receiver::try_recv) {
            Some(Ok(LibraryScan::Resume(track, position))) if self.playback_generation == 0 => {
                self.session_catalog_is_partial = true;
                self.apply_library_catalog(LibraryCatalog::new(vec![track]), window, cx);
                self.restore_last_session(0, position, cx);
            }
            Some(Ok(LibraryScan::Complete(catalog, restore))) => {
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

        let meters_visible = (self.immersive.sheet_open
            && self.immersive.sheet_tab == 4
            && self.immersive.quality_subtab == 0)
            || self.overlay.read(cx).is_visible();
        if self.snap.playing {
            animate = true;
            if !self.reduced || meters_visible {
                self.engine.tap_mono(&mut self.tap);
            }
            if meters_visible {
                let rate = self.snap.spec.sample_rate.max(44_100);
                let mut raw_bands = vec![0.0; BANDS];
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
        let target_energy = if self.snap.playing && !self.reduced {
            self.engine.energy_envelope()
        } else {
            (0.0, 0.0)
        };
        let blend_e = (dt * 12.0).clamp(0.0, 1.0);
        self.audio_energy.0 += (target_energy.0 - self.audio_energy.0) * blend_e;
        self.audio_energy.1 += (target_energy.1 - self.audio_energy.1) * blend_e;
        if !self.snap.playing && (self.audio_energy.0 > 0.004 || self.audio_energy.1 > 0.004) {
            animate = true;
        } else if !self.snap.playing {
            self.audio_energy = (0.0, 0.0);
        }
        let _ = self.audio_envelope.step(
            &self.tap,
            self.snap.playing,
            self.reduced,
            self.flow_t,
            dt,
        );
        self.stage_backdrop
            .step_time(self.audio_envelope, self.snap.playing, self.reduced, elapsed);
        if self.stage_backdrop.step_transition(dt, self.reduced, window) {
            animate = true;
        }

        if let Some(stage) = &self.lyric
            && self.lyric_style.is_scrolling()
        {
            let target_line = self
                .lyric_browse
                .map(|(p, _)| p)
                .unwrap_or_else(|| stage.lyrics.active(self.lyric_time()).unwrap_or(0) as f32);
            self.lyric_scroll_spring.set_reduced(self.reduced);
            self.lyric_scroll_spring.retarget(target_line);
            if self.reduced {
                self.lyric_scroll_spring.jump_to(target_line);
            } else if self.lyric_scroll_spring.step(dt) {
                animate = true;
            }
        }

        if self.dialog_focus_pending && self.overlay.read(cx).is_visible() {
            self.dialog_focus_pending = false;
            self.focus.get("hub.dlg", cx).focus(window, cx);
        }
        self.overlay.update(cx, |o, cx| {
            o.set_reduced_motion(self.reduced);
            if o.tick(window, cx) {
                animate = true;
            }
        });
        let visible = window.is_visible();
        self.last_render_animated = visible && animate;
        if visible && !self.reduced {
            self.flow_t = (self.flow_t + elapsed.min(0.05)) % 96.0;
        }
        if self.last_render_animated {
            self.ambient_wake = None;
            window.request_animation_frame();
        } else if visible && !self.reduced {
            self.schedule_ambient_frame(now, cx);
        } else {
            self.ambient_wake = None;
        }
    }
}

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick(window, cx);
        self.begin_artwork_frame(window);
        #[cfg(target_os = "windows")]
        if self.pending_video_backdrop.is_some() || self.backdrop_viewport.is_some() {
            self.update_video_backdrop(window, cx);
        }
        let desktop_visible = self.playback_exposes_desktop();
        let normal_desktop = self.hub_playback_exposes_desktop();
        if self.desktop_backdrop_applied != desktop_visible {
            let appearance = if desktop_visible {
                gpui::WindowBackgroundAppearance::Transparent
            } else {
                gpui::WindowBackgroundAppearance::Opaque
            };
            window.set_background_appearance(appearance);
            #[cfg(target_os = "windows")]
            crate::window_chrome::set_desktop_blur(window, desktop_visible);
            self.desktop_backdrop_applied = desktop_visible;
        }
        let palette = self.palette();
        self.immersive.set_reduced(self.reduced);
        let stage_phase = self.immersive.tick(window);
        #[cfg(target_os = "windows")]
        if self.caption_appearance != Some(self.theme_light) {
            crate::window_chrome::main_frame(window, palette, self.theme_light);
            self.caption_appearance = Some(self.theme_light);
        }
        #[cfg(target_os = "windows")]
        let video_covers_canvas = self.backdrop_image.is_some()
            && self.backdrop_path.as_deref().is_some_and(crate::video_backdrop::is_video);
        #[cfg(not(target_os = "windows"))]
        let video_covers_canvas = false;
        let mut root = div().id("forma-root").size_full().relative()
            .when(!desktop_visible, |root| root.bg(gpui::rgb(palette.canvas)))
            .track_focus(&self.immersive.stage_focus)
            .on_key_down(cx.listener(Self::handle_stage_key))
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, _, cx| {
                if this.immersive.wake() {
                    cx.notify();
                }
            }));
        let custom_media = self.backdrop_image.is_some() || video_covers_canvas;
        if !custom_media {
            let song_id = self.stage_song_id();
            let art = self.displayed_art_light();
            let cover = self.active_play_cover();
            let composition = self
                .stage_flow
                .composition()
                .unwrap_or_else(|| crate::lyric_backdrop::Composition::from_seed(song_id));
            let stage_el = self.stage_backdrop.render_stage_element(
                self.stage_backdrop_mode,
                song_id,
                composition,
                art,
                cover.as_ref(),
                self.theme_light,
                if self.reduced { 0.0 } else { self.flow_t },
                self.audio_envelope,
                self.reduced,
                stage_phase,
                gpui::px(0.0),
                window,
            );
            let rain_mode = matches!(
                self.stage_backdrop_mode,
                crate::lyric_backdrop::StageBackdropMode::NebbiaCover
                    | crate::lyric_backdrop::StageBackdropMode::NebbiaNight
            );
            // When desktop transparency is active, blend the dynamic stage backdrop
            // translucently over Windows Acrylic blur so both desktop depth and the
            // lyric backdrop stay continuously visible across every scene.
            let stage_alpha = if desktop_visible {
                let (base_a, imm_a) = if rain_mode {
                    (0.58f32, 0.72f32)
                } else if self.theme_light {
                    (0.50f32, 0.64f32)
                } else {
                    (0.56f32, 0.70f32)
                };
                base_a + (imm_a - base_a) * stage_phase
            } else {
                1.0
            };
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(stage_alpha)
                    .child(stage_el),
            );
            // Smooth Home-mode readability veil that melts away continuously as
            // `stage_phase` transitions 0 -> 1, avoiding any brightness jump.
            let home_veil_opacity = (1.0 - stage_phase).clamp(0.0, 1.0);
            if home_veil_opacity > 0.002 {
                let scrim_alpha = if desktop_visible {
                    if self.theme_light { 0x14 } else { 0x1c }
                } else if self.theme_light {
                    0x2c
                } else {
                    0x36
                };
                let scrim = (palette.canvas << 8) | scrim_alpha;
                root = root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(home_veil_opacity)
                        .bg(gpui::rgba(scrim)),
                );
            }
        } else {
            self.stage_backdrop.clear(window);
            if let Some(image) = self.backdrop_image.clone().filter(|_| !video_covers_canvas) {
                root = root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(if desktop_visible { 0.62 } else { 1.0 })
                        .child(
                            gpui::img(image)
                                .size_full()
                                .object_fit(gpui::ObjectFit::Cover),
                        ),
                );
            }
        }
        let normal = div().id("home-workspace")
            .absolute().inset_0()
            .flex()
            .flex_col()
            .size_full()
            .when(self.content_top > 0.0, |root| {
                #[cfg(target_os = "windows")]
                let root = root.child(crate::window_chrome::titlebar(window, palette, normal_desktop));
                root
            })
            .opacity(1.0 - stage_phase);
        if stage_phase < 1.0 {
            let hub = self.render_hub(window, cx);
            let dock = self.render_floating_dock(false, cx);
            root = root.child(normal
                .child(div().relative().w_full().flex_1().min_h_0().child(hub))
                .child(div().w_full().flex_none().h(gpui::px(crate::immersive::DOCK_RESERVE))
                    .flex().flex_col().justify_end().pb(gpui::px(crate::immersive::DOCK_BOTTOM)).child(dock)));
        }
        if stage_phase > 0.0 || self.immersive.enabled {
            root = root.child(div().id("immersive-workspace").absolute().inset_0().opacity(stage_phase).occlude()
                .child(self.render_immersive_scene(window, cx)));
        }
        let overlay_top = if self.immersive.stage_visible() { 0.0 } else { self.content_top };
        root = root
            .child(self.render_control_center(window, cx))
            .child(div().absolute().top(gpui::px(overlay_top)).bottom_0().left_0().right_0()
                .child(self.render_login(cx))
                .child(self.render_online_list(cx))
                .child(self.render_search(cx))
                .child(self.render_output_dialog(window, cx)));
        if self.toast.is_visible() {
            root = root.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(gpui::px(crate::immersive::DOCK_RESERVE + 8.0))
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
        root
    }
}

fn app_profile_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("APPDATA")
        .map(|appdata| PathBuf::from(appdata).join("forma-hifi"))
}

fn config_path() -> Option<PathBuf> {
    app_profile_dir().map(|dir| dir.join("library.txt"))
}

pub fn saved_library_dir() -> Option<PathBuf> {
    let path = config_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let dir = PathBuf::from(text.trim());
    if dir.as_os_str().is_empty() {
        None
    } else {
        Some(dir)
    }
}

struct Settings {
    audio_output: forma_audio::OutputPreferences,
    lyric_style: crate::lyrics_page::LyricStyle,
    stage_backdrop_mode: crate::lyric_backdrop::StageBackdropMode,
    show_translation: bool,
    show_romanization: bool,
    word_reveal: bool,
    backdrop: Option<PathBuf>,
    desktop_backdrop: bool,
    video_backdrop_save_resources: bool,
    desktop_lyrics_backing: bool,
    desktop_lyrics_topmost: bool,
    desktop_lyrics_two_line: bool,
    desktop_lyrics_font_scale: f32,
    desktop_lyrics_theme: crate::desktop_lyrics::DesktopLyricsTheme,
    light: bool,
    material: AetherPreset,
    reduced: bool,
    volume: f32,
    quality: netease::Quality,
    shuffle: bool,
    repeat: RepeatMode,
    dsp: forma_audio::DspConfig,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            audio_output: forma_audio::OutputPreferences {
                mode: if std::env::var("FORMA_EXCLUSIVE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
                    forma_audio::OutputMode::Exclusive
                } else { forma_audio::OutputMode::Shared },
                device_id: None,
            },
            backdrop: None,
            desktop_backdrop: false,
            video_backdrop_save_resources: false,
            desktop_lyrics_backing: false,
            desktop_lyrics_topmost: true,
            desktop_lyrics_two_line: true,
            desktop_lyrics_font_scale: 1.0,
            desktop_lyrics_theme: crate::desktop_lyrics::DesktopLyricsTheme::default(),
            lyric_style: Default::default(),
            stage_backdrop_mode: Default::default(),
            show_translation: true,
            show_romanization: false,
            word_reveal: true,
            light: true,
            material: AetherPreset::Clear,
            reduced: false,
            volume: 1.0,
            quality: netease::Quality::Lossless,
            shuffle: false,
            repeat: RepeatMode::Off,
            dsp: forma_audio::DspConfig::default(),
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    app_profile_dir().map(|dir| dir.join("settings.txt"))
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

fn load_settings() -> Settings {
    let mut s = Settings::default();
    let Some(path) = settings_path() else { return s };
    let Ok(text) = std::fs::read_to_string(path) else { return s };
    for line in text.lines() {
        let mut it = line.splitn(2, '=');
        let (Some(k), Some(v)) = (it.next(), it.next()) else {
            continue;
        };
        match k.trim() {
            "audio_device" if !v.is_empty() => s.audio_output.device_id = Some(v.into()),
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
            "video_backdrop_save_resources" => s.video_backdrop_save_resources = v.trim() == "1",
            "desktop_lyrics_backing" => s.desktop_lyrics_backing = v.trim() == "1",
            "desktop_lyrics_topmost" => s.desktop_lyrics_topmost = v.trim() != "0",
            "desktop_lyrics_two_line" => s.desktop_lyrics_two_line = v.trim() != "0",
            "desktop_lyrics_font_scale" => {
                s.desktop_lyrics_font_scale = v.trim().parse::<f32>().unwrap_or(1.0).clamp(0.7, 1.5);
            }
            "desktop_lyrics_theme" => {
                s.desktop_lyrics_theme = crate::desktop_lyrics::DesktopLyricsTheme::from_id(v.trim());
            }
            "lyric_style" => {
                s.lyric_style = crate::lyrics_page::LyricStyle::ALL.into_iter()
                    .find(|style| style.id() == v.trim()).unwrap_or_default();
            }
            "stage_backdrop" => {
                s.stage_backdrop_mode = crate::lyric_backdrop::StageBackdropMode::from_id(v.trim());
            }
            "lyric_translation" => s.show_translation = v.trim() != "0",
            "lyric_romanization" => s.show_romanization = v.trim() == "1",
            "lyric_word_reveal" => s.word_reveal = v.trim() != "0",
            "theme" => s.light = v.trim() != "dark",
            "material" => {
                if let Some(preset) = AetherPreset::all().into_iter().find(|preset| preset.label() == v.trim()) {
                    s.material = preset;
                }
            }
            "flow" => s.reduced = v.trim() == "off",
            "volume" => s.volume = v.trim().parse::<f32>().unwrap_or(1.0).clamp(0.0, 1.0),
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
            "dsp_preamp" => s.dsp.preamp_db = v.trim().parse::<f32>().unwrap_or(0.0).clamp(-24.0, 12.0),
            "dsp_preset" if !v.trim().is_empty() => s.dsp.peq_preset_name = v.trim().to_owned(),
            "dsp_bands" if !v.trim().is_empty() => s.dsp.bands = forma_audio::DspConfig::decode_bands(v.trim()),
            "dsp_crossfeed" => s.dsp.crossfeed = forma_audio::CrossfeedMode::from_id(v.trim()),
            "dsp_rg" => s.dsp.replay_gain = forma_audio::ReplayGainMode::from_id(v.trim()),
            "dsp_rg_clip" => s.dsp.rg_prevent_clipping = v.trim() != "0",
            "dsp_dsd" => s.dsp.dsd_mode = forma_audio::DsdMode::from_id(v.trim()),
            _ => {}
        }
    }
    s
}

impl AppState {
    pub(crate) fn save_settings(&self) {
        self.write_settings(false);
    }

    pub(crate) fn flush_settings(&self) {
        self.write_settings(true);
    }

    fn write_settings(&self, wait_for_write: bool) {
        static WRITER: OrderedStateWriter = OrderedStateWriter::new();
        static LAST_SAVED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        if let Some(path) = settings_path() {
            let text = format!(
                "theme={}\nflow={}\nvolume={:.3}\nquality={}\nshuffle={}\nrepeat={}\nmaterial={}\nlyric_style={}\nstage_backdrop={}\nlyric_translation={}\nlyric_romanization={}\nlyric_word_reveal={}\nbackdrop={}\ndesktop_backdrop={}\nvideo_backdrop_save_resources={}\ndesktop_lyrics_backing={}\ndesktop_lyrics_topmost={}\ndesktop_lyrics_two_line={}\ndesktop_lyrics_font_scale={:.2}\ndesktop_lyrics_theme={}\naudio_mode={}\naudio_device={}\ndsp_peq_enabled={}\ndsp_preamp={:.2}\ndsp_preset={}\ndsp_bands={}\ndsp_crossfeed={}\ndsp_rg={}\ndsp_rg_clip={}\ndsp_dsd={}\n",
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
                self.material.label(),
                self.lyric_style.id(),
                self.stage_backdrop_mode.id(),
                u8::from(self.show_translation),
                u8::from(self.show_romanization),
                u8::from(self.word_reveal),
                self.backdrop_path.as_deref().unwrap_or(std::path::Path::new("")).display(),
                u8::from(self.desktop_backdrop),
                u8::from(self.video_backdrop_save_resources),
                u8::from(self.desktop_lyrics_backing),
                u8::from(self.desktop_lyrics_topmost),
                u8::from(self.desktop_lyrics_two_line),
                self.desktop_lyrics_font_scale.clamp(0.7, 1.5),
                self.desktop_lyrics_theme.id(),
                if self.audio_output.mode == forma_audio::OutputMode::Exclusive { "exclusive" } else { "shared" },
                self.audio_output.device_id.as_deref().unwrap_or_default(),
                u8::from(self.dsp.peq_enabled),
                self.dsp.preamp_db,
                self.dsp.peq_preset_name,
                self.dsp.encode_bands(),
                self.dsp.crossfeed.id(),
                self.dsp.replay_gain.id(),
                u8::from(self.dsp.rg_prevent_clipping),
                self.dsp.dsd_mode.id(),
            );
            {
                let mut saved = LAST_SAVED.lock().unwrap_or_else(|e| e.into_inner());
                if !wait_for_write && saved.as_deref() == Some(text.as_str()) {
                    return;
                }
                *saved = Some(text.clone());
            }
            WRITER.write(path, text, wait_for_write);
        }
    }

    fn pick_shuffle(&self, cur: usize, len: usize) -> usize {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(7);
        let mut n = seed % len.max(1);
        if n == cur {
            n = (n + 1) % len.max(1);
        }
        n
    }

    fn next_automatic_index(&mut self, current: usize, len: usize) -> Option<usize> {
        if current >= len { return None; }
        if self.repeat == RepeatMode::One { return Some(current); }
        if !self.shuffle {
            return self.sequential_next_index(current, len);
        }

        self.shuffle_played.insert(current);
        if self.shuffle_played.len() >= len {
            if self.repeat == RepeatMode::Off { return None; }
            self.shuffle_played.clear();
            if len == 1 { return Some(current); }
            // Start a fresh pass away from the previous song, which stays eligible later.
            return Some(self.pick_shuffle(current, len));
        }
        let first = self.pick_shuffle(current, len);
        (first..len).chain(0..first).find(|index| !self.shuffle_played.contains(index))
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
        if self.shuffle && delta != 0 {
            return Some(self.pick_shuffle(cur, len));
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

fn save_last_session(path: &std::path::Path, pos: f64, wait_for_write: bool) {
    static WRITER: OrderedStateWriter = OrderedStateWriter::new();
    if let Some(file) = last_session_path() {
        let pos = if pos.is_finite() { pos.max(0.0) } else { 0.0 };
        let text = format!("{}\n{:.3}", absolute_session_path(path).display(), pos);
        WRITER.write(file, text, wait_for_write);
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
        use std::io::Write;
        use std::sync::atomic::Ordering;
        let generation = self.latest.fetch_add(1, Ordering::Release) + 1;
        let write = move || {
            let _guard = self.serial.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if self.latest.load(Ordering::Acquire) != generation { return; }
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

fn load_last_session() -> Option<(PathBuf, f64)> {
    let file = last_session_path()?;
    let text = std::fs::read_to_string(file).ok()?;
    let mut lines = text.lines();
    let path = PathBuf::from(lines.next()?.trim());
    let pos = lines.next().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
    if path.as_os_str().is_empty() {
        None
    } else {
        Some((path, pos))
    }
}

fn save_library_dir(dir: &std::path::Path) {
    if let Some(path) = config_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, dir.to_string_lossy().as_bytes());
    }
}

#[cfg(test)]
mod tests {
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
    }

    #[gpui::test]
    fn home_and_immersive_docks_have_distinct_focus_during_fade(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |state, _| {
            assert!(state.immersive.dock_focus(false) != state.immersive.dock_focus(true));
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
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            s.tracks = forma_library::scan(&testlib());
            let i = s.tracks.iter().position(|t| t.title == "慢速城").unwrap();
            s.play_index(i, cx);
        });
        let mut snap = app.update(cx, |s, _| s.engine.snapshot());
        for _ in 0..100 {
            if snap.playing && snap.track.ends_with("02 - 林岸 - 慢速城.flac") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            snap = app.update(cx, |s, _| s.engine.snapshot());
        }
        assert!(snap.playing);
        assert!(snap.track.ends_with("02 - 林岸 - 慢速城.flac"));
        assert_eq!(
            app.update(cx, |s, _| s.selected.map(|i| s.tracks[i].title.clone())),
            Some("慢速城".to_string())
        );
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
}

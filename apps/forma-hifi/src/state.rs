//! App state: engine handle, library, hub camera/expansion, theme.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use forma_audio::{Command, Engine, Snapshot};
use forma_library::scan;
use forma_ui::{
    AetherPreset, ControlMetrics, ControlPalette, FocusBank, MorphLayout, MotionPreset,
    MotionValue, OverlayState,
    ScrollModel, SearchInput, SpatialCanvas,
};
use gpui::{div, prelude::*, Context, Entity, FocusHandle, Render, RenderImage, Window};

use std::sync::Arc;

use crate::hub::{self, Expansion, LibKind};
use crate::netease;
use crate::lyrics_page::{self, LyricStage};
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
    pub provider: Option<String>,
    pub id: Option<String>,
}

fn lyrics_from_online(
    lines: Vec<netease::OnlineLyricLine>,
    word_timed: bool,
) -> lyrics_page::LoadedLyrics {
    lyrics_page::LoadedLyrics {
        word_timed,
        lines: lines
            .into_iter()
            .map(|l| {
                let mut words: Vec<(f64, f64, String)> = l
                    .words
                    .into_iter()
                    .map(|w| (w.start, w.end, w.text))
                    .collect();
                if words.is_empty() {
                    words.push((l.start, l.end, l.text.clone()));
                }
                lyrics_page::LoadedLine {
                    start: l.start,
                    end: l.end,
                    text: l.text,
                    words,
                    translation: l.translation,
                    romanization: l.romanization,
                    background: l
                        .background
                        .into_iter()
                        .map(|w| (w.start, w.end, w.text))
                        .collect(),
                    is_chorus: l.is_chorus,
                }
            })
            .collect(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope { All, Local, Online }

pub const NEUTRAL_ART_LIGHT: [u32; 3] = [0x737373, 0x929292, 0xc4c4c4];

type CoverKey = (*const u8, u32, u32);
type CoverCache = HashMap<CoverKey, (Arc<RenderImage>, u64)>;
const COVER_CACHE_LIMIT: usize = 80;

pub struct AppState {
    pub engine: Engine,
    pub tracks: Vec<forma_library::Track>,
    pub album_shelf: Arc<Vec<hub::AlbumGroup>>,
    pub scan_rx: Option<mpsc::Receiver<Vec<forma_library::Track>>>,
    pub selected: Option<usize>,
    pub theme_light: bool,
    pub backdrop_path: Option<PathBuf>,
    pub backdrop_image: Option<Arc<RenderImage>>,
    pub backdrop_error: Option<String>,
    pub desktop_backdrop: bool,
    desktop_backdrop_applied: bool,
    backdrop_generation: u64,
    #[cfg(target_os = "windows")]
    backdrop_video_task: Option<gpui::Task<()>>,
    #[cfg(target_os = "windows")]
    pending_video_backdrop: Option<PathBuf>,
    #[cfg(target_os = "windows")]
    backdrop_viewport: Option<tokio::sync::watch::Sender<(u32, u32)>>,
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
    pub tap: Vec<f32>,
    pub lyrics_view: bool,
    /// Cover ↔ lyrics crossfade (0 = cover, 1 = lyrics).
    pub lyrics_mix: MotionValue,
    pub lyric: Option<LyricStage>,
    pub progress_drag: Rc<Cell<bool>>,
    pub compact_seek_preview: Rc<Cell<Option<f32>>>,
    pub full_seek_preview: Rc<Cell<Option<f32>>>,
    seek_intent: Option<(f32, Instant)>,
    pub volume_drag: Rc<Cell<bool>>,
    pub last: Instant,
    frame_cadence: f32,
    pub library_dir: PathBuf,
    pub vw: f32,
    pub vh: f32,
    pub flow_t: f32,
    cover_cache: RefCell<CoverCache>,
    cover_generation: u64,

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
    pub album_tracks_scroll: gpui::ScrollHandle,
    pub album_wheel_close: Option<Instant>,
    pub hub_shelf_scroll: gpui::ScrollHandle,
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
    pub advance_guard: bool,
    pub pending_online: Option<netease::OnlineSong>,
    playback_generation: u64,
    active_online_request: Option<u64>,
    pub online_play_error: Option<String>,
    pub lyrics_pending: bool,
    pub show_translation: bool,
    pub show_romanization: bool,
    pub word_reveal: bool,
    pub play_settings_open: bool,
    pub settings_open: bool,
    pub restored_session: bool,
    pub last_save: Instant,
    pub current_title: String,
    pub lyric_browse: Option<(f32, Instant)>,
    pub lyric_style: crate::lyrics_page::LyricStyle,
    pub song_palette: [u32; 3],
    pub art_light_from: [u32; 3],
    pub art_light_to: [u32; 3],
    pub art_light_mix: MotionValue,
    pub stage_seed_from: u64,
    pub stage_seed_to: u64,
    pub search_input: Entity<SearchInput>,
    pub search: String,
    pub search_open: bool,
    pub page_origin_camera: Option<([f32; 2], f32)>,
    pub search_anchors: [Rc<Cell<[f32; 4]>>; 2],
    pub search_from_library: bool,
    pub search_mix: MotionValue,
    pub result_mix: MotionValue,
    pub online_result_mix: MotionValue,
    pub result_query: String,
    search_update_pending: bool,
    pub search_focus_pending: bool,
    pub hub_focus_pending: bool,
    pub album_downloading: bool,
    pub album_download_status: String,
    pub search_online: Vec<netease::OnlineSong>,
    pub search_local: Vec<usize>,
    pub search_scope: SearchScope,
    pub search_selected: usize,
    pub search_scroll: gpui::ScrollHandle,
    pub search_loading: bool,
    pub search_error: Option<String>,
    search_generation: u64,
    search_debounce: Option<gpui::Task<()>>,
    search_index: Vec<String>,
    pub now_online: Option<NowPlaying>,
    /// Requested online audio level and the level actually served.
    pub online_quality: netease::Quality,
    pub now_quality: String,
    pub shuffle: bool,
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
    pub fn new(cx: &mut Context<Self>, library_dir: PathBuf) -> Self {
        #[cfg(windows)]
        let engine = Engine::spawn(|| Box::new(forma_audio::wasapi_sink::WasapiSink::new()));
        #[cfg(not(windows))]
        let engine = Engine::spawn(|| Box::new(forma_audio::NullSink::new()));

        let netease = Some(netease::spawn(library_dir.join(".forma-online")));
        let cfg = load_settings();
        engine.command(Command::Volume(cfg.volume));
        engine.configure_output(cfg.audio_output.clone());

        let (tx, rx) = mpsc::channel();
        let dir = library_dir.clone();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&dir));
        });

        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(Duration::from_millis(45)).await;
                let now = Instant::now();
                let elapsed = now.duration_since(last).as_secs_f32();
                last = now;
                if this.update(cx, |state, cx| {
                    state.pump_netease(elapsed, cx);
                    if state.scan_rx.is_some() || (!state.snap.playing && state.engine.snapshot().playing) {
                        cx.notify();
                    }
                }).is_err() {
                    break;
                }
            }
        }).detach();

        let snap = engine.snapshot();
        let slots = hub::MAX_SLOTS;
        let mut state = Self {
            engine,
            audio_output: cfg.audio_output.clone(),
            output_devices: Vec::new(),
            output_list_loading: false,
            output_list_error: None,
            tracks: Vec::new(),
            album_shelf: Arc::default(),
            scan_rx: Some(rx),
            selected: None,
            theme_light: cfg.light,
            backdrop_path: cfg.backdrop.clone(),
            backdrop_image: None,
            backdrop_error: None,
            desktop_backdrop: cfg!(windows) && cfg.desktop_backdrop,
            desktop_backdrop_applied: false,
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
            tap: Vec::new(),
            lyrics_view: false,
            lyrics_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            lyric: None,
            progress_drag: Rc::new(Cell::new(false)),
            compact_seek_preview: Rc::new(Cell::new(None)),
            full_seek_preview: Rc::new(Cell::new(None)),
            seek_intent: None,
            volume_drag: Rc::new(Cell::new(false)),
            last: Instant::now(),
            frame_cadence: 1.0 / 60.0,
            library_dir,
            vw: 1200.0,
            vh: 700.0,
            flow_t: 0.0,
            cover_cache: RefCell::new(HashMap::new()),
            cover_generation: 0,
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
            album_tracks_scroll: gpui::ScrollHandle::new(),
            album_wheel_close: None,
            hub_shelf_scroll: gpui::ScrollHandle::new(),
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
            advance_guard: false,
            pending_online: None,
            playback_generation: 0,
            active_online_request: None,
            online_play_error: None,
            lyrics_pending: false,
            show_translation: true,
            show_romanization: false,
            word_reveal: true,
            play_settings_open: false,
            settings_open: false,
            restored_session: false,
            last_save: Instant::now(),
            current_title: String::new(),
            lyric_browse: None,
            lyric_style: cfg.lyric_style,
            song_palette: NEUTRAL_ART_LIGHT,
            art_light_from: NEUTRAL_ART_LIGHT,
            art_light_to: NEUTRAL_ART_LIGHT,
            stage_seed_from: 0,
            stage_seed_to: 0,
            art_light_mix: MotionValue::new(1.0, MotionPreset::Natural).with_bounded_spring(),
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
            search_anchors: std::array::from_fn(|_| Rc::new(Cell::new([36.0, 20.0, 112.0, 32.0]))),
            search_from_library: false,
            search_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            result_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            online_result_mix: MotionValue::new(0.0, MotionPreset::Focus).with_bounded_spring(),
            result_query: String::new(),
            search_update_pending: false,
            search_focus_pending: false,
            hub_focus_pending: false,
            album_downloading: false,
            album_download_status: String::new(),
            search_online: Vec::new(),
            search_local: Vec::new(),
            search_scope: SearchScope::All,
            search_selected: 0,
            search_scroll: gpui::ScrollHandle::new(),
            search_loading: false,
            search_error: None,
            search_generation: 0,
            search_debounce: None,
            search_index: Vec::new(),
            now_online: None,
            online_quality: cfg.quality,
            now_quality: String::new(),
            shuffle: cfg.shuffle,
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
        if !state.desktop_backdrop && let Some(path) = state.backdrop_path.clone() {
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
        cx.notify();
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
                    state.desktop_backdrop = false;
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
    fn update_video_backdrop(&mut self, window: &Window, cx: &mut Context<Self>) {
        let logical = window.viewport_size();
        let dpr = window.scale_factor();
        let viewport = (
            (f32::from(logical.width) * dpr).round() as u32,
            (f32::from(logical.height) * dpr).round() as u32,
        );
        if viewport.0 == 0 || viewport.1 == 0 {
            return;
        }
        if let Some(sender) = &self.backdrop_viewport {
            sender.send_if_modified(|size| {
                if *size == viewport {
                    return false;
                }
                *size = viewport;
                true
            });
        }
        let Some(path) = self.pending_video_backdrop.take() else { return; };
        let generation = self.backdrop_generation;
        let (sender, size) = tokio::sync::watch::channel(viewport);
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
                            if let Some(old) = state.backdrop_image.replace(image) {
                                cx.drop_image(old, None);
                            }
                            if first {
                                first = false;
                                state.backdrop_path = Some(path.clone());
                                state.desktop_backdrop = false;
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
                let _ = this.update_in(cx, |state, _, cx| state.load_backdrop(path, cx));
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
        if self.desktop_backdrop {
            self.release_backdrop(cx);
        } else if let Some(path) = self.backdrop_path.clone() {
            self.load_backdrop(path, cx);
        }
        self.save_settings();
        cx.notify();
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
        self.send_play(song, true, cx);
    }

    fn send_play(&mut self, song: netease::OnlineSong, open_player: bool, cx: &mut Context<Self>) {
        self.playback_generation = self.playback_generation.wrapping_add(1);
        let request = self.playback_generation;
        let sent = self.netease.as_ref().is_some_and(|worker| worker.playback.send(
            netease::PlaybackRequest { request, song: song.clone(), quality: self.online_quality },
        ).is_ok());
        self.online_play_error = (!sent).then(|| "在线播放服务不可用".into());
        if sent {
            self.active_online_request = Some(request);
            self.pending_online = Some(song.clone());
            self.online_status = format!("正在获取音频：{}", song.title);
            self.lyrics_pending = true;
            self.lyric = None;
            self.lyric_browse = None;
            if let Some(image) = self.online_covers.remove("now") {
                cx.drop_image(image, None);
            }
            self.song_palette = NEUTRAL_ART_LIGHT;
            self.compact_seek_preview.set(None);
            self.full_seek_preview.set(None);
            self.seek_intent = None;
        }
        if open_player {
            self.goto_play_room(cx);
        }
        cx.notify();
    }

    fn restore_last_session(&mut self, cx: &mut Context<Self>) {
        let Some((path, pos)) = load_last_session() else { return };
        let target = absolute_session_path(&path);
        let index = self
            .tracks
            .iter()
            .position(|t| same_track(&t.path, &target))
            .or_else(|| {
                // Relative and absolute spellings of the same file, or a moved
                // library: fall back to a unique filename match.
                let name = target.file_name().or_else(|| path.file_name())?;
                let mut hits = self
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.path.file_name() == Some(name));
                let (i, _) = hits.next()?;
                if hits.next().is_none() { Some(i) } else { None }
            });
        let Some(i) = index else { return };
        let t = &self.tracks[i];
        self.selected = Some(i);
        self.pending_online = None;
        self.active_online_request = None;
        self.online_play_error = None;
        self.lyrics_pending = false;
        self.lyric_browse = None;
        self.compact_seek_preview.set(None);
        self.full_seek_preview.set(None);
        self.seek_intent = None;
        self.now_online = None;
        self.online_queue.clear();
        self.online_queue_pos = 0;
        self.now_quality.clear();
        self.current_title = t.title.clone();
        if let Some(cover) = &t.cover {
            self.song_palette =
                crate::visual::palette_from_rgba(&cover.rgba, cover.width, cover.height);
        }
        self.lyric_browse = None;
        self.lyric = forma_library::lyrics_source(&t.path)
            .map(|source| lyrics_page::load(&source))
            .filter(|loaded| !loaded.lines.is_empty())
            .map(LyricStage::new);
        // Load the track paused at the saved position: pressing play resumes it.
        self.engine.command(Command::Play(t.path.clone()));
        self.engine.command(Command::Pause);
        if pos > 0.5 {
            self.engine.command(Command::Seek(pos));
        }
        cx.notify();
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        self.toggle_play_in(true, cx);
    }

    pub(crate) fn toggle_play_in(&mut self, open_player: bool, cx: &mut Context<Self>) {
        if self.snap.playing {
            self.engine.command(Command::Pause);
        } else if self.snap.ended {
            if let Some(i) = self.selected {
                self.play_index_in(i, open_player, cx);
            } else if !self.tracks.is_empty() {
                self.play_index_in(0, open_player, cx);
            }
        } else if self.selected.is_some() || self.now_online.is_some() {
            self.engine.command(Command::Resume);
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
        if !self.search_open {
            self.search_from_library = library;
            self.search_scope = if library { SearchScope::Local } else { SearchScope::All };
            self.search_open = true;
            self.search_focus_pending = true;
            self.search_changed(cx);
        }
    }

    pub fn close_search(&mut self, cx: &mut Context<Self>) {
        self.search_update_pending = false;
        self.search_open = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_debounce = None;
        self.search_loading = false;
        self.hub_focus_pending = true;
        cx.notify();
    }

    pub fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.search_generation = self.search_generation.wrapping_add(1);
        self.search_debounce = None;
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
        self.search_selected = 0;
        self.search_scroll.set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.search_loading = false;
        self.search_error = None;
        let query = self.search.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.is_empty() {
            cx.notify();
            return;
        }

        if self.search_scope != SearchScope::Online {
            let normalized = query.to_lowercase();
            let terms: Vec<_> = normalized.split_whitespace().collect();
            self.search_local = self.search_index.iter().enumerate()
                .filter(|(_, index)| terms.iter().all(|term| index.contains(term)))
                .map(|(index, _)| index)
                .collect();
            let tracks = &self.tracks;
            self.search_local.sort_by_cached_key(|&index| {
                let title = tracks[index].title.to_lowercase();
                if title == normalized { 0 } else if title.starts_with(&normalized) { 1 }
                else if title.contains(&normalized) { 2 } else { 3 }
            });
            self.search_local.truncate(48);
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

    pub(crate) fn step_search_result(&mut self, direction: isize, cx: &mut Context<Self>) {
        let local = self.search_local.len();
        let len = local + self.search_online.len();
        if len == 0 || self.search_update_pending { return; }
        let next = (self.search_selected as isize + direction).rem_euclid(len as isize) as usize;
        self.search_selected = next;
        let headers = usize::from(local > 0) + usize::from(next >= local);
        self.search_scroll.scroll_to_item(next + headers);
        cx.notify();
    }

    pub fn download_online_album(&mut self, id: String, cx: &mut Context<Self>) {
        if self.album_downloading || !self.search_open || self.search_update_pending { return; }
        let req = netease::Req::DownloadAlbum { id, library: self.library_dir.clone(), quality: self.online_quality };
        self.album_downloading = self.netease.as_ref().is_some_and(|w| w.tx.send(req).is_ok());
        self.album_download_status = if self.album_downloading { "正在获取专辑信息…" } else { "网易云暂不可用" }.into();
        cx.notify();
    }

    pub(crate) fn choose_search_result(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.search_open || self.search_update_pending { return; }
        if let Some(&track) = self.search_local.get(index) {
            self.close_search(cx);
            self.play_index(track, cx);
        } else if let Some(song) = index.checked_sub(self.search_local.len())
            .and_then(|index| self.search_online.get(index)).cloned()
        {
            self.close_search(cx);
            self.play_online(song, cx);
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

    /// Ask the worker for the online song's lyrics when they are missing.
    pub fn request_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.lyric.is_some() || self.lyrics_pending || self.pending_online.is_some() {
            return;
        }
        let Some(request) = self.active_online_request else { return };
        let Some(now) = &self.now_online else { return };
        let (Some(provider), Some(id)) = (now.provider.clone(), now.id.clone()) else {
            return;
        };
        if let Some(w) = &self.netease {
            let _ = w.tx.send(netease::Req::Lyrics(request, netease::OnlineSong {
                provider,
                id,
                title: now.title.clone(),
                artist: now.artist.clone(),
                album: String::new(),
                album_id: None,
                duration: 0.0,
                cover_url: None,
            }));
            self.lyrics_pending = true;
            cx.notify();
        }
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
                    self.online_covers.retain(|key, image| {
                        let keep = key == "now" || lists.iter().any(|item| &item.cover_key == key);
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
                    self.online_open = false;
                    self.online_sel = None;
                    self.online_scroll =
                        ScrollModel::new(320.0, self.online_songs.len() as f32 * 40.0);
                    self.online_scroll.scroll_to(0.0);
                    self.online_status = "点击歌曲开始播放".into();
                }
                netease::Evt::Lyrics { request, key, word_timed, lines } => {
                    let is_current = match request {
                        Some(request) => self.active_online_request == Some(request),
                        None => self.pending_online.is_none() && self.now_online.is_none() && key == self.current_title,
                    };
                    if is_current {
                        self.lyrics_pending = false;
                        let loaded = lyrics_from_online(lines, word_timed);
                        self.lyric = if loaded.lines.is_empty() {
                            None
                        } else {
                            Some(LyricStage::new(loaded))
                        };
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
                netease::Evt::Cover { key, path } => {
                    if let Some(img) = crate::visual::load_cover_file(&path) {
                        if let Some(previous) = self.online_covers.insert(key, img) {
                            cx.drop_image(previous, None);
                        }
                    }
                }
                netease::Evt::PlaybackCover { request, path } => {
                    if self.active_online_request == Some(request) {
                        if let Some((image, palette)) = crate::visual::load_cover_file_palette(&path) {
                            self.song_palette = palette;
                            if let Some(previous) = self.online_covers.insert("now".into(), image) {
                                cx.drop_image(previous, None);
                            }
                        }
                    }
                }
                netease::Evt::PlaybackError { request, message } => {
                    if self.active_online_request == Some(request) {
                        self.active_online_request = None;
                        self.pending_online = None;
                        self.lyrics_pending = false;
                        self.lyric = None;
                        self.online_play_error = Some(message.clone());
                        self.online_status = message;
                    }
                }
                netease::Evt::AudioReady { request, path, title, artist, quality, preview, provider, id } => {
                    if self.active_online_request != Some(request) {
                        continue;
                    }
                    self.pending_online = None;
                    self.online_play_error = None;
                    self.current_title = title.clone();
                    self.engine.command(Command::Play(path));
                    self.selected = None;
                    self.now_quality = quality;
                    self.now_online = Some(NowPlaying {
                        title: title.clone(),
                        artist,
                        provider: Some(provider),
                        id: Some(id),
                    });
                    self.online_open = false;
                    self.online_status = if preview {
                        format!("正在播放 {title} · 试听片段（需会员或版权受限）")
                    } else {
                        format!("正在播放 {title}")
                    };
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
        let dir = self.library_dir.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&dir));
        });
        self.scan_rx = Some(rx);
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
                    this.update_in(cx, |state, _window, cx| state.set_library_dir(dir, cx))
                        .ok();
                }
            }
        })
        .detach();
    }

    pub fn palette(&self) -> ControlPalette {
        base_palette(self.theme_light)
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

    pub fn cover_of(&self, i: usize) -> Option<Arc<RenderImage>> {
        let cover = self.tracks.get(i)?.cover.as_ref()?;
        let key = (cover.rgba.as_ptr(), cover.width, cover.height);
        let mut cache = self.cover_cache.borrow_mut();
        let (image, last_used) = cache.entry(key)
            .or_insert_with(|| (crate::visual::cover_image(cover), self.cover_generation));
        *last_used = self.cover_generation;
        Some(image.clone())
    }

    fn prune_cover_cache(&mut self, window: &mut Window) {
        self.cover_generation += 1;
        let cache = self.cover_cache.get_mut();
        if cache.len() <= COVER_CACHE_LIMIT {
            return;
        }
        let mut inactive: Vec<_> = cache.iter()
            .filter(|(_, (_, last_used))| self.cover_generation.saturating_sub(*last_used) > 1)
            .map(|(key, (_, last_used))| (*key, *last_used))
            .collect();
        inactive.sort_unstable_by_key(|(_, last_used)| *last_used);
        for (key, _) in inactive.into_iter().take(cache.len() - COVER_CACHE_LIMIT) {
            if let Some((image, _)) = cache.remove(&key) {
                let _ = window.drop_image(image);
            }
        }
    }

    /// Space-local size of the hub viewport.
    pub fn space_size(&self) -> (f32, f32) {
        (
            (self.vw - hub::SPACE_INSET * 2.0).max(320.0),
            (self.vh - hub::SPACE_INSET * 2.0).max(240.0),
        )
    }

    pub fn play_index(&mut self, i: usize, cx: &mut Context<Self>) {
        self.play_index_in(i, true, cx);
    }

    pub(crate) fn play_index_in(&mut self, i: usize, open_player: bool, cx: &mut Context<Self>) {
        if i >= self.tracks.len() {
            return;
        }
        let (title, artist) = (self.tracks[i].title.clone(), self.tracks[i].artist.clone());
        self.engine.command(Command::Play(self.tracks[i].path.clone()));
        self.selected = Some(i);
        self.pending_online = None;
        self.active_online_request = None;
        self.online_play_error = None;
        self.lyrics_pending = false;
        self.online_queue.clear();
        self.online_queue_pos = 0;
        self.lyric_browse = None;
        self.compact_seek_preview.set(None);
        self.full_seek_preview.set(None);
        self.seek_intent = None;
        self.now_online = None;
        self.now_quality.clear();
        self.online_status.clear();
        self.current_title = title.clone();
        save_last_session(&self.tracks[i].path, 0.0);
        self.song_palette = self.tracks[i].cover.as_ref().map_or(NEUTRAL_ART_LIGHT, |cover| {
            crate::visual::palette_from_rgba(&cover.rgba, cover.width, cover.height)
        });
        self.lyric_browse = None;
        self.lyric = forma_library::lyrics_source(&self.tracks[i].path)
            .map(|source| lyrics_page::load(&source))
            .filter(|loaded| !loaded.lines.is_empty())
            .map(LyricStage::new);
        if open_player {
            self.goto_play_room(cx);
        }
        if self.lyric.is_none() {
            // Folia's remote-lyrics behaviour: match the local song online.
            if let Some(w) = &self.netease {
                let _ = w.tx.send(netease::Req::RemoteLyrics {
                    title: title.clone(),
                    artist: artist.clone(),
                });
                self.lyrics_pending = true;
            }
        }
        cx.notify();
    }

    pub(crate) fn lyric_time(&self) -> f64 {
        if self.pending_online.is_some() ||
            (self.now_online.is_none() && self.current_track().is_some_and(|t| t.path != self.snap.track)) {
            return 0.0;
        }
        self.seek_intent.map_or(self.snap.position, |(position, _)| f64::from(position))
    }

    pub(crate) fn commit_seek(&mut self, value: f32, cx: &mut Context<Self>) {
        self.lyric_browse = None;
        self.compact_seek_preview.set(None);
        self.full_seek_preview.set(None);
        self.seek_intent = Some((value, Instant::now()));
        self.playhead.jump_to(value);
        self.engine.command(Command::Seek(f64::from(value)));
        cx.notify();
    }

    pub fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prune_cover_cache(window);
        let vs = window.viewport_size();
        self.vw = f32::from(vs.width);
        self.vh = f32::from(vs.height);
        if self.search_focus_pending && self.search_open {
            self.search_focus_pending = false;
            let fh = self.search_input.read(cx).focus_handle(cx);
            fh.focus(window, cx);
        }
        if self.hub_focus_pending && !self.search_open {
            self.hub_focus_pending = false;
            self.hub_focus.focus(window, cx);
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f32();
        // After a pause, reuse the recent active cadence. A fixed 1/45 cap is
        // four frames on a 180 Hz display, so the first step would move the
        // card tens of pixels at once and read as a jolt.
        let stalled = elapsed > 0.05;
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
        if self.lyric_browse.is_some() && !self.snap.playing {
            window.request_animation_frame();
        }

        self.search_mix.retarget(if self.search_open { 1.0 } else { 0.0 });
        for motion in [&mut self.search_mix, &mut self.result_mix, &mut self.online_result_mix] {
            motion.set_reduced(self.reduced);
            if motion.step(dt) { window.request_animation_frame(); }
        }
        if self.search_update_pending {
            // Fade the old results within 80 ms, including when typing continuously.
            let remaining = (self.result_mix.value() - dt / 0.08).max(0.0);
            self.result_mix.jump_to(remaining);
            if remaining == 0.0 || self.reduced { self.commit_search(cx); }
            window.request_animation_frame();
        }
        if !self.reduced && window.is_window_active() {
            self.flow_t = (self.flow_t + elapsed.min(0.05)) % 96.0;
            window.request_animation_frame();
        }
        if self.hub_tick(dt, cx) {
            window.request_animation_frame();
        }

        self.snap = self.engine.snapshot();
        if !window.is_window_active() {
            self.compact_seek_preview.set(None);
            self.full_seek_preview.set(None);
        }
        if self.seek_intent.is_some_and(|(target, since)| {
            (target - self.snap.position as f32).abs() < 0.5 || since.elapsed() > Duration::from_millis(650)
        }) {
            self.seek_intent = None;
        }
        if let Some((position, _)) = self.seek_intent {
            self.playhead.jump_to(position);
            window.request_animation_frame();
        } else if self.snap.playing {
            self.playhead.retarget(self.snap.position as f32);
            if self.playhead.step(dt) {
                window.request_animation_frame();
            }
        } else {
            self.playhead.jump_to(self.snap.position as f32);
        }
        if self.snap.playing && self.last_save.elapsed().as_secs_f32() > 5.0 {
            if let Some(t) = self.current_track() {
                let (path, pos) = (t.path.clone(), self.snap.position);
                save_last_session(&path, pos);
                self.last_save = now;
            }
        }
        if self.last_settings.elapsed().as_secs_f32() > 10.0 {
            self.save_settings();
            self.last_settings = now;
        }
        if self.snap.ended && !self.snap.playing && !self.advance_guard && self.pending_online.is_none() {
            self.advance_guard = true;
            if !self.online_queue.is_empty() {
                let len = self.online_queue.len();
                let next = if self.shuffle {
                    Some(self.pick_shuffle(self.online_queue_pos, len))
                } else if self.online_queue_pos + 1 < len {
                    Some(self.online_queue_pos + 1)
                } else if self.repeat == RepeatMode::All {
                    Some(0)
                } else {
                    None
                };
                if let Some(next) = next {
                    if let Some(song) = self.online_queue.get(next).cloned() {
                        self.online_queue_pos = next;
                        self.send_play(song, false, cx);
                    }
                }
            } else if self.now_online.is_none() {
                if let Some(current) = self.selected {
                    let next = if self.repeat == RepeatMode::One {
                        Some(current)
                    } else {
                        self.next_local_index(current, 1, true)
                    };
                    if let Some(next) = next {
                        self.play_index_in(next, false, cx);
                    }
                }
            }
        }
        if !self.snap.ended {
            self.advance_guard = false;
        }

        if let Some(rx) = &self.scan_rx {
            if let Ok(tracks) = rx.try_recv() {
                self.selected = self.current_track().and_then(|current|
                    tracks.iter().position(|track| track.path == current.path));
                self.tracks = tracks;
                self.search_index = self.tracks.iter().map(|track| {
                    format!("{} {} {}", track.title, track.artist, track.album).to_lowercase()
                }).collect();
                if self.search_open { self.search_changed(cx); }
                self.album_shelf = Arc::new(hub::album_groups(&self.tracks));
                self.hub_album = None;
                self.scan_rx = None;
                if self.selected.is_some_and(|i| i >= self.tracks.len()) {
                    self.selected = None;
                }
                if !self.restored_session {
                    self.restored_session = true;
                    self.restore_last_session(cx);
                }
                for (_, (image, _)) in self.cover_cache.get_mut().drain() {
                    let _ = window.drop_image(image);
                }
                // A room opened while the scan was running must lay its grid out
                // against the new track list.
                if self
                    .hub_stack
                    .iter()
                    .any(|e| e.room == crate::hub::Room::Library && e.entity.is_none())
                {
                    self.layout_library(true);
                }
                cx.notify();
            }
        }

        if self.snap.playing {
            window.request_animation_frame();
        }

        self.overlay.update(cx, |o, cx| {
            if o.tick(window, cx) {
                window.request_animation_frame();
            }
        });
    }
}

impl Render for AppState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick(window, cx);
        #[cfg(target_os = "windows")]
        if self.pending_video_backdrop.is_some() || self.backdrop_viewport.is_some() {
            self.update_video_backdrop(window, cx);
        }
        if self.desktop_backdrop_applied != self.desktop_backdrop {
            let appearance = if self.desktop_backdrop {
                gpui::WindowBackgroundAppearance::Transparent
            } else {
                gpui::WindowBackgroundAppearance::Opaque
            };
            window.set_background_appearance(appearance);
            self.desktop_backdrop_applied = self.desktop_backdrop;
        }
        let palette = self.palette();
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .when(!self.desktop_backdrop, |root| root.bg(gpui::rgb(palette.canvas))
                .child(hub::aurora(self.flow_t, self.theme_light, self.reduced)))
            .when_some(self.backdrop_image.clone(), |root, image| root.child(
                gpui::img(image).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover)))
            .child(self.render_hub(window, cx))
            .child(self.render_login(cx))
            .child(self.render_online_list(cx))
            .child(self.render_search(cx))
            .child(self.render_output_dialog(window, cx))
    }
}

fn config_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|appdata| PathBuf::from(appdata).join("forma-hifi").join("library.txt"))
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
    backdrop: Option<PathBuf>,
    desktop_backdrop: bool,
    light: bool,
    material: AetherPreset,
    reduced: bool,
    volume: f32,
    quality: netease::Quality,
    shuffle: bool,
    repeat: RepeatMode,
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
            lyric_style: Default::default(),
            light: true,
            material: AetherPreset::Clear,
            reduced: false,
            volume: 1.0,
            quality: netease::Quality::Lossless,
            shuffle: false,
            repeat: RepeatMode::Off,
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| {
        PathBuf::from(appdata)
            .join("forma-hifi")
            .join("settings.txt")
    })
}

fn quality_name(q: netease::Quality) -> &'static str {
    use netease::Quality::*;
    match q {
        Standard => "standard",
        High => "high",
        Lossless => "lossless",
        Ultra => "ultra",
        Hires => "hires",
        _ => "lossless",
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
            "lyric_style" => {
                s.lyric_style = crate::lyrics_page::LyricStyle::ALL.into_iter()
                    .find(|style| style.id() == v.trim()).unwrap_or_default();
            }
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
            _ => {}
        }
    }
    s
}

impl AppState {
    pub(crate) fn save_settings(&self) {
        if let Some(path) = settings_path() {
            let text = format!(
                "theme={}\nflow={}\nvolume={:.3}\nquality={}\nshuffle={}\nrepeat={}\nmaterial={}\nlyric_style={}\nbackdrop={}\ndesktop_backdrop={}\naudio_mode={}\naudio_device={}\n",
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
                self.backdrop_path.as_deref().unwrap_or(std::path::Path::new("")).display(),
                u8::from(self.desktop_backdrop),
                if self.audio_output.mode == forma_audio::OutputMode::Exclusive { "exclusive" } else { "shared" },
                self.audio_output.device_id.as_deref().unwrap_or_default(),
            );
            write_in_background(path, text.into_bytes());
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
    std::env::var_os("APPDATA").map(|appdata| {
        PathBuf::from(appdata)
            .join("forma-hifi")
            .join("last-session.txt")
    })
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

fn same_track(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn save_last_session(path: &std::path::Path, pos: f64) {
    if let Some(file) = last_session_path() {
        let text = format!("{}\n{:.3}", absolute_session_path(path).display(), pos);
        write_in_background(file, text.into_bytes());
    }
}

/// Persist small state off the UI thread; an antivirus scan or a slow config
/// directory can otherwise stall a frame for hundreds of milliseconds.
fn write_in_background(path: PathBuf, bytes: Vec<u8>) {
    std::thread::spawn(move || {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, bytes);
    });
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

    #[gpui::test]
    fn play_index_updates_engine_and_selection(cx: &mut TestAppContext) {
        let app = cx.new(|cx| AppState::new(cx, testlib()));
        app.update(cx, |s, cx| {
            s.tracks = scan(&testlib());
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
}

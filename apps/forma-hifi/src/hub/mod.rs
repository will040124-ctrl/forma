//! Spatial hub: a shared canvas with a spring camera and whole-card expansion.
//!
//! A card opens from its current screen bounds. Surrounding cards step back,
//! then come forward as the camera returns to the original overview or zoom.
//! Direct page changes keep the incoming and outgoing layouts at reading size.

use crate::i18n::text as phrase;
use crate::music_sources::CollectionLoad;
use forma_ui::ControlFeedback as _;
use forma_ui::{
    Button, ButtonVariant, Chip, ChipGroup, ChipSelection,
    ControlMetrics, ControlPalette, Dialog, Icon, IconKind, IconSource, Image, ListControl,
    ListItem, PillSwitch, TabLeading, CONTINUOUS_RECT_SMOOTHNESS, GlassSheet,
    GlassTier, MotionValue, RadiusScale, ReliefKind, ReliefMotion, SurfaceMaterialConfig,
    Tabs, TabsVariant, TactileSlider, VirtualList, continuous_rect_sdf, paint_squircle_image,
};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, uniform_list,
    AnyElement, BoxShadow, ClickEvent, Context, ElementId, FontWeight, KeyDownEvent,
    ListSizingBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta,
    ScrollEvent, Window,
};

use crate::lyric_sources::{LyricSourceChoice, OFFSET_LIMIT_MS};
use crate::netease;
use crate::state::{AppState, QueuePlacement, QueueTrack};
use crate::surface_preferences::SurfaceTarget;
use crate::visual::{clock, db_from_linear, meter_ratio, EqCurve, Goniometer, PlayingBars, Spectrum};

#[cfg(all(windows, test))]
pub(crate) mod native_preview;
#[cfg(windows)]
mod material_preview;
mod history;
mod collection_filters;
mod track_actions;
use track_actions::TrackAction as _;
pub(crate) mod library_nav;
pub(crate) mod playlists;
mod search_catalog;
mod queue_layout;
mod discovery;
mod studio;
mod sound_shelf;
mod sleeve;
mod artist;
mod letterpress;
pub(crate) use sleeve::Sleeve;
pub(crate) mod editor;
mod atlas;
mod preferences;
mod equalizer;
pub(crate) use preferences::SettingsScrolls;
mod signal;
pub(crate) use atlas::Atlas;

pub const SPACE_INSET: f32 = 16.0;

const FILTER_HEIGHT: f32 = 27.;
const FILTER_RADIUS: f32 = FILTER_HEIGHT * 0.5;

pub(crate) fn collection_filter_chip(
    id: String, label: &str, selected: bool, compact_tabs: bool, palette: ControlPalette, reduced: bool,
) -> gpui::Stateful<gpui::Div> {
    use forma_ui::ControlFeedback;

    let motion = ReliefMotion::default();
    let ink = if selected { palette.text } else { palette.glass_text_muted() };
    div()
        .id(ElementId::Name(id.into()))
        .role(gpui::Role::CheckBox)
        .aria_label(label.to_owned())
        .tab_index(0)
        .cursor_pointer()
        .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
        .h(px(FILTER_HEIGHT)).min_w(px(FILTER_HEIGHT)).flex_none()
        .px(px(if compact_tabs { 9.0 } else { 11.5 }))
        .whitespace_nowrap()
        .justify_center()
        .flex()
        .items_center()
        .rounded(px(FILTER_RADIUS))
        .border_1()
        .border_color(rgba(0))
        .text_size(px(11.5))
        .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
        .text_color(rgb(ink))
        .relative()
        .relief_feedback(palette, selected, reduced, ReliefKind::Inscription, motion.clone())
        .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(motion.wrap(motion.lettering(label, ink, palette)))
}

// Both the compact and expanded grids have monotonic row positions.
fn first_visible_tile(len: usize, top: f32, y: impl Fn(usize) -> f32) -> usize {
    if top <= 0.0 {
        return 0;
    }
    let (mut left, mut right) = (0, len);
    while left < right {
        let mid = left + (right - left) / 2;
        if y(mid) < top {
            left = mid + 1;
        } else {
            right = mid;
        }
    }
    left
}

#[test]
fn deep_scroll_skips_only_invisible_sleeves() {
    for columns in [2, 3, 6, 11] {
        for blend in [0., 0.24, 0.81, 1.] {
            let y = |i:usize| lerp((i/2) as f32, (i/columns) as f32, blend)*120.;
            let calls = Cell::new(0);
            let first = first_visible_tile(200_000, 1_400_000., |i| {
                calls.set(calls.get()+1); y(i)
            });
            assert!(y(first) >= 1_400_000. && y(first-1)<1_400_000.);
            assert!(calls.get() < 20);
        }
    }
}
#[test]
fn library_filters_have_semicircular_ends() {
    assert_eq!(FILTER_RADIUS * 2., FILTER_HEIGHT);
}

// Keep the same outer corners until a shrinking card no longer has room.
pub(crate) fn canvas_card_radius(width: f32, height: f32) -> f32 {
    RadiusScale::SHEET.min(width.min(height).max(0.0) * 0.46)
}

pub(crate) fn cover_corner_radius(side: f32) -> f32 {
    let side = side.max(0.0);
    (side * 0.16).clamp(12.0, RadiusScale::SHEET).min(side * 0.30)
}

#[test]
fn panel_and_artwork_corners_stay_consistent_across_sizes() {
    for (w, h) in [(552.0, 800.0), (552.0, 64.0), (920.0, 77.0)] {
        assert_eq!(canvas_card_radius(w, h), RadiusScale::DOCK);
    }
    assert_eq!(cover_corner_radius(40.0), cover_corner_radius(44.0));
    assert_eq!(cover_corner_radius(226.0), RadiusScale::SHEET);
    for side in [0., 5., 16., 32., 40., 76., 150., 380.] {
        let panel = canvas_card_radius(side, 500.);
        assert!(panel <= side * 0.5);
        assert!(cover_corner_radius(side) <= panel);
    }
}

fn continuous_background(radius: f32, fill: impl Into<gpui::Background>) -> impl IntoElement {
    let fill = fill.into();
    gpui::canvas(|_, _, _| (), move |bounds, (), window, _| {
        forma_ui::paint_squircle_fill(window, bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, fill);
    }).absolute().inset_0()
}

fn artwork_placeholder(side: f32, fill: impl Into<gpui::Background>) -> gpui::Div {
    div().relative().size(px(side)).flex_none()
        .child(continuous_background(cover_corner_radius(side), fill))
        .flex().items_center().justify_center()
}

pub const BAR_H: f32 = 56.0;
/// World rectangles for the queue, library, playback, settings, recommendations and search.
pub const ENTITY_COUNT: usize = 6;
const RECOMMENDATIONS: usize = 4;
const SEARCH: usize = 5;
pub(crate) const SEARCH_CARD_FOCUS: &str = "hub.search.card";
pub(crate) const LIBRARY_SEARCH_FOCUS: &str = "hub:library:search";
const OVERVIEW_CENTER: [f32; 2] = [0.0, 0.0];

mod album_transition;
mod liner;
mod command_palette;
pub(crate) mod local_search;
mod collection_layout;
use collection_layout::{CollectionLayout, DetailLayout};
pub(crate) mod navigation;
mod depth;
pub(crate) use depth::PageExchange;
use album_transition::AlbumTransition;
pub mod layout;
mod workspace_bar;
pub(crate) use workspace_bar::WorkspaceMotion;

pub use layout::{WorkspaceLayoutConfig, WorkspacePreset};
use layout::HubLayout;

#[test]
fn desktop_overview_fills_both_axes_and_gives_queue_more_room() {
    for [width, height] in [
        [1380.0, 653.0],
        [1880.0, 890.0],
        [1240.0, 820.0],
        [1920.0, 1080.0],
        [2560.0, 1440.0],
    ] {
        let layout = HubLayout::for_viewport([width, height]);
        let zoom = AppState::fit_zoom_for([width, height]);
        assert!(layout.width * zoom / width >= 0.96, "unused width at {width} × {height}");
        assert!(layout.height * zoom / height >= 0.96, "unused height at {width} × {height}");
        assert!(layout.cards[RECOMMENDATIONS][3] < layout.cards[0][3]);
        let queue_bottom = layout.cards[0][1] + layout.cards[0][3];
        assert!((layout.cards[3][1] - queue_bottom - 16.0).abs() < 0.001);
        let settings_bottom = layout.cards[3][1] + layout.cards[3][3];
        let player_bottom = layout.cards[2][1] + layout.cards[2][3];
        assert!((settings_bottom - player_bottom).abs() < 0.001);
    }
}
const CAMPAN_X: f32 = 900.0;
const CAMPAN_Y: f32 = 400.0;
pub const ZMIN: f32 = 0.28;
const ZMAX: f32 = 2.6;
pub(crate) const PAGE_FOCUS_ZOOM: f32 = 1.74;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tier {
    Far,
    Mid,
    Near,
}

fn tier_of(zoom: f32) -> Tier {
    if zoom < 0.70 {
        Tier::Far
    } else if zoom < 1.05 {
        Tier::Mid
    } else {
        Tier::Near
    }
}

#[derive(Clone)]
pub(crate) enum QAction {
    Online(netease::OnlineSong),
    QueuedOnline(netease::OnlineSong),
    Local(usize),
    Manual { id: u64, can_raise: bool, can_lower: bool },
}

impl QAction {
    fn control_id(&self, slot: usize) -> String {
        // The same recording can occur more than once in an automatic queue.
        match self {
            Self::Local(index) => format!("local:{index}:{slot}"),
            Self::Online(song) => format!("online:{}:{}:{slot}", song.provider, song.id),
            Self::QueuedOnline(song) => format!("queued:{}:{}:{slot}", song.provider, song.id),
            Self::Manual { id, .. } => format!("manual:{id}"),
        }
    }
}

/// Local library indices survive filtering. Online favorites and map snapshots
/// can reorder in place, so key their feedback by provider and recording.
fn song_control_key(index: usize, online: Option<&netease::OnlineSong>) -> u64 {
    match online {
        Some(song) => gpui::hash(&(&song.provider, &song.id)) | 1,
        None => (index as u64) << 1,
    }
}

#[test]
fn removing_a_favorite_does_not_transfer_a_press_to_its_neighbour() {
    let a = crate::catalog::fixture("netease", "7", "Track", "Artist", 100.);
    let b = crate::catalog::fixture("qq", "7", "Track", "Artist", 100.);
    let c = crate::catalog::fixture("qq", "8", "Track", "Artist", 100.);
    let mut songs = vec![a, b, c];
    let key = |i, songs: &[netease::OnlineSong]| song_control_key(i, songs.get(i));
    let before = [0, 1, 2].map(|i| key(i, &songs));
    assert_ne!(before[0], before[1]);
    assert_ne!(before[1], before[2]);
    assert!(before.iter().all(|&id| id != song_control_key(0, None)));
    songs.remove(0);
    assert_eq!([0, 1].map(|i| key(i, &songs)), [before[1], before[2]]);
}

const ICON_X: f32 = 24.0;
const ICON_Y: f32 = 64.0;
const ICON_W: f32 = 340.0;
const PANEL_X: f32 = 384.0;
const GAP: f32 = 20.0;
const HEADER_H: f32 = 48.0;
const PILLS_H: f32 = 40.0;
const PILLS_TOP: f32 = 8.0;
const GRID_TOP: f32 = PILLS_TOP + 34.0 + 14.0;
const GRID_PAD: f32 = 16.0;
const TILE_H: f32 = 150.0;
const TILE_GAP: f32 = 12.0;
const PILL_MIN: f32 = 58.0;
const PILL_MAX: f32 = 88.0;
const PILL_GAP: f32 = 6.0;
pub const MAX_SLOTS: usize = 24;

pub(crate) const TRACK_ROW_HEIGHT: f32 = 39.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Room {
    Home,
    Library,
    Play,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibKind {
    Songs,
    Albums,
    Artists,
}

#[derive(Clone)]
pub struct Expansion {
    pub room: Room,
    pub entity: Option<(LibKind, usize)>,
    pub root: usize,
    /// Card/tile screen rect (space-local) when the expansion opened.
    pub origin: [f32; 4],
    pub prog: MotionValue,
    pub closing: bool,
}

pub(crate) struct CardPath {
    owner: usize,
    cards: [forma_ui::AnchoredRectMorph; ENTITY_COUNT],
    from_reveal: f32,
    to_reveal: f32,
}

#[derive(Clone, Copy)]
pub(crate) enum PageOriginCamera {
    Overview,
    Positioned {
        center: [f32; 2],
        zoom: f32,
        viewport: [f32; 2],
        anchor: usize,
    },
}

/// The play card's DetailDeck-style morph: one screen-space path from the
/// card rect to the page rect (or back). The camera may move behind it, but
/// this path and the page content read the same reveal value.
#[derive(Clone, Copy)]
pub(crate) struct PlayMorph {
    morph: forma_ui::AnchoredRectMorph,
    from_reveal: f32,
    to_reveal: f32,
}

impl PlayMorph {
    fn new(from: [f32; 4], to: [f32; 4], from_reveal: f32, to_reveal: f32) -> Self {
        Self {
            morph: forma_ui::AnchoredRectMorph::new(from, to),
            from_reveal,
            to_reveal,
        }
    }

    fn sample(&self, reveal: f32) -> [f32; 4] {
        let span = self.to_reveal - self.from_reveal;
        let t = if span.abs() < 1e-4 {
            1.0
        } else {
            ((reveal - self.from_reveal) / span).clamp(0.0, 1.0)
        };
        self.morph.sample(t)
    }

}

impl CardPath {
    fn sample(&self, index: usize, reveal: f32) -> [f32; 4] {
        let progress = |v| if index == self.owner { v } else { depth::depth(v) };
        let start = progress(self.from_reveal);
        let span = progress(self.to_reveal) - start;
        let t = if span.abs() < 1e-4 { 1. } else { (progress(reveal) - start) / span };
        self.cards[index].sample(t)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct SearchCardPose {
    rect: [f32; 4],
    radius: f32,
    opacity: f32,
}

pub(crate) struct SearchCardMotion {
    from: SearchCardPose,
    to: SearchCardPose,
    from_reveal: f32,
    to_reveal: f32,
}

impl SearchCardMotion {
    fn sample(&self, reveal: f32) -> SearchCardPose {
        let span = self.to_reveal - self.from_reveal;
        if span.abs() < f32::EPSILON {
            return self.to;
        }
        let progress = ((reveal - self.from_reveal) / span).clamp(0.0, 1.0);
        SearchCardPose {
            rect: forma_ui::AnchoredRectMorph::new(self.from.rect, self.to.rect).sample(progress),
            radius: lerp(self.from.radius, self.to.radius, progress),
            opacity: lerp(self.from.opacity, self.to.opacity, progress),
        }
    }
}

/// Returns `(trigger_opacity, panel_handoff_opacity, collapsed_label_opacity)` for
/// a shared-element search morph so the trigger stays hidden while the card is in
/// flight and cross-fades cleanly only once the card lands on its anchor.
fn search_handoff_opacities(reveal: f32) -> (f32, f32, f32) {
    let handoff = smooth_progress(reveal, 0.0, 0.08);
    let trigger = 1.0 - handoff;
    let collapsed_label = 1.0 - smooth_progress(reveal, 0.10, 0.38);
    (trigger, handoff, collapsed_label)
}

/// The page underneath a temporary visit to the player. Its scroll handle
/// stays with the original view, independently of the shared artwork.
#[derive(Clone, Copy)]
struct PlaybackOrigin {
    page: usize,
    detail: Option<usize>,
}

pub(crate) struct PlayHandoff {
    album: Option<AlbumTransition>,
    resume: Option<PlaybackOrigin>,
    progress: MotionValue,
    source: Option<usize>,
    source_rect: [f32; 4],
    source_target_rect: [f32; 4],
    source_progress: f32,
    play_rect: [f32; 4],
    play_opacity: f32,
    camera_center: [f32; 2],
    camera_zoom: f32,
}

impl PlayHandoff {
    // Crossfade two full pages in place. A page that is still expanding keeps
    // its in-flight geometry until the player takes over.
    fn full_page(&self, index: usize) -> bool {
        self.resume.is_some() && (self.source_progress >= 0.99 || self.album.is_some())
            && (index == 2 || self.source == Some(index))
    }

    fn value(&self) -> f32 {
        self.progress.value().clamp(0.0, 1.0)
    }

    fn source_reveal(&self) -> f32 {
        self.source_progress * (1.0 - self.value())
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn canvas_draw_order(front: Option<usize>) -> [usize; ENTITY_COUNT] {
    let mut order = [0, 1, 3, RECOMMENDATIONS, SEARCH, 2];
    if let Some(offset) = order.iter().position(|&index| Some(index) == front) {
        order[offset..].rotate_left(1);
    }
    order
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SurfaceWheelAction {
    Scroll,
    Absorb,
    Zoom,
}

fn surface_wheel_action(
    vertical_delta: f32,
    offset_y: f32,
    max_offset_y: f32,
    page_open: bool,
    scrolling: bool,
) -> SurfaceWheelAction {
    if vertical_delta < 0.0 {
        if max_offset_y + offset_y > 1.0 {
            SurfaceWheelAction::Scroll
        } else if scrolling {
            SurfaceWheelAction::Absorb
        } else {
            SurfaceWheelAction::Zoom
        }
    } else if vertical_delta > 0.0 && !page_open {
        if offset_y < -1.0 {
            SurfaceWheelAction::Scroll
        } else if scrolling {
            SurfaceWheelAction::Absorb
        } else {
            SurfaceWheelAction::Zoom
        }
    } else {
        SurfaceWheelAction::Scroll
    }
}

#[cfg(test)]
#[test]
fn surface_wheel_allows_zoom_in_at_top_of_compact_shelf() {
    assert_eq!(
        surface_wheel_action(3.0, 0.0, 240.0, false, false),
        SurfaceWheelAction::Zoom,
    );
    assert_eq!(
        surface_wheel_action(3.0, -48.0, 240.0, false, false),
        SurfaceWheelAction::Scroll,
    );
    assert_eq!(
        surface_wheel_action(3.0, 0.0, 240.0, false, true),
        SurfaceWheelAction::Absorb,
    );
    assert_eq!(
        surface_wheel_action(3.0, 0.0, 240.0, true, false),
        SurfaceWheelAction::Scroll,
    );
}

#[cfg(test)]
#[test]
fn surface_wheel_allows_zoom_out_at_bottom_edge() {
    assert_eq!(
        surface_wheel_action(-3.0, 0.0, 240.0, true, false),
        SurfaceWheelAction::Scroll,
    );
    assert_eq!(
        surface_wheel_action(-3.0, -240.0, 240.0, true, true),
        SurfaceWheelAction::Absorb,
    );
    assert_eq!(
        surface_wheel_action(-3.0, -240.0, 240.0, true, false),
        SurfaceWheelAction::Zoom,
    );
    assert_eq!(
        surface_wheel_action(-3.0, 0.0, 0.0, false, false),
        SurfaceWheelAction::Zoom,
    );
}

#[cfg(test)]
#[test]
fn expanding_card_is_drawn_after_its_siblings() {
    assert_eq!(canvas_draw_order(Some(1)), [0, 3, RECOMMENDATIONS, SEARCH, 2, 1]);
    assert_eq!(canvas_draw_order(Some(2)), canvas_draw_order(None));
}

#[test]
fn play_morph_interpolates_and_reverses_from_the_current_rect() {
    let card = [20.0, 30.0, 400.0, 420.0];
    let page = [10.0, 10.0, 1400.0, 900.0];
    let open = PlayMorph::new(card, page, 0.0, 1.0);
    assert_eq!(open.sample(0.0), card);
    assert_eq!(open.sample(1.0), page);
    let middle = open.sample(0.5);
    assert_eq!(middle, [15.0, 20.0, 900.0, 660.0]);

    let close = PlayMorph::new(middle, card, 0.5, 0.0);
    assert_eq!(close.sample(0.5), middle);
    assert_eq!(close.sample(0.0), card);
    assert!(close.sample(0.5)[2] > close.sample(0.3)[2]);
}

#[cfg(test)]
#[test]
fn search_handoff_prevents_midflight_double_ghost() {
    let (trigger_start, handoff_start, _) = search_handoff_opacities(0.0);
    assert_eq!(trigger_start, 1.0);
    assert_eq!(handoff_start, 0.0);

    let (trigger_mid, handoff_mid, label_mid) = search_handoff_opacities(0.12);
    assert_eq!(trigger_mid, 0.0);
    assert_eq!(handoff_mid, 1.0);
    assert!(label_mid > 0.8);

    let (trigger_end, handoff_end, label_end) = search_handoff_opacities(1.0);
    assert_eq!(trigger_end, 0.0);
    assert_eq!(handoff_end, 1.0);
    assert_eq!(label_end, 0.0);
}

#[test]
fn release_year_reads_unix_millis() {
    assert_eq!(release_year(0), None);
    assert_eq!(release_year(-1), None);
    // 2024-03-15T00:00:00Z
    assert_eq!(release_year(1_710_460_800_000), Some(2024));
    // 2019-12-31T23:59:59Z
    assert_eq!(release_year(1_577_836_799_000), Some(2019));
}

#[test]
fn collection_grouping_and_filters_cover_multidisc_and_hires() {
    let mk = |path: &str, title: &str, disc: u32, track: u32, rate: u32, bits: u16, codec: &str, lossless: bool| {
        forma_library::Track {
            path: PathBuf::from(path),
            title: title.into(),
            artist: "北岛电台".into(),
            album: "双碟合辑".into(),
            online_album_id: None,
            album_artist: Some("北岛电台".into()),
            published: None,
            track_no: track,
            disc_no: disc,
            genre: None,
            cue_start: None,
            cue_end: None,
            rg_track_gain: None,
            rg_track_peak: None,
            rg_album_gain: None,
            rg_album_peak: None,
            dr: None,
            duration: 180.0,
            spec: forma_audio::AudioSpec {
                sample_rate: rate,
                channels: 2,
                bit_depth: bits,
                codec: codec.into(),
            },
            lossless,
            cover: None,
        }
    };
    let tracks = vec![
        mk("D:/Music/CD2/01.flac", "第二碟", 2, 1, 96_000, 24, "FLAC", true),
        mk("D:/Music/CD1/02.flac", "第一碟之二", 1, 2, 44_100, 16, "FLAC", true),
        mk("D:/Music/CD1/01.mp3", "有损曲目", 1, 1, 44_100, 0, "MP3", false),
    ];
    let albums = album_groups(&tracks);
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].disc_count, 2);
    assert!(albums[0].hires);
    assert!(!albums[0].lossless);
    assert_eq!(albums[0].indices, vec![2, 1, 0]);

    let folders = folder_groups(&tracks);
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[0].name, "CD1");
    assert_eq!(folders[1].name, "CD2");
    assert!(folders[1].hires);

    assert!(track_matches_filter(&tracks[0], QualityFilter::HiRes, Some("FLAC"), Some(96_000)));
    assert!(!track_matches_filter(&tracks[1], QualityFilter::HiRes, None, None));
    assert!(track_matches_filter(&tracks[1], QualityFilter::Lossless, None, None));
    assert!(track_matches_filter(&tracks[2], QualityFilter::Lossy, Some("MP3"), None));
}

pub(crate) const ONLINE_QUALITIES: [(netease::Quality, &str); 5] = [
    (netease::Quality::Standard, "标准"),
    (netease::Quality::High, "高"),
    (netease::Quality::Lossless, "无损"),
    (netease::Quality::Ultra, "极高"),
    (netease::Quality::Hires, "Hi-Res"),
];

pub(crate) fn online_qualities() -> [(netease::Quality, &'static str); 5] {
    ONLINE_QUALITIES.map(|(quality, _)| (quality, online_quality_label(quality)))
}

fn online_quality_label(quality: netease::Quality) -> &'static str {
    crate::catalog::quality_name(quality)
}

fn preset_label(name: &str) -> &str {
    match name {
        "自定义" => phrase("自定义", "Custom"),
        "直通" => phrase("直通", "Flat"),
        "暖声" => phrase("暖声", "Warm"),
        "人声" => phrase("人声", "Vocal"),
        _ => name,
    }
}


fn smooth_progress(value: f32, start: f32, end: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn rect_lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
        lerp(a[3], b[3], t),
    ]
}

struct ShelfTile {
    title: String,
    sub: String,
    meta: String,
    badge: Option<&'static str>,
    indices: std::sync::Arc<Vec<usize>>,
    disc_count: usize,
    is_folder: bool,
    is_favorites: bool,
    local_playlist_id: Option<String>,
    smart_idx: Option<usize>,
    empty_hint: &'static str,
}

type ShelfKey = (CollectionView, QualityFilter, Option<String>, Option<u32>, crate::i18n::Language);

struct ShelfProjection {
    items: Vec<ShelfTile>,
    total: usize,
}

/// Discard on each catalogue replacement, even if the track count is unchanged.
#[derive(Default)]
pub(crate) struct ShelfCache {
    current: Option<(ShelfKey, Rc<ShelfProjection>)>,
    codecs: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollectionView {
    #[default]
    Albums,
    Artists,
    Folders,
    LocalPlaylists,
    SmartPlaylists,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QualityFilter {
    #[default]
    All,
    HiRes,
    Lossless,
    Lossy,
}

pub struct AlbumGroup {
    pub(crate) info_key: std::sync::Arc<str>,
    pub title: String,
    pub artist: String,
    pub published: Option<i64>,
    pub indices: Vec<usize>,
    pub max_rate: u32,
    pub max_bits: u16,
    pub lossless: bool,
    pub hires: bool,
    pub disc_count: usize,
    pub codec: String,
}

pub struct ArtistGroup {
    pub name: String,
    pub albums: Vec<String>,
    pub indices: Vec<usize>,
}

pub struct FolderGroup {
    pub name: String,
    pub path: PathBuf,
    pub indices: Vec<usize>,
    pub max_rate: u32,
    pub max_bits: u16,
    pub lossless: bool,
    pub hires: bool,
    pub codec: String,
}

pub fn track_matches_filter(
    track: &forma_library::Track,
    quality: QualityFilter,
    codec: Option<&str>,
    min_rate: Option<u32>,
) -> bool {
    let q_ok = match quality {
        QualityFilter::All => true,
        QualityFilter::HiRes => track.is_hires(),
        QualityFilter::Lossless => track.lossless,
        QualityFilter::Lossy => !track.lossless,
    };
    if !q_ok {
        return false;
    }
    if let Some(wanted) = codec
        && !track.spec.codec.eq_ignore_ascii_case(wanted)
    {
        return false;
    }
    if let Some(min_r) = min_rate
        && track.spec.sample_rate < min_r
    {
        return false;
    }
    true
}

pub fn track_spec_tag(track: &forma_library::Track) -> String {
    let rate = rate_khz(track.spec.sample_rate);
    let codec = track.spec.codec.to_ascii_uppercase();
    let mut base = if codec.starts_with("DSD") {
        format!("{codec} · 1bit")
    } else if track.spec.bit_depth > 0 {
        format!("{}/{rate} {codec}", track.spec.bit_depth)
    } else {
        format!("{rate}k {codec}")
    };
    if track.cue_start.is_some() {
        base.push_str(" · CUE");
    }
    if let Some(dr) = track.dr {
        base.push_str(&format!(" · DR{dr}"));
    }
    base
}

pub fn smart_playlists(tracks: &[forma_library::Track]) -> Vec<(&'static str, &'static str, Vec<usize>, bool, bool)> {
    let defs: [(&'static str, &'static str, fn(&forma_library::Track) -> bool, bool, bool); 6] = [
        (phrase("Hi-Res 母带精选", "Hi-Res masters"), phrase("高于 CD 规格的无损或 DSD", "Lossless above CD quality or DSD"), |t| t.is_hires(), true, true),
        (phrase("超高采样 96kHz+", "96 kHz and up"), phrase("96 kHz 及以上高采样母带", "Masters sampled at 96 kHz or higher"), |t| t.spec.sample_rate >= 96_000, true, true),
        (phrase("纯无损曲库", "Lossless library"), "FLAC / WAV / ALAC / DSD", |t| t.lossless, false, true),
        (phrase("DSD 原生精选", "Native DSD"), phrase("DSF / DFF 1-bit 高频流", "DSF / DFF 1-bit audio"), |t| t.spec.codec.starts_with("DSD"), true, true),
        (phrase("CUE 整轨分轨", "CUE tracks"), phrase("自动解析 .cue 分轨镜像", "Album images split using .cue files"), |t| t.cue_start.is_some(), false, true),
        (phrase("已校准 ReplayGain", "ReplayGain tagged"), phrase("含音轨/专辑响度与峰值标签", "Includes track or album loudness and peak tags"), |t| t.rg_track_gain.is_some() || t.rg_album_gain.is_some(), false, false),
    ];
    defs.into_iter()
        .map(|(name, desc, pred, hires, lossless)| {
            let indices = tracks
                .iter()
                .enumerate()
                .filter_map(|(i, t)| pred(t).then_some(i))
                .collect();
            (name, desc, indices, hires, lossless)
        })
        .collect()
}

fn smart_playlist_style(index: usize) -> (&'static str, u32, u32, &'static str) {
    match index {
        0 => ("MIX", 0x3f2d6e, 0x1b1430, phrase("调整上方的组合条件，或重置后重新选择", "Adjust the rules above or reset them to start again.")),
        1 => ("90D", 0x1d4e66, 0x102736, phrase("有播放记录且 90 天未听的收藏会出现在这里", "Favorites you last played 90 or more days ago appear here.")),
        2 => ("NEW", 0x1b4d3e, 0x0f2922, phrase("首次扫描建立基线，之后新增的曲目会自动记录入库时间", "The first scan sets a baseline. Later scans record when tracks are added.")),
        3 => ("HR", 0x3f2d6e, 0x1b1430, phrase("将 24-bit、96kHz+ 或 DSD 母带文件放入曲库即可自动收录", "Add 24-bit, 96 kHz or DSD masters to your library.")),
        4 => ("96K+", 0x1d4e66, 0x102736, phrase("将 96 kHz 及以上高采样音轨放入曲库即可自动收录", "Add tracks sampled at 96 kHz or higher to your library.")),
        5 => ("LOSSLESS", 0x1b4d3e, 0x0f2922, phrase("支持 FLAC / WAV / ALAC / DSF / DFF 等无损格式", "Includes lossless formats such as FLAC, WAV, ALAC, DSF and DFF.")),
        6 => ("DSD", 0x5c2b50, 0x2a1426, phrase("将 .dsf 或 .dff 1-bit 母带文件放入曲库即可自动收录", "Add .dsf or .dff masters to your library.")),
        7 => ("CUE", 0x614422, 0x2c1f0f, phrase("将整轨镜像（FLAC/WAV/APE）与同名 .cue 放入同一目录即可自动分轨", "Put the FLAC, WAV or APE album image beside its matching .cue file.")),
        _ => ("RG", 0x2c405c, 0x141f2e, phrase("扫描带有 REPLAYGAIN_* 响度标签的音频后自动归集", "Scan tracks with REPLAYGAIN_* tags to add them here.")),
    }
}

/// Album publish time is stored in Unix milliseconds; show only the calendar
/// year (UTC) in the shelf caption.
pub(crate) fn release_year(ms: i64) -> Option<i32> {
    if ms <= 0 {
        return None;
    }
    // Howard Hinnant's civil-from-days.
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    Some((y + i64::from(month <= 2)) as i32)
}

pub fn album_groups(tracks: &[forma_library::Track]) -> Vec<AlbumGroup> {
    let mut out: Vec<AlbumGroup> = Vec::new();
    let mut groups = std::collections::HashMap::new();
    let keys = crate::state::album_info::album_keys(tracks);
    for (i, (t, key)) in tracks.iter().zip(keys).enumerate() {
        let index = *groups.entry(key).or_insert_with_key(|key| {
            let index = out.len();
            out.push(AlbumGroup {
                info_key: key.clone(),
                title: t.album.clone(),
                artist: t.album_artist.clone().unwrap_or_else(|| t.artist.clone()),
                published: t.published,
                indices: Vec::new(),
                max_rate: t.spec.sample_rate,
                max_bits: t.spec.bit_depth,
                lossless: true,
                hires: false,
                disc_count: 1,
                codec: t.spec.codec.to_ascii_uppercase(),
            });
            index
        });
        let album = &mut out[index];
        album.indices.push(i);
        album.published = album.published.or(t.published);
        album.max_rate = album.max_rate.max(t.spec.sample_rate);
        album.max_bits = album.max_bits.max(t.spec.bit_depth);
        album.lossless &= t.lossless;
        album.hires |= t.is_hires();
    }
    for album in &mut out {
        album.indices.sort_by(|&a, &b| {
            let ta = &tracks[a];
            let tb = &tracks[b];
            (ta.disc_no, ta.track_no, ta.title.as_str())
                .cmp(&(tb.disc_no, tb.track_no, tb.title.as_str()))
        });
        let discs: BTreeSet<u32> = album
            .indices
            .iter()
            .map(|&idx| tracks[idx].disc_no)
            .filter(|&d| d > 0)
            .collect();
        album.disc_count = discs.len().max(1);
    }
    out
}

pub fn artist_groups(tracks: &[forma_library::Track]) -> Vec<ArtistGroup> {
    let mut out: Vec<ArtistGroup> = Vec::new();
    let mut groups = std::collections::HashMap::new();
    let mut seen_albums = std::collections::HashSet::new();
    for (i, t) in tracks.iter().enumerate() {
        let index = *groups.entry(t.artist.as_str()).or_insert_with(|| {
            let index = out.len();
            out.push(ArtistGroup {
                name: t.artist.clone(),
                albums: Vec::new(),
                indices: Vec::new(),
            });
            index
        });
        let artist = &mut out[index];
        if seen_albums.insert((index, t.album.as_str())) {
            artist.albums.push(t.album.clone());
        }
        artist.indices.push(i);
    }
    for artist in &mut out {
        artist.indices.sort_by(|&a, &b| {
            let ta = &tracks[a];
            let tb = &tracks[b];
            (ta.album.as_str(), ta.disc_no, ta.track_no, ta.title.as_str())
                .cmp(&(tb.album.as_str(), tb.disc_no, tb.track_no, tb.title.as_str()))
        });
    }
    out
}

pub fn folder_groups(tracks: &[forma_library::Track]) -> Vec<FolderGroup> {
    let mut grouped: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    for (i, t) in tracks.iter().enumerate() {
        let dir = t
            .path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        grouped.entry(dir).or_default().push(i);
    }
    let mut out = Vec::with_capacity(grouped.len());
    for (path, mut indices) in grouped {
        indices.sort_by(|&a, &b| {
            let ta = &tracks[a];
            let tb = &tracks[b];
            (ta.disc_no, ta.track_no, ta.title.as_str(), ta.path.as_os_str())
                .cmp(&(tb.disc_no, tb.track_no, tb.title.as_str(), tb.path.as_os_str()))
        });
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        let first = &tracks[indices[0]];
        let max_rate = indices.iter().map(|&i| tracks[i].spec.sample_rate).max().unwrap_or(0);
        let max_bits = indices.iter().map(|&i| tracks[i].spec.bit_depth).max().unwrap_or(0);
        let lossless = indices.iter().all(|&i| tracks[i].lossless);
        let hires = indices.iter().any(|&i| tracks[i].is_hires());
        out.push(FolderGroup {
            name,
            path,
            indices,
            max_rate,
            max_bits,
            lossless,
            hires,
            codec: first.spec.codec.to_ascii_uppercase(),
        });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn highest_spec(tracks: &[forma_library::Track]) -> (u32, u16) {
    tracks
        .iter()
        .map(|t| (t.spec.sample_rate, t.spec.bit_depth))
        .max()
        .unwrap_or((0, 0))
}

fn total_duration(tracks: &[forma_library::Track], indices: Option<&[usize]>) -> f64 {
    match indices {
        Some(ix) => ix.iter().filter_map(|&i| tracks.get(i)).map(|t| t.duration).sum(),
        None => tracks.iter().map(|t| t.duration).sum(),
    }
}

fn folder_icon() -> IconSource {
    IconSource::builtin(IconKind::Folder)
}

fn rate_khz(rate: u32) -> f64 {
    f64::from(rate) / 1000.0
}

fn source_resolution(spec: &forma_audio::AudioSpec) -> String {
    let rate = rate_khz(spec.sample_rate);
    if spec.bit_depth == 0 { format!("{rate} kHz") }
    else { format!("{} bit / {rate} kHz", spec.bit_depth) }
}

fn chain_text(snap: &forma_audio::Snapshot) -> String {
    if let Some(message) = &snap.playback_error {
        return message.to_string();
    }
    if snap.output_reconnecting {
        return phrase("正在重新连接音频输出…", "Reconnecting audio output…").into();
    }
    if let Some(error) = &snap.output_error {
        return crate::ui_format!("输出中断 · {}", "Output interrupted · {}", signal::device_issue(error));
    }
    if !snap.output_open {
        return phrase("等待打开输出设备", "Waiting for output device").into();
    }
    if snap.bit_perfect {
        crate::ui_format!(
            "符合直通条件 · {} → 环形缓冲 {:.2} s → WASAPI 独占 {} kHz / {} bit", "Bit-perfect eligible · {} → {:.2} s buffer → WASAPI exclusive {} kHz / {} bit",
            snap.spec.codec,
            snap.buffered,
            rate_khz(snap.output_rate),
            snap.output_bits
        )
    } else if snap.mode == forma_audio::OutputMode::Exclusive {
        let why = if snap.volume < 0.999 {
            phrase("数字音量", "Digital volume")
        } else if !snap.exact_pcm {
            phrase("源流不具备可确认的整数 PCM 精度", "Integer PCM precision unconfirmed")
        } else if snap.output_bits < snap.spec.bit_depth {
            phrase("位深受限", "Bit depth limited")
        } else if snap.resampled || snap.output_rate != snap.spec.sample_rate {
            phrase("采样率转换", "Resampling")
        } else {
            phrase("未直通", "Processed")
        };
        crate::ui_format!(
            "WASAPI 独占（{}）· {} → {} kHz / {} bit", "WASAPI exclusive ({}) · {} → {} kHz / {} bit",
            why,
            snap.spec.codec,
            rate_khz(snap.output_rate),
            snap.output_bits
        )
    } else {
        let how = if snap.resampled {
            phrase("应用重采样", "App resampling")
        } else if snap.route.mix_format.is_some_and(|(rate, _)| rate != snap.output_rate) {
            phrase("Windows 重采样", "Windows resampling")
        } else {
            phrase("系统混音", "System mixer")
        };
        let mix = snap.route.mix_format.map(|(rate, _)| rate_khz(rate));
        crate::ui_format!(
            "WASAPI 共享（{}，非 bit-perfect）· {} → {} kHz", "WASAPI shared ({}, mixed) · {} → {} kHz",
            how,
            rate_khz(snap.spec.sample_rate),
            mix.unwrap_or_else(|| rate_khz(snap.output_rate))
        )
    }
}

/// Spring targets for the three pills, fed to the library ElasticBar's
/// caller-owned MorphLayout (squeeze: focused segment takes the extra width).
pub fn lib_pill_targets(focus: usize) -> Vec<forma_ui::MorphRect> {
    let mut x = 0.0;
    (0..3)
        .map(|i| {
            let w = if i == focus { PILL_MAX } else { PILL_MIN };
            let r = forma_ui::MorphRect::new(x, 0.0, w, 34.0);
            x += w + PILL_GAP;
            r
        })
        .collect()
}

fn room_kind(i: usize) -> Room {
    match i {
        0 => Room::Home,
        1 => Room::Library,
        2 => Room::Play,
        _ => Room::Settings,
    }
}

fn kind_label(kind: LibKind) -> &'static str {
    match kind {
        LibKind::Songs => phrase("歌曲", "Songs"),
        LibKind::Albums => phrase("专辑", "Albums"),
        LibKind::Artists => phrase("歌手", "Artists"),
    }
}

impl AppState {
    /* ══════════ geometry ══════════ */

    fn slots(&self) -> ([f32; 4], [f32; 4]) {
        let (sw, sh) = self.space_size();
        let top = 56.0;
        let ph = (sh - top - 30.0).max(200.0);
        let icon = [28.0, top, 0.0, ph];
        // The room is a floating card inside the canvas, not a page: the space
        // stays visible around it and the motion stays in one coordinate system.
        let w = (sw * 0.82).clamp(320.0, (sw - 48.0).max(320.0));
        let x = ((sw - w) * 0.5).max(20.0);
        let panel = [x, top, w, ph];
        (icon, panel)
    }

    fn panel_width(&self) -> f32 {
        self.slots().1[2]
    }

    pub fn clamp_camera(&mut self) {
        let c = &mut self.hub_canvas;
        c.retarget_center([
            c.center[0].target.clamp(-CAMPAN_X, CAMPAN_X),
            c.center[1].target.clamp(-CAMPAN_Y, CAMPAN_Y),
        ]);
    }

    fn hub_layout(&self, viewport: [f32; 2]) -> HubLayout {
        self.workspace_motion.layout(viewport, self.workspace_preset, &self.workspace_layout)
    }

    pub(crate) fn rebind_playlist(&mut self, slot: Option<usize>) {
        // A sync can also finish while the user is in the full player.
        if self.hub_playlist.is_some() {
            self.hub_playlist = slot;
        }
        for handoff in [&mut self.play_return, &mut self.hub_play_handoff].into_iter().flatten() {
            if let Some(origin) = &mut handoff.resume
                && origin.page == RECOMMENDATIONS && origin.detail.is_some()
            {
                origin.detail = slot;
            }
        }
    }

    pub(crate) fn invalidate_collection_return(&mut self) {
        // A rescan may have reordered the collection while the player was open.
        for handoff in [&mut self.play_return, &mut self.hub_play_handoff].into_iter().flatten() {
            if let Some(origin) = &mut handoff.resume
                && origin.page == 1
            {
                origin.detail = None;
                handoff.album = None;
            }
        }
    }

    fn entity_visible(&self, index: usize) -> bool {
        self.workspace_layout.grid(self.workspace_preset).visible[index]
    }

    fn entity_screen_rect(&self, i: usize, k: f32) -> [f32; 4] {
        let [x, y, w, h] = self.projected_card_for(i, self.hub_canvas.camera());
        [x + w * (1.0 - k) * 0.5, y + h * (1.0 - k) * 0.5, w * k, h * k]
    }

    fn hit_entity(&self, local: [f32; 2]) -> Option<usize> {
        canvas_draw_order(self.canvas_front_card()).into_iter().rev().find(|&i| {
            if !self.entity_visible(i) && self.page_owner() != Some(i) {
                return false;
            }
            let [x, y, w, h] = self.visual_card_rect(i);
            w > 1.0 && h > 1.0
                && self.entity_fade(i) > 0.05
                && continuous_rect_sdf(
                    local[0] - x - w * 0.5, local[1] - y - h * 0.5,
                    w * 0.5, h * 0.5, canvas_card_radius(w, h), CONTINUOUS_RECT_SMOOTHNESS,
                ) <= 0.0
        })
    }

    /* ══════════ tick ══════════ */

    pub fn hub_tick(&mut self, dt: f32, cx: &mut Context<Self>) -> bool {
        let (sw, sh) = self.space_size();
        let previous_workspace = self.workspace_preset;
        let workspace_moving = self.workspace_tick(dt, cx);
        let workspace_changed = previous_workspace != self.workspace_preset;
        let old_viewport = self.hub_canvas.viewport;
        let viewport_changed = old_viewport != [sw, sh];
        let page_target = if self.hub_page_open { 1.0 } else { 0.0 };
        let page_changed = page_target != self.page_mix.target()
            || (self.hub_page_open && self.hub_card_path.as_ref()
                .is_some_and(|path| Some(path.owner) != self.page_owner()));
        let rebase = (viewport_changed || workspace_changed)
            && (!self.page_mix.is_settled() || (self.hub_returning && self.hub_card_path.is_some()));
        // Sample the last visible geometry before changing the projection.
        let old_cards = (self.hub_play_handoff.is_none() && (page_changed || rebase))
            .then(|| std::array::from_fn::<_, ENTITY_COUNT, _>(|index| self.visual_card_rect(index)));
        let is_overview = self.hub_card_focus.is_none()
            && self.hub_page_target.is_none()
            && Self::is_overview_pose(
                self.hub_canvas.center.each_ref().map(|axis| axis.target),
                self.hub_canvas.zoom.target,
                old_viewport,
            );
        self.hub_canvas.viewport = [sw, sh];
        if !self.hub_fitted || (is_overview && viewport_changed) {
            let z = self.fit_zoom();
            self.hub_canvas.focus(OVERVIEW_CENTER, z);
            self.hub_canvas.settle_to_target();
            self.hub_fitted = true;
        }
        if viewport_changed && self.hub_returning {
            let (center, zoom) = self.page_return_pose();
            self.hub_canvas.focus(center, zoom);
        } else if viewport_changed && self.hub_play_handoff.is_none()
            && let Some(index) = self.page_owner()
        {
            // Move the camera with its card when the overview reflows.
            let before = self.hub_layout(old_viewport).card_center(index);
            let after = self.hub_layout([sw, sh]).card_center(index);
            let center = std::array::from_fn(|axis| {
                let delta = after[axis] - before[axis];
                let spring = &mut self.hub_canvas.center[axis];
                spring.position += delta;
                spring.target + delta
            });
            let zoom = self.hub_canvas.zoom.target.max(self.fit_zoom());
            self.hub_canvas.zoom_to(zoom);
            self.hub_canvas.retarget_center(center);
        }
        self.clamp_camera();
        let camera_moving = if self.reduced {
            self.hub_canvas.settle_to_target()
        } else {
            self.hub_canvas.step(dt)
        };
        let mut active = camera_moving || viewport_changed || workspace_moving;
        if let Some(exchange) = &mut self.page_exchange {
            if self.reduced || self.hub_play_handoff.is_some() || !exchange.step(dt) {
                self.page_exchange = None;
                self.library_nav.release_unused_rows();
            }
            active = true;
        }
        if !self.atlas.local_visible() && self.sonic.classifying() {
            self.sonic.stop_classifier();
        }
        active |= self.atlas.tick(dt, self.reduced);
        for motion in [&mut self.page_mix, &mut self.pl_mix, &mut self.lyrics_mix, &mut self.recommendation_mix, &mut self.studio_mix] {
            if motion.is_reduced() != self.reduced {
                motion.set_reduced(self.reduced);
                active = true;
            }
        }
        self.palette_motion.set_reduced(self.reduced);
        let stage_song = self.stage_song_id();
        self.palette_motion.retarget(self.song_palette);
        active |= self.palette_motion.step(dt);
        active |= self.stage_flow.update(stage_song, dt, self.reduced);

        for i in 0..ENTITY_COUNT {
            self.hub_in[i].set_reduced(self.reduced);
            if self.hub_in_delay[i] > 0.0 {
                if self.reduced { self.hub_in_delay[i] = 0.0; }
                self.hub_in_delay[i] -= dt;
                if self.hub_in_delay[i] <= 0.0 {
                    self.hub_in[i].retarget(1.0);
                    active = true;
                }
            }
            if self.hub_in[i].step(dt) {
                active = true;
            }
        }

        for e in &mut self.hub_stack {
            e.prog.set_reduced(self.reduced);
            if e.prog.step(dt) {
                active = true;
            }
        }
        if let Some(top) = self.hub_stack.last() {
            if top.closing && top.prog.value() < 0.03 {
                let root = top.root;
                self.hub_stack.pop();
                if self.hub_stack.is_empty() {
                    self.start_card_return(root);
                }
                cx.notify();
                active = true;
            }
        }


        if self.hub_lib_morph.step(dt) {
            active = true;
        }

        if self.lyrics_mix.step(dt) {
            active = true;
        }

        active |= self.studio_mix.step(dt);
        if self.recommendation_leave.is_some() {
            active |= self.recommendation_mix.step(dt);
            if self.recommendation_mix.is_settled() {
                self.recommendation_leave = None;
            }
        }

        if self.hub_play_handoff.as_ref().is_some_and(|h| h.album.is_some()) {
            let current = self.stage_song_id();
            if let Some(album) = self.hub_play_handoff.as_mut().and_then(|h| h.album.as_mut())
                && (album.song != current || self.lyrics_view)
            {
                album.artwork = None;
                album.printed = None;
            }
        }
        if let Some(handoff) = &mut self.hub_play_handoff {
            if handoff.progress.is_reduced() != self.reduced {
                handoff.progress.set_reduced(self.reduced);
            }
            active |= handoff.progress.step(dt);
            if handoff.progress.is_settled() {
                let forward = handoff.progress.target() > 0.5;
                let returned_to_canvas = !forward && handoff.source.is_none() && !self.hub_page_open;
                let completed = self.hub_play_handoff.take();
                if forward {
                    self.play_return = completed.filter(|h| h.resume.is_some());
                    self.hub_card_path = None;
                    self.hub_page_target = Some(2);
                    self.hub_page_open = true;
                    self.hub_page_wheel_zoom = PAGE_FOCUS_ZOOM;
                    self.hub_card_focus = Some(2);
                    self.page_mix.jump_to(1.0);
                    self.pl_mix.jump_to(0.0);
                    self.hub_detail_closing = false;
                    self.hub_album = None;
                    self.hub_playlist = None;
                } else if returned_to_canvas {
                    self.page_origin_camera = None;
                }
                active = true;
            }
        } else {
            if page_changed || rebase {
                let reveal = self.page_progress();
                if let Some(cards) = old_cards {
                    let owner = self.page_owner();
                    let play_open = page_target > 0.0 && owner == Some(2);
                    let play_close = page_target == 0.0
                        && (owner == Some(2)
                            || self.play_closing
                            || self.play_morph.is_some());
                    if play_open || play_close {
                        let to = if play_open {
                            self.page_rect()
                        } else {
                            self.projected_card_at_camera_target(2)
                        };
                        if (page_target - reveal).abs() > 1e-4 {
                            self.play_morph =
                                Some(PlayMorph::new(cards[2], to, reveal, page_target));
                        } else if rebase {
                            self.play_morph = None;
                        }
                    } else if page_target > 0.0 {
                        self.play_morph = None;
                        self.play_closing = false;
                    }
                }
                if let Some((owner, old_cards)) = self.page_owner().zip(old_cards) {
                    if page_target != reveal || (rebase && self.hub_returning) {
                        self.hub_card_path = Some(CardPath {
                            owner,
                            cards: std::array::from_fn(|index| {
                                let mut from = old_cards[index];
                                let to = if index == 2 && self.play_morph.is_some() {
                                    old_cards[index]
                                } else {
                                    match (page_target > 0.0, index == owner) {
                                        (true, true) => self.page_rect(),
                                        (true, false) => depth::recede(
                                            from, old_cards[owner], 1. - depth::depth(reveal),
                                        ),
                                        (false, _) => {
                                            let landing = self.projected_card_at_camera_target(index);
                                            // A hidden card may have moved while another room was
                                            // open. Reconstruct it from the current landing slot.
                                            if index != owner && self.entity_fade(index) < 0.001 {
                                                from = depth::recede(landing,
                                                    self.projected_card_at_camera_target(owner),
                                                    depth::depth(reveal));
                                            }
                                            landing
                                        }
                                    }
                                };
                                forma_ui::AnchoredRectMorph::new(from, to)
                            }),
                            from_reveal: reveal,
                            to_reveal: page_target,
                        });
                    }
                }
                self.page_mix.retarget(page_target);
            }
            if self.page_mix.step(dt) {
                active = true;
            }
            if self.hub_returning && self.page_mix.is_settled() && !camera_moving {
                self.hub_card_path = None;
                self.page_exchange = None;
                self.library_nav.release_unused_rows();
                self.hub_page_target = None;
                self.hub_returning = false;
                self.page_origin_camera = None;
            }
            if self.play_morph.is_some()
                && self.hub_play_handoff.is_none()
                && self.page_mix.is_settled()
                && !camera_moving
            {
                self.play_morph = None;
                self.play_closing = false;
                active = true;
            }
            let detail_open = match self.page_owner() {
                Some(1) => self.hub_album.is_some(),
                Some(RECOMMENDATIONS) => self.hub_playlist.is_some(),
                _ => false,
            };
            let pl_target = if detail_open && !self.hub_detail_closing && self.page_progress() > 0.28 {
                1.0
            } else {
                0.0
            };
            self.pl_mix.retarget(pl_target);
            if self.pl_mix.step(dt) {
                active = true;
            }
            if self.hub_detail_closing && self.pl_mix.is_settled() {
                self.hub_detail_closing = false;
                self.hub_album = None;
                self.hub_playlist = None;
            }

        }

        for i in 0..MAX_SLOTS {
            if self.hub_slot_pending[i] {
                self.hub_slot_delay[i] = if self.reduced { 0.0 } else { self.hub_slot_delay[i] - dt };
                if self.hub_slot_delay[i] <= 0.0 {
                    self.hub_slot_pending[i] = false;
                    let (tx, ty, to) = (
                        self.hub_slot_tx[i],
                        self.hub_slot_ty[i],
                        self.hub_slot_to[i],
                    );
                    self.hub_slots[i][0].retarget(tx);
                    self.hub_slots[i][1].retarget(ty);
                    self.hub_slots[i][2].retarget(to);
                    active = true;
                }
            }
            for s in &mut self.hub_slots[i] {
                s.set_reduced(self.reduced);
                if s.step(dt) {
                    active = true;
                }
            }
        }

        active
    }

    fn start_card_return(&mut self, root: usize) {
        let (sw, sh) = self.space_size();
        let layout = self.hub_layout(self.hub_canvas.viewport);
        for (i, [x, y, w, h]) in layout.cards.into_iter().enumerate() {
            if i == root || self.reduced {
                self.hub_in[i].jump_to(1.0);
                self.hub_in_off[i] = [0.0, 0.0];
                self.hub_in_delay[i] = 0.0;
            } else {
                self.hub_in[i].jump_to(0.0);
                self.hub_in_off[i] = [
                    ((x + w * 0.5) / (layout.width * 0.5)) * (sw * 0.045).clamp(16.0, 52.0),
                    ((y + h * 0.5) / (layout.height * 0.5)) * (sh * 0.035).clamp(12.0, 32.0),
                ];
                self.hub_in_delay[i] = 0.016 + i as f32 * 0.012;
            }
        }
    }

    /* ══════════ interaction ══════════ */

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.immersive.sheet_open {
            self.close_control_center(cx);
            return true;
        }
        if self.search_open {
            self.close_search(cx);
            return true;
        }
        if self.login_open {
            self.close_login(cx);
            return true;
        }
        if self.overlay.read(cx).is_visible() {
            self.overlay.update(cx, |o, cx| o.close(cx));
            cx.notify();
            return true;
        }
        if self.hub_play_handoff.is_some() {
            self.redirect_play_handoff(false, cx);
            return true;
        }
        if self.settings_open {
            self.settings_open = false;
            cx.notify();
            return true;
        }
        if !self.hub_stack.is_empty() {
            self.hub_close_top(cx);
            return true;
        }
        if self.immersive.back_to_cover && self.lyrics_view && self.hub_page_open
            && self.page_owner() == Some(2) && !self.immersive.enabled {
            self.show_player_face(false, cx);
            return true;
        }
        if self.atlas.open && self.page_owner() == Some(1) {
            if self.atlas.back() {
                cx.notify();
            } else {
                self.close_atlas(cx);
            }
            return true;
        }
        // A second Back belongs to the parent even while the drawer is leaving.
        if !self.hub_detail_closing && (self.hub_album.is_some() || self.hub_playlist.is_some()) {
            self.close_collection_detail(cx);
            return true;
        }
        if self.hub_card_focus.is_some() || self.hub_page_target.is_some() {
            self.unfocus(cx);
            return true;
        }
        false
    }

    pub fn hub_key(&mut self, key: &str, cx: &mut Context<Self>) {
        match key {
            "escape" | "backspace" => {
                self.navigate_back(cx);
            }
            "space" if self.hub_stack.is_empty()
                && ((self.hub_page_open && (self.page_owner() == Some(2) || self.atlas.open))
                    || (!self.hub_page_open && self.hub_card_focus.is_none())) =>
            {
                self.toggle_play_in(false, cx);
            }
            "left" if self.hub_page_open && self.page_owner() == Some(2) => {
                let target = (self.snap.position as f32 - 5.0).max(0.0);
                self.commit_seek(target, cx);
            }
            "right" if self.hub_page_open && self.page_owner() == Some(2) => {
                self.commit_seek(self.snap.position as f32 + 5.0, cx);
            }
            "up" if self.hub_page_open && self.page_owner() == Some(2) => {
                self.adjust_volume(0.05, cx);
            }
            "down" if self.hub_page_open && self.page_owner() == Some(2) => {
                self.adjust_volume(-0.05, cx);
            }
            "m" if self.hub_page_open && self.page_owner() == Some(2) => {
                self.toggle_mute(cx);
            }
            "enter" | "space" => {
                if self.hub_stack.is_empty() {
                    if let Some(i) = self.hub_card_focus {
                        self.activate_canvas_card(i, cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn close_collection_detail(&mut self, cx: &mut Context<Self>) {
        self.hub_detail_closing = true;
        self.album_tools = false;
        cx.notify();
    }

    fn fit_zoom(&self) -> f32 {
        let (sw, sh) = self.space_size();
        Self::fit_zoom_for([sw, sh])
    }

    fn fit_zoom_for([width, height]: [f32; 2]) -> f32 {
        let layout = HubLayout::for_viewport([width, height]);
        let margin = (width.min(height) * 0.018).clamp(8.0, 16.0);
        ((width - margin) / layout.width)
            .min((height - margin) / layout.height)
            .clamp(ZMIN, 1.32)
    }

    fn is_overview_pose(center: [f32; 2], zoom: f32, viewport: [f32; 2]) -> bool {
        (zoom - Self::fit_zoom_for(viewport)).abs() < 0.01
            && (center[0] - OVERVIEW_CENTER[0]).abs() < 0.1
            && (center[1] - OVERVIEW_CENTER[1]).abs() < 0.1
    }

    fn page_return_pose(&self) -> ([f32; 2], f32) {
        match self.page_origin_camera {
            Some(PageOriginCamera::Positioned { center, zoom, viewport, anchor }) => {
                if viewport == self.hub_canvas.viewport {
                    return (center, zoom);
                }
                let before = self.hub_layout(viewport).card_center(anchor);
                let after = self.hub_layout(self.hub_canvas.viewport).card_center(anchor);
                (std::array::from_fn(|axis| center[axis] + (after[axis] - before[axis])),
                    zoom.max(self.fit_zoom()))
            }
            Some(PageOriginCamera::Overview) | None => (OVERVIEW_CENTER, self.fit_zoom()),
        }
    }

    fn remember_page_origin(&mut self, anchor: usize) {
        if self.page_origin_camera.is_some() || self.hub_returning {
            return;
        }
        let camera = self.hub_canvas.camera();
        self.page_origin_camera = Some(if Self::is_overview_pose(
            camera.center, camera.zoom, camera.viewport,
        ) {
            PageOriginCamera::Overview
        } else {
            PageOriginCamera::Positioned {
                center: camera.center,
                zoom: camera.zoom,
                viewport: camera.viewport,
                anchor,
            }
        });
    }

    fn page_rect(&self) -> [f32; 4] {
        let [sw, sh] = self.hub_canvas.viewport;
        let inset = (sw.min(sh) * 0.028).clamp(12.0, 24.0);
        let width = (sw - inset * 2.0).clamp(1.0, 1480.0);
        [(sw - width) / 2.0, inset, width, (sh - inset * 2.0).max(1.0)]
    }

    /// How far the focused card has zoomed into its page (0 = overview,
    /// 1 = the information is laid out on the card itself).
    fn page_progress(&self) -> f32 {
        self.page_mix.value().clamp(0.0, 1.0)
    }

    fn inside_page(&self, local: [f32; 2]) -> bool {
        let p = self.page_rect();
        local[0] >= p[0]
            && local[0] <= p[0] + p[2]
            && local[1] >= p[1]
            && local[1] <= p[1] + p[3]
    }

    /// The entity the camera is looking at: wheel zoom (no click needed)
    /// expands the card that sits under the viewport centre.
    fn page_owner(&self) -> Option<usize> {
        self.hub_page_target
    }

    #[cfg(test)]
    pub(crate) fn hub_playback_stage_open(&self) -> bool {
        self.hub_page_open && self.page_owner() == Some(2) && self.page_progress() >= 0.99
    }

    pub(crate) fn card_page_progress(&self, index: usize) -> f32 {
        if let Some(handoff) = &self.hub_play_handoff {
            if handoff.full_page(index) {
                return 1.0;
            }
            if index == 2 {
                return handoff.value();
            }
            if handoff.source == Some(index) {
                return handoff.source_reveal();
            }
            return 0.0;
        }
        if index == 2 && self.play_morph.is_some() {
            return self.page_progress();
        }
        if self.page_owner() == Some(index) || self.exchange_layer(index) {
            self.page_progress()
        } else { 0.0 }
    }

    /// Stable content side for cards whose inner layout should not interpolate
    /// between overview and page grids.
    fn card_page_state(&self, index: usize) -> f32 {
        if self.hub_page_open && (self.page_owner() == Some(index) || self.exchange_layer(index)) {
            1.0
        } else if index == 2
            && self
                .hub_play_handoff
                .as_ref()
                .is_some_and(|handoff| handoff.progress.target() > 0.5)
        {
            1.0
        } else {
            0.0
        }
    }

    /// Cards that are not being expanded fade out as another one becomes the
    /// page, so camera zoom never stacks two big surfaces on top of each other.
    fn entity_fade(&self, i: usize) -> f32 {
        if let Some(handoff) = &self.hub_play_handoff {
            let t = handoff.value();
            if i == 2 {
                return lerp(handoff.play_opacity, 1.0, t);
            }
            if handoff.source == Some(i) {
                return 1.0 - t;
            }
            let initial = if handoff.source.is_some() {
                1.0 - smooth_progress(handoff.source_progress, 0.0, 0.52)
            } else {
                1.0
            };
            return initial * (1.0 - t);
        }
        if let Some(exchange) = &self.page_exchange {
            return lerp(1., exchange.weight(i), smooth_progress(self.page_progress(), 0., 0.52));
        }
        match self.page_owner() {
            Some(o) if o != i => 1.0 - smooth_progress(self.page_progress(), 0.0, 0.52),
            _ => 1.0,
        }
    }

    pub(crate) fn focus_entity(&mut self, i: usize, cx: &mut Context<Self>) {
        self.cancel_eq_drag();
        self.atlas.open = false;
        if self.page_owner() == Some(2) && self.page_progress() > 0.001 {
            self.play_closing = true;
        }
        let center = self.hub_layout(self.hub_canvas.viewport).card_center(i);
        self.hub_card_focus = Some(i);
        self.hub_page_open = false;
        self.hub_returning = false;
        self.hub_page_target = Some(i);
        if i != 1 {
            self.hub_album = None;
        }
        if i != RECOMMENDATIONS {
            self.hub_playlist = None;
        }
        self.hub_canvas.focus(
            center,
            (self.fit_zoom() * 1.18).clamp(1.02, 1.32),
        );
        cx.notify();
    }

    fn exchange_layer(&self, index: usize) -> bool {
        self.page_exchange.as_ref().is_some_and(|s| s.weight(index) > 0.001)
    }

    fn show_song_surface(&self) -> bool {
        self.library_nav.songs || self.page_exchange.as_ref().is_some_and(|page| {
            page.departing_songs && page.weight(1) > 0.001
        })
    }

    fn open_canvas_page(&mut self, index: usize, cx: &mut Context<Self>) {
        let leaving_songs = self.page_owner() == Some(1) && self.library_nav.songs;
        if index != 1 {
            self.library_nav.songs = false;
            self.atlas.open = false;
        }
        if self.hub_page_open && self.page_owner() == Some(index) {
            return;
        }
        self.cancel_eq_drag();
        if self.page_owner() == Some(2) && index != 2 && self.page_progress() > 0.001 {
            self.play_closing = true;
        }
        if index == 2 {
            self.play_closing = false;
        } else {
            self.play_return = None;
        }
        if let Some(previous) = self.page_owner().filter(|&i| i != index) {
            let progress = self.page_progress();
            if self.hub_page_open && !self.reduced && progress >= 0.52 {
                let layout = self.hub_layout(self.hub_canvas.viewport);
                let rect = self.visual_card_rect(previous);
                let exchange = self.page_exchange.get_or_insert_with(|| PageExchange::new(
                    previous, rect, progress, std::array::from_fn(|i| layout.card_center(i)),
                ));
                exchange.departing_songs |= leaving_songs;
                exchange.retarget(index);
                self.hub_card_path = None;
                self.play_morph = None;
                self.play_closing = false;
            } else {
                self.page_exchange = None;
            }
        }
        if !self.show_song_surface() {
            self.library_nav.release_unused_rows();
        }
        self.remember_page_origin(index);
        if index == 3 {
            #[cfg(windows)]
            crate::lyrics_page::prepare_specimen(self.lyric_style, self.lyric_fonts.get(self.lyric_style), cx);
            self.refresh_output_devices(cx);
        }
        let center = self.hub_layout(self.hub_canvas.viewport).card_center(index);
        self.hub_card_focus = Some(index);
        self.hub_page_target = Some(index);
        self.hub_page_open = true;
        self.hub_page_wheel_zoom = PAGE_FOCUS_ZOOM;
        self.hub_returning = false;
        self.hub_canvas.focus(center, PAGE_FOCUS_ZOOM);
        cx.notify();
    }

    fn activate_canvas_card(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == SEARCH {
            self.open_search_from(false, cx);
        } else if index == 2 {
            self.show_player_face(false, cx);
        } else {
            // Single-click direct open: inner controls stop propagation so they
            // remain directly interactive in overview; clicking the card surface
            // or header morphs straight into the room without a 2-click dim step.
            self.open_canvas_page(index, cx);
        }
    }

    fn unfocus(&mut self, cx: &mut Context<Self>) {
        self.cancel_eq_drag();
        self.atlas.open = false;
        if self.page_owner() == Some(2)
            && let Some(mut route) = self.play_return.take()
            && let Some(origin) = route.resume
        {
            if let Some(album) = route.album.as_mut()
                && (album.song != self.stage_song_id() || self.lyrics_view)
            {
                album.artwork = None;
                album.printed = None;
            }
            self.hub_album = origin.detail.filter(|_| origin.page == 1);
            self.hub_playlist = origin.detail.filter(|_| origin.page == RECOMMENDATIONS);
            self.hub_page_target = Some(origin.page);
            self.hub_card_focus = Some(origin.page);
            self.hub_page_wheel_zoom = PAGE_FOCUS_ZOOM;
            self.hub_detail_closing = false;
            self.pl_mix.jump_to(if origin.detail.is_some() { 1.0 } else { 0.0 });
            route.source_progress = 1.0;
            route.play_opacity = 0.0;
            route.camera_center = self.hub_layout(self.hub_canvas.viewport).card_center(origin.page);
            route.camera_zoom = PAGE_FOCUS_ZOOM;
            self.hub_play_handoff = Some(route);
            self.redirect_play_handoff(false, cx);
            return;
        }
        if self.page_owner() == Some(2) && self.page_progress() > 0.001 {
            self.play_closing = true;
        }
        if self.hub_play_handoff.is_some() {
            self.redirect_play_handoff(false, cx);
            return;
        }
        self.hub_card_focus = None;
        self.hub_page_open = false;
        self.hub_returning = self.hub_page_target.is_some();
        self.hub_detail_closing = self.hub_playlist.is_some() || self.hub_album.is_some();
        let (center, zoom) = self.page_return_pose();
        self.hub_canvas.focus(center, zoom);

        cx.notify();
    }

    pub fn hub_click(&mut self, local: [f32; 2], cx: &mut Context<Self>) {
        if self.search_open || self.search_mix.value() > 0.0 || self.hub_play_handoff.is_some() {
            return;
        }
        if !self.hub_stack.is_empty() {
            // Clicking the canvas around the floating card returns to the space.
            let (_, panel) = self.slots();
            let inside = local[0] >= panel[0]
                && local[0] <= panel[0] + panel[2]
                && local[1] >= panel[1]
                && local[1] <= panel[1] + panel[3];
            if !inside {
                self.hub_close_top(cx);
            }
            return;
        }
        // An exiting page can be pulled back in by clicking its visible surface.
        if self.hub_returning {
            if let Some(owner) = self.hit_entity(local)
                && self.page_owner() == Some(owner)
                && self.entity_visible(owner)
            {
                self.hub_detail_closing = false;
                self.open_canvas_page(owner, cx);
            }
            return;
        }
        if self.hub_page_open && self.page_progress() > 0.05 && self.inside_page(local) {
            return;
        }
        if let Some(i) = self.hit_entity(local) {
            self.activate_canvas_card(i, cx);
        } else {
            self.unfocus(cx);
        }
    }

    /// Selecting a face never restarts the track or replaces the queue. When
    /// entering from another page, reuse its existing return route.
    pub(crate) fn show_player_face(&mut self, lyrics: bool, cx: &mut Context<Self>) {
        if !self.immersive.enabled && (!lyrics || !self.lyrics_view || self.page_owner() != Some(2)) {
            self.immersive.back_to_cover = lyrics && !self.lyrics_view
                && self.hub_page_open && self.page_owner() == Some(2) && self.page_progress() > 0.98;
        }
        self.set_lyrics_view(lyrics, cx);
        if self.immersive.enabled {
            return;
        }
        if self.hub_play_handoff.is_some()
            || (self.page_owner().is_some_and(|owner| owner != 2) && self.page_progress() > 0.0)
        {
            self.start_play_handoff(true, cx);
        } else {
            self.open_canvas_page(2, cx);
        }
    }

    pub(crate) fn toggle_player_lyrics(&mut self, cx: &mut Context<Self>) {
        self.show_player_face(!self.player_showing_lyrics(), cx);
    }

    pub(crate) fn player_showing_lyrics(&self) -> bool {
        self.lyrics_view && (self.immersive.enabled
            || (self.hub_page_open && self.page_owner() == Some(2))
            || self.hub_play_handoff.as_ref().is_some_and(|h| h.progress.target() == 1.0))
    }

    pub(crate) fn goto_play_room(&mut self, cx: &mut Context<Self>) {
        self.start_play_handoff(false, cx);
    }

    fn start_play_handoff(&mut self, shortcut: bool, cx: &mut Context<Self>) {
        self.hub_stack.clear();
        self.play_morph = None;
        self.play_closing = false;
        if self.hub_play_handoff.is_some() {
            self.redirect_play_handoff(true, cx);
            return;
        }
        if self.page_owner() == Some(2) {
            self.open_canvas_page(2, cx);
            return;
        }
        self.remember_page_origin(self.page_owner().unwrap_or(2));
        let source = self.page_owner().filter(|_| self.page_progress() > 0.0);
        let mut progress = navigation::transition(0.0);
        progress.set_reduced(self.reduced);
        let play_opacity = self.entity_fade(2);
        let mut play_rect = self.visual_card_rect(2);
        if play_opacity < 0.01 {
            // A fully obscured playback card can enter from the nearby edge
            // rather than travelling across several screen widths at once.
            let [page_x, page_y, page_w, page_h] = self.page_rect();
            play_rect[2] = play_rect[2].min(page_w * 0.55);
            play_rect[3] = play_rect[3].min(page_h * 0.90);
            play_rect[0] = play_rect[0].clamp(
                page_x - play_rect[2] * 0.24,
                page_x + page_w - play_rect[2] * 0.76,
            );
            play_rect[1] = play_rect[1].clamp(
                page_y,
                page_y + page_h - play_rect[3],
            );
        }
        let album = (source == Some(1) && self.hub_album.is_some()
            && self.collection_view == CollectionView::Albums
            && self.pl_mix.value() > 0.96 && !self.hub_detail_closing)
            .then(|| {
                let art = if self.lyrics_view || self.reduced { None } else { self.active_play_cover() };
                let mut transfer=AlbumTransition::new(self.stage_song_id(), art);
                if !self.lyrics_view && !self.reduced && transfer.artwork.is_none(){
                    transfer.printed=self.current_sleeve();
                }
                transfer
            });
        let resume = source
            .filter(|_| album.is_some() || (shortcut && self.hub_page_open))
            .map(|page| PlaybackOrigin {
                page,
                detail: match page {
                    _ if self.hub_detail_closing => None,
                    1 => self.hub_album,
                    RECOMMENDATIONS => self.hub_playlist,
                    _ => None,
                },
            });
        self.hub_play_handoff = Some(PlayHandoff {
            album,
            resume,
            progress,
            source,
            source_rect: source.map_or([0.0; 4], |i| self.visual_card_rect(i)),
            source_target_rect: source.map_or([0.0; 4], |i| {
                self.projected_card_for(i, forma_ui::Camera::new(self.hub_canvas.viewport, ZMAX * 0.86, [12.0, 0.0]))
            }),
            source_progress: self.page_progress(),
            play_rect,
            play_opacity,
            camera_center: [self.hub_canvas.center[0].target, self.hub_canvas.center[1].target],
            camera_zoom: self.hub_canvas.zoom.target,
        });
        self.redirect_play_handoff(true, cx);
    }

    fn redirect_play_handoff(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(handoff) = self.hub_play_handoff.as_mut() else { return };
        let (center, zoom, target) = if forward {
            ([12.0, 0.0], ZMAX * 0.86, 1.0)
        } else {
            (handoff.camera_center, handoff.camera_zoom, 0.0)
        };
        handoff.progress.retarget(target);
        self.hub_returning = false;
        self.hub_canvas.focus(center, zoom);
        cx.notify();
    }

    pub(crate) fn open_room(&mut self, i: usize, cx: &mut Context<Self>) {
        if !self.hub_stack.is_empty() {
            return;
        }
        let origin = self.entity_screen_rect(i, 1.0);
        let mut prog = navigation::transition(0.0);
        prog.retarget(1.0);
        let room = room_kind(i);
        self.hub_stack.push(Expansion {
            room,
            entity: None,
            root: i,
            origin,
            prog,
            closing: false,
        });
        if room == Room::Library {
            self.layout_library(true);
        }
        cx.notify();
    }

    fn lib_count(&self) -> usize {
        match self.hub_lib_kind {
            LibKind::Songs => self.tracks.len(),
            LibKind::Albums => self.album_shelf.len(),
            LibKind::Artists => self.artist_shelf.len(),
        }
    }

    fn lib_metrics(&self, w: f32, h: f32) -> (usize, f32, f32) {
        let count = self.lib_count().max(1);
        let cols: usize = if w >= 720.0 {
            ((w / 200.0).floor() as usize).clamp(4, 7)
        } else if w >= 430.0 {
            3
        } else {
            2
        };
        let tw = ((w - GRID_PAD * 2.0 - (cols.saturating_sub(1)) as f32 * TILE_GAP)
            / cols as f32)
            .clamp(96.0, 190.0);
        let rows = ((count + cols - 1) / cols).max(1) as f32;
        let avail = (h - GRID_TOP - 8.0).max(60.0);
        let th = ((avail - (rows - 1.0) * TILE_GAP) / rows).clamp(64.0, TILE_H);
        (cols, tw, th)
    }

    pub fn layout_library(&mut self, animate: bool) {
        let (_, panel) = self.slots();
        let pw = panel[2];
        let room_h = panel[3];
        let (cols, tw, th) = self.lib_metrics(pw, room_h);
        let count = self.lib_count();
        for i in 0..MAX_SLOTS {
            let (tx, ty, to) = if i < count {
                let col = (i % cols) as f32;
                let row = (i / cols) as f32;
                (col * (tw + TILE_GAP), row * (th + TILE_GAP), 1.0)
            } else {
                (self.hub_slot_tx[i], self.hub_slot_ty[i], 0.0)
            };
            self.hub_slot_tx[i] = tx;
            self.hub_slot_ty[i] = ty;
            self.hub_slot_to[i] = to;
            if animate {
                self.hub_slot_delay[i] = 0.02 + i as f32 * 0.045;
                self.hub_slot_pending[i] = true;
            } else {
                self.hub_slots[i][0].jump_to(tx);
                self.hub_slots[i][1].jump_to(ty);
                self.hub_slots[i][2].jump_to(to);
                self.hub_slot_pending[i] = false;
            }
        }
    }

    fn switch_lib_kind(&mut self, kind: LibKind, cx: &mut Context<Self>) {
        if self.hub_lib_kind == kind {
            return;
        }
        self.hub_lib_kind = kind;
        self.hub_lib_sel = None;
        let idx = match kind {
            LibKind::Songs => 0,
            LibKind::Albums => 1,
            LibKind::Artists => 2,
        };
        for (i, r) in lib_pill_targets(idx).into_iter().enumerate() {
            self.hub_lib_morph.retarget(i as u64, r, 6.0, 0.0);
        }
        self.layout_library(true);
        cx.notify();
    }

    pub(crate) fn open_entity(&mut self, kind: LibKind, idx: usize, cx: &mut Context<Self>) {
        if self.hub_stack.len() != 1 {
            return;
        }
        let (_, panel) = self.slots();
        let pw = panel[2];
        let room_h = panel[3];
        let (cols, tw, th) = self.lib_metrics(pw, room_h);
        let col = (idx % cols) as f32;
        let row = (idx / cols) as f32;
        // Space-local rect of the tile: panel slot + room-local grid.
        let origin = [
            panel[0] + GRID_PAD + col * (tw + TILE_GAP),
            panel[1] + GRID_TOP + row * (th + TILE_GAP),
            tw,
            th,
        ];
        let mut prog = navigation::transition(0.0);
        prog.retarget(1.0);
        self.hub_lib_sel = Some(idx);
        self.hub_stack.push(Expansion {
            room: Room::Library,
            entity: Some((kind, idx)),
            root: 1,
            origin,
            prog,
            closing: false,
        });
        cx.notify();
    }

    pub fn hub_close_top(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = self.hub_stack.last_mut() {
            e.closing = true;
            e.prog.retarget(0.0);
            cx.notify();
        }
    }

    /* ══════════ rendering ══════════ */

    fn collection_expanded_scroll_ready(&self) -> bool {
        self.hub_page_open
            && self.page_owner() == Some(1)
            && self.page_mix.is_settled()
            && self.page_progress() >= 0.999
            && !self.hub_returning
            && self.hub_play_handoff.is_none()
            && self.hub_album.is_none()
    }

    fn collection_compact_scroll_ready(&self) -> bool {
        !self.hub_page_open
            && self.hub_card_focus.is_none()
            && self.hub_page_target.is_none()
            && self.page_mix.is_settled()
            && self.page_progress() <= 0.001
            && !self.hub_returning
            && self.hub_play_handoff.is_none()
            && self.hub_album.is_none()
            && self.hub_canvas.zoom.target <= self.fit_zoom() + 0.01
    }

    fn wheel_scroll_surface(&self, position: gpui::Point<gpui::Pixels>) -> Option<gpui::ScrollHandle> {
        if self.hub_returning || !self.hub_stack.is_empty() {
            return None;
        }
        let local = [
            f32::from(position.x) - SPACE_INSET,
            f32::from(position.y) - self.content_top - SPACE_INSET,
        ];
        let scroll = match self.hit_entity(local)? {
            0 if self.hub_page_open
                && self.page_owner() == Some(0)
                && self.page_mix.is_settled()
                && self.page_progress() >= 0.999 =>
            {
                self.hub_queue_scroll.0.borrow().base_handle.clone()
            }
            1 if self.library_nav.songs && self.collection_expanded_scroll_ready() => self.library_nav.scroll.0.borrow().base_handle.clone(),
            1 if self.collection_expanded_scroll_ready() => self.hub_shelf_scroll.clone(),
            1 if self.collection_compact_scroll_ready() => self.hub_compact_shelf_scroll.clone(),
            3 if self.hub_page_open
                && self.page_owner() == Some(3)
                && self.page_mix.is_settled() =>
            {
                self.settings_scroll().clone()
            }
            RECOMMENDATIONS
                if self.hub_page_open
                    && self.page_owner() == Some(RECOMMENDATIONS)
                    && self.page_mix.is_settled()
                    && self.hub_playlist.is_none() =>
            {
                self.hub_recommendations_scroll.clone()
            }
            _ => return None,
        };
        scroll.bounds().contains(&position).then_some(scroll)
    }

    fn zoom_from_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.editor.visible() || self.immersive.sheet_open
            || (self.hub_page_open && self.page_owner()==Some(3) && !event.modifiers.control)
            || (self.atlas.open && self.page_owner()==Some(1)) {
            return;
        }
        if self.full_seek_preview.get().is_some() {
            return;
        }
        if self.search_open || self.search_mix.value() > 0.0 || self.login_open || self.overlay.read(cx).is_visible() {
            return;
        }
        let lines = match event.delta {
            ScrollDelta::Lines(point) => point.y,
            ScrollDelta::Pixels(point) => f32::from(point.y) / 36.0,
        };
        if lines.abs() < 1e-3 {
            return;
        }
        if (self.hub_album.is_some() && !self.hub_detail_closing && self.page_owner() == Some(1))
            || (self.hub_playlist.is_some()
                && !self.hub_detail_closing
                && self.page_owner() == Some(RECOMMENDATIONS))
        {
            return;
        }
        if self.hub_play_handoff.is_some() {
            self.redirect_play_handoff(lines > 0.0, cx);
            return;
        }
        let local = [
            f32::from(event.position.x) - SPACE_INSET,
            f32::from(event.position.y) - self.content_top - SPACE_INSET,
        ];
        if self.hub_returning {
            if lines > 0.0 {
                if let Some(owner) = self.page_owner() {
                    self.hub_detail_closing = false;
                    self.open_canvas_page(owner, cx);
                }
            }
            return;
        }
        if self.hub_page_open {
            // Consume the wheel distance for the collapse gesture without
            // retargeting a camera behind the screen-space card.
            self.hub_page_wheel_zoom =
                (self.hub_page_wheel_zoom * (lines * 0.06).exp()).min(PAGE_FOCUS_ZOOM);
            if self.hub_page_wheel_zoom <= 1.18 {
                self.unfocus(cx);
            }
            return;
        }

        let zoom = self.hub_canvas.zoom.target;
        let target = (zoom * (lines * 0.06).exp()).clamp(self.fit_zoom(), ZMAX);
        if (target - zoom).abs() < 1e-4 {
            return;
        }
        if lines > 0.0 && self.page_owner().is_none() {
            self.hub_page_target = self.hit_entity(local).filter(|&index| index != SEARCH);
        }
        if let Some(owner) = self.page_owner() {
            if target >= 1.40 && lines > 0.0 {
                self.open_canvas_page(owner, cx);
                return;
            }
            if lines < 0.0 && target <= self.fit_zoom() {
                self.unfocus(cx);
                return;
            }
            let center = self.hub_layout(self.hub_canvas.viewport).card_center(owner);
            self.hub_canvas.focus(center, target);
        } else {
            self.hub_canvas.zoom_at(target, local);
        }
        self.clamp_camera();
        cx.notify();
    }

    pub(crate) fn song_search_input(&self) -> Option<&gpui::Entity<forma_ui::SearchInput>> {
        if self.library_nav.songs && self.page_owner() == Some(1) && !self.search_open {
            self.library_nav.input.as_ref()
        } else {
            None
        }
    }

    pub fn render_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let exps = self.hub_stack.clone();
        let capture_zoom = cx.listener(|this, event: &ScrollEvent, _, cx| {
            // Let EQ controls and the device list keep ordinary wheel events
            // even at a scroll boundary. Ctrl+wheel still navigates the desk.
            if (this.hub_page_open && this.page_owner()==Some(3) && !event.modifiers.control)
                || (this.atlas.open && this.page_owner() == Some(1)) {
                return;
            }
            if this.editor.visible() || this.immersive.sheet_open || this.search_open || this.search_mix.value() > 0.0
                || this.login_open || this.online_open || this.overlay.read(cx).is_visible() {
                return;
            }
            let album_open = this.hub_album.is_some()
                && !this.hub_detail_closing
                && this.page_owner() == Some(1);
            let playlist_open = this.hub_playlist.is_some()
                && !this.hub_detail_closing
                && this.page_owner() == Some(RECOMMENDATIONS);
            if event.touch_phase == gpui::TouchPhase::Started {
                this.content_wheel_scroll = None;
            }
            let vertical_delta = match event.delta {
                ScrollDelta::Lines(p) if p.y.abs() >= p.x.abs() => p.y,
                ScrollDelta::Pixels(p) if p.y.abs() >= p.x.abs() => f32::from(p.y),
                _ => 0.0,
            };
            let down = vertical_delta < 0.0;
            let now = std::time::Instant::now();
            let scrolling = this.content_wheel_scroll.is_some_and(|last| {
                now.duration_since(last).as_millis() < 180
            });
            if down && this.album_wheel_close.is_some_and(|last| now.duration_since(last).as_millis() < 180) {
                this.album_wheel_close = Some(now);
                cx.stop_propagation();
                return;
            }
            if down && (album_open || playlist_open) {
                let list = if album_open {
                    this.album_tracks_scroll.0.borrow().base_handle.clone()
                } else {
                    this.recommendation_tracks_scroll.0.borrow().base_handle.clone()
                };
                if !event.modifiers.control && list.bounds().contains(&event.position) {
                    if list.max_offset().y + list.offset().y > px(1.0) {
                        this.content_wheel_scroll = Some(now);
                        return;
                    }
                    if scrolling {
                        this.content_wheel_scroll = Some(now);
                        cx.stop_propagation();
                        return;
                    }
                }
                this.album_wheel_close = Some(now);
                this.close_collection_detail(cx);
                cx.stop_propagation();
                return;
            }
            if event.modifiers.control {
                this.zoom_from_wheel(event, cx);
                cx.stop_propagation();
                return;
            }
            if vertical_delta.abs() > 0.0 && !album_open && !playlist_open
                && let Some(scroll) = this.wheel_scroll_surface(event.position)
            {
                match surface_wheel_action(
                    vertical_delta,
                    f32::from(scroll.offset().y),
                    f32::from(scroll.max_offset().y),
                    this.hub_page_open,
                    scrolling,
                ) {
                    SurfaceWheelAction::Scroll => {
                        if (down && scroll.max_offset().y + scroll.offset().y > px(1.0))
                            || (!down && scroll.offset().y < px(-1.0))
                        {
                            this.content_wheel_scroll = Some(now);
                        }
                        return;
                    }
                    SurfaceWheelAction::Absorb => {
                        this.content_wheel_scroll = Some(now);
                    }
                    SurfaceWheelAction::Zoom => {
                        if down && this.hub_page_open {
                            this.album_wheel_close = Some(now);
                            this.unfocus(cx);
                        } else {
                            this.zoom_from_wheel(event, cx);
                        }
                    }
                }
                cx.stop_propagation();
            }
        });
        // An album drawer owns outward zoom before the shelf can consume it.
        let zoom_capture = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Capture
                        && bounds.contains(&event.position)
                    {
                        capture_zoom(event, window, cx);
                    }
                });
            },
        ).absolute().inset_0();

        let mut space = div()
            .id(ElementId::Name("hub:space".into()))
            .relative()
            .h_full()
            .min_w_0()
            .flex_1()
            .min_h(px(160.0))
            .rounded(px(RadiusScale::CHIP))
            .overflow_hidden()
            .track_focus(&self.hub_focus)
            .child(zoom_capture)
            .focus(move |s| s.border_color(rgba(0x1a1d2226)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let key = ev.keystroke.key.as_str();
                if this.naming_district() { return; }
                if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("k") {
                    cx.stop_propagation();
                    this.open_search(cx);
                    return;
                }
                if let Some(input) = this.song_search_input().or_else(|| this.history_search_input(cx)) {
                    let focus = input.read(cx).focus_handle(cx);
                    if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("f") {
                        focus.focus(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if focus.is_focused(window) {
                        if key == "escape" {
                            if !ev.is_held && !input.read(cx).is_composing(cx) {
                                this.hub_focus.focus(window, cx);
                            }
                            cx.stop_propagation();
                        } else if key == "enter" && !input.read(cx).is_composing(cx) {
                            // A live, single-line filter has nothing to submit. Do
                            // not let the text service insert a flattened newline.
                            cx.stop_propagation();
                            window.prevent_default();
                        }
                        // Preserve GPUI text input and the main Tab handler.
                        return;
                    }
                }
                if this.atlas.open && !this.search_open && this.page_owner()==Some(1) {
                    if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("f") {
                        this.focus_atlas_search(window,cx);
                        cx.stop_propagation();
                        return;
                    }
                    if this.atlas_search_editing(window,cx) { return; }
                    if ev.keystroke.modifiers.alt && matches!(key,"left"|"right") {
                        if !ev.is_held { this.atlas.travel(key=="right"); cx.notify(); }
                        cx.stop_propagation();
                        return;
                    }
                }
                if ev.keystroke.modifiers.control
                    && ev.keystroke.modifiers.shift
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.platform
                    && key.eq_ignore_ascii_case("l")
                    && this.desktop_lyrics.is_some()
                {
                    if !ev.is_held {
                        let next = !this.desktop_lyrics_locked;
                        this.set_desktop_lyrics_locked(next, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if matches!(key, "escape" | "backspace") && ev.is_held {
                    cx.stop_propagation();
                    return;
                }
                if this.search_open && key == "escape" {
                    this.close_search(cx);
                    cx.stop_propagation();
                    return;
                }
                // Focused controls commit Enter and Space through their own click on key-up.
                if matches!(key, "space" | "enter") && !this.hub_focus.is_focused(window) {
                    return;
                }
                if key == "space" && (ev.is_held || ev.keystroke.modifiers.modified()
                    || this.search_open || this.login_open || this.immersive.sheet_open
                    || this.overlay.read(cx).is_visible() || this.has_library_modal_open())
                {
                    return;
                }
                let leaving_settings = this.hub_page_open && this.page_owner() == Some(3);
                this.hub_key(key, cx);
                if matches!(key, "escape" | "backspace") {
                    if leaving_settings && !this.hub_page_open {
                        this.hub_focus.focus(window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                if this.wheel_scroll_surface(ev.position).is_none() {
                    this.zoom_from_wheel(ev, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _ev: &MouseDownEvent, _window, cx| {
                    if this.navigate_back(cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    this.hub_drag = None;
                    this.hub_drag_moved = 0.0;
                    this.hub_drag_vel = [0.0, 0.0];
                    this.hub_drag_last = None;
                    if this.search_open || this.search_mix.value() > 0.0 || this.hub_returning {
                        return;
                    }
                    if !this.hub_stack.is_empty() {
                        this.hub_focus.focus(window, cx);
                        return;
                    }
                    let local = [
                        f32::from(ev.position.x) - SPACE_INSET,
                        f32::from(ev.position.y) - this.content_top - SPACE_INSET,
                    ];
                    // Dragging on a card (slider/knob) belongs to its controls, never to
                    // the camera; only empty canvas pans and claims focus.
                    if this.hit_entity(local).is_some()
                        || (this.page_progress() > 0.05 && this.inside_page(local))
                    {
                        if !this.hub_focus.contains_focused(window, cx) {
                            this.hub_focus.focus(window, cx);
                        }
                        return;
                    }
                    this.hub_focus.focus(window, cx);
                    this.hub_drag = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    this.hub_canvas.stop_inertia();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                if !ev.dragging() || this.search_open {
                    this.hub_drag = None;
                    return;
                }
                let Some((lx, ly)) = this.hub_drag else {
                    return;
                };
                let x = f32::from(ev.position.x);
                let y = f32::from(ev.position.y);
                let dx = x - lx;
                let dy = y - ly;
                if dx.abs() + dy.abs() < 0.01 {
                    return;
                }
                this.hub_drag_moved += (dx * dx + dy * dy).sqrt();
                this.hub_drag = Some((x, y));
                let now = std::time::Instant::now();
                if let Some(last) = this.hub_drag_last {
                    let dt = now.duration_since(last).as_secs_f32().max(0.002);
                    if dt < 0.08 {
                        let vx = dx / dt;
                        let vy = dy / dt;
                        this.hub_drag_vel[0] = this.hub_drag_vel[0] * 0.45 + vx * 0.55;
                        this.hub_drag_vel[1] = this.hub_drag_vel[1] * 0.45 + vy * 0.55;
                    } else {
                        this.hub_drag_vel = [0.0, 0.0];
                    }
                }
                this.hub_drag_last = Some(now);
                this.hub_canvas.pan_by([dx, dy]);
                this.clamp_camera();
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    if this.hub_drag.take().is_some()
                        && this.hub_drag_last.is_some_and(|t| t.elapsed().as_millis() < 80)
                    {
                        this.hub_canvas.fling_screen(this.hub_drag_vel);
                        cx.notify();
                    }
                    this.hub_drag_vel = [0.0, 0.0];
                    this.hub_drag_last = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, _cx| {
                    this.hub_drag = None;
                    this.hub_drag_vel = [0.0, 0.0];
                    this.hub_drag_last = None;
                }),
            )
            .on_click(cx.listener(|this, ev: &ClickEvent, _window, cx| {
                if this.hub_drag_moved > 6.0 {
                    return;
                }
                let p = ev.position();
                let local = [
                    f32::from(p.x) - SPACE_INSET,
                    f32::from(p.y) - this.content_top - SPACE_INSET,
                ];
                this.hub_click(local, cx);
            }));

        if exps.is_empty() {
            space = space.children(self.render_canvas_home(window, cx));
        } else {
            // In-canvas stage: the canvas stays present under a soft scrim and
            // the active entity inflates into a floating card.
            space = space.children(self.render_canvas_home(window, cx));
            space = space.child(div().absolute().inset_0().bg(rgba(0xfbfaf650)));
            let n = exps.len();
            let top_prog = exps.last().map(|e| e.prog.value().clamp(0.0, 1.0)).unwrap_or(1.0);
            for (k, e) in exps.iter().enumerate() {
                space = space.child(self.render_expansion(e, k + 1 == n, top_prog, window, cx));
            }
        }

        div()
            .id(ElementId::Name("hub:root".into()))
            .relative()
            .flex()
            .flex_row()
            .px(px(SPACE_INSET)).pt(px(SPACE_INSET)).pb(px(self.hub_bottom_inset()))
            .size_full()
            .on_drop(cx.listener(
                |this, paths: &gpui::ExternalPaths, _window, cx| {
                    if this.editor.visible() || this.has_library_modal_open() {return;}
                    if let Some(first) = paths.paths().first() {
                        let dir = if first.is_dir() {
                            first.clone()
                        } else {
                            first
                                .parent()
                                .map(|p| p.to_path_buf())
                                .unwrap_or_default()
                        };
                        if !dir.as_os_str().is_empty() {
                            this.set_library_dir(dir, cx);
                        }
                    }
                },
            ))
            .child(space)
            .into_any_element()
    }

    /* ══════════ canvas home: three weighted entities + periphery ══════════ */

    fn projected_card_at_camera_target(&self, index: usize) -> [f32; 4] {
        let camera = forma_ui::Camera::new(
            self.hub_canvas.viewport, self.hub_canvas.zoom.target,
            [self.hub_canvas.center[0].target, self.hub_canvas.center[1].target],
        );
        // During a workspace change the visible layout is itself moving.
        // Land on the final slot, never on a snapshot of that intermediate layout.
        let layout = HubLayout::for_viewport_with(
            camera.viewport, self.workspace_preset, &self.workspace_layout,
        );
        let [x, y, w, h] = layout.cards[index];
        let [x, y] = camera.world_to_screen([x, y]);
        [x, y, w * camera.zoom, h * camera.zoom]
    }

    fn projected_card_for(&self, index: usize, camera: forma_ui::Camera) -> [f32; 4] {
        let [x, y, w, h] = self.hub_layout(camera.viewport).cards[index];
        let [x, y] = camera.world_to_screen([x, y]);
        [x, y, w * camera.zoom, h * camera.zoom]
    }

    fn visual_card_rect(&self, i: usize) -> [f32; 4] {
        let entrance = self.hub_in[i].value().clamp(0.0, 1.0);
        let mut rect = self.entity_screen_rect(i, 0.94 + 0.06 * entrance);
        rect[0] += self.hub_in_off[i][0] * (1.0 - entrance);
        rect[1] += self.hub_in_off[i][1] * (1.0 - entrance);
        if let Some(handoff) = &self.hub_play_handoff {
            let t = handoff.value();
            if handoff.full_page(i) {
                return self.page_rect();
            }
            if i == 2 {
                return forma_ui::AnchoredRectMorph::new(handoff.play_rect, self.page_rect()).sample(t);
            }
            if handoff.source == Some(i) {
                return forma_ui::AnchoredRectMorph::new(handoff.source_rect, handoff.source_target_rect).sample(t);
            }
        }
        if let Some(exchange) = &self.page_exchange
            && self.page_mix.target() > 0.5
            && (self.page_owner() == Some(i) || exchange.weight(i) > 0.)
        {
            return exchange.rect(i, self.page_progress(), self.page_rect());
        }
        if i == 2
            && let Some(morph) = &self.play_morph
        {
            return morph.sample(self.page_progress());
        }
        let progress = self.page_progress();
        if progress == 1.0 && self.page_owner() == Some(i) {
            let mut rect = self.page_rect();
            if self.hub_page_open && self.hub_page_wheel_zoom < PAGE_FOCUS_ZOOM - 0.001 {
                let inset = forma_ui::rubber_band(
                    PAGE_FOCUS_ZOOM - self.hub_page_wheel_zoom,
                    0.56,
                    0.14,
                ) * 32.0;
                rect[0] += inset;
                rect[1] += inset * 0.7;
                rect[2] = (rect[2] - inset * 2.0).max(1.0);
                rect[3] = (rect[3] - inset * 1.4).max(1.0);
            }
            return rect;
        }
        if let Some(path) = self.hub_card_path.as_ref() {
            return path.sample(i, progress);
        }
        if self.page_owner() == Some(i) {
            rect = forma_ui::AnchoredRectMorph::new(rect, self.page_rect()).sample(progress);
        } else if let Some(owner) = self.page_owner() {
            let cards = self.hub_layout(self.hub_canvas.viewport).cards;
            rect[0] += (cards[i][0] - cards[owner][0]).signum() * progress * 28.0;
            rect[1] += (cards[i][1] - cards[owner][1]).signum() * progress * 14.0;
        }
        rect
    }

    fn tier_sizes(tier: Tier) -> (f32, f32, f32, f32) {
        match tier {
            Tier::Far => (18.0, 11.0, 10.0, 10.5),
            Tier::Mid => (26.0, 14.0, 11.0, 12.0),
            Tier::Near => (30.0, 16.0, 12.0, 13.0),
        }
    }

    fn zoom_metrics(&self) -> (f32, f32, f32, f32, f32, f32) {
        let z = self.hub_canvas.camera().zoom;
        let title = (18.0 + (z - 0.45) * 14.0).clamp(18.0, 32.0);
        let sub = (11.0 + (z - 0.45) * 5.0).clamp(11.0, 17.0);
        let meta = (10.0 + (z - 0.45) * 3.0).clamp(10.0, 13.0);
        let row = (10.5 + (z - 0.45) * 3.5).clamp(10.5, 14.0);
        let mid_t = ((z - 0.66) / 0.18).clamp(0.0, 1.0);
        let near_t = ((z - 0.86) / 0.14).clamp(0.0, 1.0);
        (title, sub, meta, row, mid_t, near_t)
    }

    fn canvas_front_card(&self) -> Option<usize> {
        if self.hub_play_handoff.is_some() {
            Some(2)
        } else if self.hub_page_open || self.hub_card_path.is_some() {
            self.page_owner()
        } else {
            None
        }
    }

    fn render_canvas_home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut cards = Vec::with_capacity(ENTITY_COUNT * 2);
        for index in canvas_draw_order(self.canvas_front_card()) {
            let visible = self.workspace_motion.opacity(index, &self.workspace_layout) > 0.001
                || self.page_owner() == Some(index) || self.exchange_layer(index);
            if !visible || self.entity_fade(index) <= 0. {
                continue;
            }
            let clip = self.exchange_clip(index, window.scale_factor());
            if clip.is_some_and(|[left, right]| right <= left) {
                continue;
            }
            let rect = self.visual_card_rect(index);
            if rect[2] <= 1.0 || rect[3] <= 1.0 {
                continue;
            }
            let [x, y, width, height] = rect;
            let radius = canvas_card_radius(width, height);
            let palette = self.palette();
            let material = SurfaceMaterialConfig::new(self.surfaces.get(SurfaceTarget::CARDS[index]));
            let shadow = div().absolute().left(px(x)).top(px(y)).w(px(width)).h(px(height))
                .opacity(self.canvas_card_opacity(index))
                .child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                    forma_ui::paint_surface_shadow(window, bounds, radius, material, palette);
                }).absolute().inset_0()).into_any_element();
            let face = match index {
                0 => self.render_queue_entity(cx),
                1 => self.render_collection_entity(cx),
                2 => self.render_play_entity(window, cx),
                3 => self.render_settings_entity(window, cx),
                RECOMMENDATIONS => self.render_recommendations_entity(cx),
                SEARCH => self.render_search_card(cx),
                _ => unreachable!("known canvas card"),
            };
            if let Some([left, right]) = clip {
                let stage = div().absolute().left(px(-left)).top_0()
                    .w(px(self.hub_canvas.viewport[0])).h_full().child(shadow).child(face)
                    .when(self.page_owner() != Some(index), |d| d.child(
                        // Never allow a departing page to receive a queued click.
                        div().absolute().inset_0().occlude()));
                cards.push(div().absolute().left(px(left)).top_0().w(px(right-left))
                    .h_full().overflow_hidden().child(stage).into_any_element());
                if left > x + radius && left < x + width - radius {
                    // A narrow edge separates the two content masks while changing rooms.
                    cards.push(div().absolute().left(px(left-6.)).top(px(y)).w(px(6.)).h(px(height))
                        .bg(linear_gradient(90.,linear_color_stop(rgba(0),0.),
                            linear_color_stop(rgba(0x0c111621),1.)))
                        .border_r_1().border_color(rgba(0xffffff58)).into_any_element());
                }
            } else {
                cards.push(shadow);
                cards.push(face);
                if self.exchange_layer(index) && self.page_owner() != Some(index) {
                    cards.push(div().absolute().left(px(x)).top(px(y)).w(px(width)).h(px(height))
                        .occlude().into_any_element());
                }
            }
        }
        if let Some(handoff) = &self.hub_play_handoff
            && let Some(album) = &handoff.album
            && let Some(layer) = album.layer(handoff.value())
        {
            cards.push(layer);
        }
        if self.hub_play_handoff.is_some() {
            // Prevent click-through to the fading drawer's destructive actions.
            cards.push(div().absolute().inset_0().occlude().into_any_element());
        }
        cards
    }

    fn shared_album_art(&self) -> Option<&AlbumTransition> {
        self.hub_play_handoff.as_ref()?.album.as_ref().filter(|a| a.artwork.is_some()||a.printed.is_some())
    }

    pub(crate) fn displayed_art_light(&self) -> [u32; 3] {
        self.palette_motion.values()
    }

    fn exchange_clip(&self, index: usize, dpi: f32) -> Option<[f32; 2]> {
        let exchange = self.page_exchange.as_ref()?;
        if self.hub_play_handoff.is_some() || self.page_progress() < 0.52 { return None; }
        let viewport = self.hub_canvas.viewport[0];
        Some(exchange.band(index).map(|x| (x * viewport * dpi).round() / dpi))
    }

    fn canvas_card_opacity(&self, index: usize) -> f32 {
        if self.exchange_clip(index, 1.).is_some() {
            return self.hub_in[index].value().clamp(0., 1.);
        }
        let visibility = if self.page_owner() == Some(index) || self.exchange_layer(index) { 1.0 } else {
            self.workspace_motion.opacity(index, &self.workspace_layout)
        };
        let opacity = visibility * self.hub_in[index].value().clamp(0.0, 1.0) * self.entity_fade(index);
        if index == SEARCH && !self.search_from_library {
            opacity * search_handoff_opacities(self.search_mix.value()).0
        } else {
            opacity
        }
    }

    /// Keep small captions legible by adjusting the ink, not by whitening
    /// or blacking out the entire pane behind them.
    pub(crate) fn surface_palette(&self, target: SurfaceTarget) -> ControlPalette {
        let mut palette = self.palette();
        if self.surfaces.get(target) != forma_ui::SurfaceMaterial::CeramicMatte {
            palette.text_muted = palette.glass_text_muted();
        }
        palette
    }

    fn canvas_frame(
        &self, index: usize, rect: [f32; 4], _cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let [x, y, width, height] = rect;
        let reveal = self.card_page_progress(index);
        let palette = self.palette();
        let backdrop = self.surface_backdrop(false).cloned();
        let target = SurfaceTarget::CARDS[index];
        let mut material = self.surfaces.card(target, self.reduced, reveal);
        if backdrop.is_some() && self.backdrop_image.is_some() && material.glass.is_some() {
            let desktop = self.hub_playback_exposes_desktop();
            let bottom = self.surfaces.canvas(desktop, self.reduced).resolve(self.theme_light);
            let exposed = (1. - bottom.body_alpha) * self.home_wallpaper_opacity();
            // A translucent wallpaper is already in the window. Keep the
            // real desktop visible beneath the glass where the ray is straight.
            material = material.with_backdrop_mix(if desktop { 0. } else { exposed }, exposed);
        }
        if index == 2 {
            let mut strength = lerp(0.55, 0.85, reveal);
            if self.stage_flow.composition().is_some() {
                let lyrics_reveal = self.lyrics_mix.value() * smooth_progress(reveal, 0.35, 1.0);
                strength *= lerp(1.0, 0.25, lyrics_reveal * lyrics_reveal);
            }
            let [primary, secondary, _] = self.displayed_art_light();
            material = material
                .with_bloom_colors([primary, secondary])
                .with_optics_intensity(strength);
        }
        div().id(ElementId::named_usize("hub:entity", index))
            .absolute().left(px(x)).top(px(y)).w(px(width)).h(px(height))
            .overflow_hidden()
            .opacity(self.canvas_card_opacity(index))
            .when_some(GlassSheet::ink_shadow(material, palette, backdrop.is_some()), |mut frame, ink| {
                frame.text_style().glyph_shadow = Some(ink);
                frame
            })
            .child(GlassSheet::new(ElementId::named_usize("hub:card:material", index), GlassTier::Card)
                .radius(canvas_card_radius(width, height))
                .material_config(material.without_shadow())
                .backdrop(backdrop.as_ref())
                .background(palette))
    }

    pub(crate) fn active_play_cover(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if self.pending_online.is_some()
            || self.now_online.is_some()
            || self.online_queue.get(self.online_queue_pos).is_some()
        {
            self.playing_online_cover()
        } else {
            self.selected.and_then(|i| self.cover_of(i)).or_else(|| {
                let route = self.hub_play_handoff.as_ref().or(self.play_return.as_ref())?;
                let album = route.album.as_ref()?;
                if album.song == self.stage_song_id() { album.artwork.clone() } else { None }
            })
        }
    }

    pub(crate) fn play_card_size(&self) -> (f32, f32) {
        let [_, _, w, h] = self.visual_card_rect(2);
        (w, h)
    }

    pub(crate) fn play_card_lyrics_mix(&self) -> f32 {
        self.lyrics_mix.value() * smooth_progress(self.card_page_progress(2), 0.35, 1.0)
    }

    fn player_face_button(
        &self, expanded: bool, icon_only: bool, cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let to_lyrics = !expanded || !self.lyrics_view;
        let (label, glyph) = if to_lyrics { (phrase("歌词", "Lyrics"), IconKind::Lyrics) } else { (phrase("封面", "Cover"), IconKind::Disc) };
        let id = if expanded { "hub:player:face" } else { "hub:player:lyrics" };
        let button = Button::new(id.into(), label)
            .variant(if expanded { ButtonVariant::Recessed } else { ButtonVariant::Ghost });
        let button = if icon_only {
            button.with_icon(IconSource::builtin(glyph), 14.).square(true)
        } else {
            button.leading_icon(IconSource::builtin(glyph), 13.)
        };
        button.on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.hub_focus.focus(window, cx);
                this.show_player_face(to_lyrics, cx);
            }))
            .into_animated_element(
                if expanded && self.lyrics_view { self.stage_backdrop_mode.lyric_palette(self.palette()) }
                else { self.palette() },
                self.metrics(),
                self.reduced,
            )
            .aria_keyshortcuts("L")
            .when(!expanded, |b| b.h(px(28.)).px(px(8.)).py_0().text_size(px(11.)))
            .when(icon_only, |b| b.size(px(28.)).p_0())
    }

    fn render_play_entity(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rect = self.visual_card_rect(2);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(2);
        let lyrics_reveal = self.play_card_lyrics_mix();
        let mut frame = self.canvas_frame(2, rect, cx);
        if lyrics_reveal > 0.0 {
            let radius = px(canvas_card_radius(w, h));
            let light = self.theme_light;
            let backdrop_el = self.stage_backdrop.render_cached_layer(radius).or_else(|| {
                self.stage_flow.composition().map(|composition| {
                    crate::lyric_backdrop::stage(
                        composition,
                        self.displayed_art_light(),
                        light,
                        if self.reduced { 0.0 } else { self.flow_t },
                        if self.reduced { 0.0 } else { self.audio_envelope.bass },
                        radius,
                    )
                    .into_any_element()
                })
            });
            if let Some(backdrop_el) = backdrop_el {
                let nebbia_writing = self.lyric_style == crate::lyrics_page::LyricStyle::Nebbia
                    && !self.reduced
                    && matches!(
                        self.stage_backdrop_mode,
                        crate::lyric_backdrop::StageBackdropMode::NebbiaCover
                            | crate::lyric_backdrop::StageBackdropMode::NebbiaNight
                    );
                let background_opacity = if self.stage_backdrop_mode.is_stage_only() {
                    1.0
                } else if nebbia_writing {
                    if self.hub_playback_exposes_desktop() { 0.94 } else { 1.0 }
                } else if self.hub_playback_exposes_desktop() {
                    if self.theme_light { 0.52 } else { 0.60 }
                } else if self.backdrop_image.is_some() {
                    if self.theme_light { 0.84 } else { 0.89 }
                } else {
                    1.0
                };
                frame = frame.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(lyrics_reveal * background_opacity)
                        .child(backdrop_el),
                );
            }
        }
        // Keep the toggle stationary while both faces move within the card.
        // Page expansion also drives this transition in reverse.
        let toggle = 1.0 - smooth_progress(page, 0.02, 0.22);
        let mix = self.play_motion.acoustic.value() * (1.0 - smooth_progress(page, 0.0, 0.35));
        let room = 1.0 - smooth_progress(mix, 0.0, 0.68);
        let meters = smooth_progress(mix, 0.32, 1.0);
        if room > 0.0 {
            frame = frame.child(
                div().absolute().inset_0().top(px(-10.0 * (1.0 - room))).opacity(room)
                    .child(self.render_play_room(w, h, page, window, cx)),
            );
        }
        if meters > 0.0 {
            frame = frame.child(
                div().absolute().left_0().top(px(12.0 * (1.0 - meters))).size_full().opacity(meters)
                    .child(self.render_glass_acoustic_console(w, h, cx)),
            );
        }
        if toggle > 0.0 {
            frame = frame.child(div().absolute().inset_0().opacity(toggle)
                .child(div().absolute().top(px(14.0))
                    .when(self.hub_acoustic_mode, |d| d.right(px(80.0)))
                    .when(!self.hub_acoustic_mode, |d| d.left(px(10.0)))
                    .child(self.player_face_button(false, w < 245., cx)))
                .child(self.render_acoustic_toggle_button(cx)));
        }
        frame.into_any_element()
    }

    pub(crate) fn collection_artwork(
        cover: Option<std::sync::Arc<gpui::RenderImage>>,
        size: f32,
        palette: ControlPalette,
    ) -> AnyElement {
        Self::cover_finish(cover, size, cover_corner_radius(size), palette)
            .into_any_element()
    }

    pub(crate) fn cover_finish(
        cover: Option<std::sync::Arc<gpui::RenderImage>>,
        side: f32,
        radius: f32,
        palette: ControlPalette,
    ) -> gpui::Div {
        let Some(cover) = cover.filter(|image| image.frame_count() > 0) else {
            return Self::glass_cover(Sleeve::new("", "", palette.is_dark()), side);
        };
        div().relative().size(px(side)).flex_none().child(
            gpui::canvas(|_, _, _| (), move |bounds, (), window, _| {
                let image_bounds = gpui::ObjectFit::Cover.get_bounds(bounds, cover.size(0));
                let _ = paint_squircle_image(window, bounds, image_bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, cover);
            }).absolute().inset_0(),
        )
    }

    fn reset_collection_filters(&mut self, cx: &mut Context<Self>) {
        self.quality_filter = QualityFilter::All;
        self.codec_filter = None;
        self.rate_filter = None;
        self.hub_album = None;
        self.hub_detail_closing = false;
        self.hub_shelf_scroll = gpui::ScrollHandle::new();
        self.trigger_collection_reveal();
        cx.notify();
    }

    fn render_collection_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rect = self.visual_card_rect(1);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(1);
        let light = self.theme_light;
        let feather = (page < 0.25).then(|| {
            let edge = if light { rgba(0xffffff62) } else { rgba(0x10141c68) };
            let clear = if light { rgba(0xffffff00) } else { rgba(0x10141c00) };
            div()
                .absolute()
                .inset_0()
                .child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                    let span = (28.0 / f32::from(bounds.size.height).max(1.0)).min(1.0);
                    forma_ui::paint_squircle_fill(
                        window,
                        bounds,
                        canvas_card_radius(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                        forma_ui::CONTINUOUS_RECT_SMOOTHNESS,
                        linear_gradient(0.0, linear_color_stop(edge, 0.0), linear_color_stop(clear, span)),
                    );
                }).size_full())
        });
        self.canvas_frame(1, rect, cx)
            .child(self.render_collection_content(w, h, page, cx))
            .when_some(feather, |frame, mask| frame.child(mask))
            .into_any_element()
    }

    fn shelf_projection(
        &mut self,
        active_view: CollectionView,
        has_filters: bool,
        cx: &mut Context<Self>,
    ) -> Rc<ShelfProjection> {
        // The compact shelf always shows unfiltered albums. Playlists use
        // their own revision/selection logic and must not reuse catalogue rows.
        let cacheable = matches!(active_view,
            CollectionView::Albums | CollectionView::Folders | CollectionView::Artists);
        let key = if has_filters {
            (active_view, self.quality_filter, self.codec_filter.clone(), self.rate_filter, crate::i18n::current())
        } else {
            (active_view, QualityFilter::All, None, None, crate::i18n::current())
        };
        if cacheable && let Some((cached, value)) = &self.shelf_cache.current
            && *cached == key
        {
            return value.clone();
        }
        let matches_track = |ti: usize| -> bool {
            self.tracks.get(ti).is_some_and(|t| {
                track_matches_filter(
                    t,
                    self.quality_filter,
                    self.codec_filter.as_deref(),
                    self.rate_filter,
                )
            })
        };

        let items: Vec<ShelfTile> = match active_view {
            CollectionView::Albums => self
                .album_shelf
                .iter()
                .filter_map(|album| {
                    let indices: Vec<usize> = if has_filters {
                        album.indices.iter().copied().filter(|&ti| matches_track(ti)).collect()
                    } else {
                        album.indices.clone()
                    };
                    if indices.is_empty() {
                        return None;
                    }
                    let title = if album.title.trim().is_empty() {
                        phrase("未命名专辑", "Untitled album").to_owned()
                    } else {
                        album.title.clone()
                    };
                    let mut meta_parts = Vec::new();
                    self.append_album_info(album, &mut meta_parts);
                    if album.disc_count > 1 {
                        meta_parts.push(crate::ui_format!("{} 碟", "{} discs", album.disc_count));
                    }
                    meta_parts.push(crate::i18n::tracks(indices.len()));
                    let (hires, lossless) = if has_filters {
                        (indices.iter().any(|&i| self.tracks[i].is_hires()),
                            indices.iter().all(|&i| self.tracks[i].lossless))
                    } else { (album.hires, album.lossless) };
                    let badge = if hires {
                        Some("Hi-Res")
                    } else if lossless {
                        Some(phrase("无损", "Lossless"))
                    } else {
                        None
                    };
                    Some(ShelfTile {
                        title,
                        sub: album.artist.clone(),
                        meta: meta_parts.join(" · "),
                        badge,
                        indices: indices.into(),
                        disc_count: album.disc_count,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: phrase("当前专辑暂无匹配曲目", "No matching tracks on this album"),
                    })
                })
                .collect(),
            CollectionView::Artists => self
                .artist_shelf
                .iter()
                .filter_map(|artist| {
                    let indices: Vec<usize> = if has_filters {
                        artist.indices.iter().copied().filter(|&ti| matches_track(ti)).collect()
                    } else {
                        artist.indices.clone()
                    };
                    if indices.is_empty() {
                        return None;
                    }
                    let hires = indices.iter().any(|&i| self.tracks.get(i).is_some_and(forma_library::Track::is_hires));
                    let lossless = indices.iter().all(|&i| self.tracks.get(i).is_some_and(|t| t.lossless));
                    Some(ShelfTile {
                        title: if artist.name.trim().is_empty() { phrase("未知歌手", "Unknown artist").to_owned() } else { artist.name.clone() },
                        sub: crate::ui_format!("{} 张专辑", "{} albums", if has_filters {
                            indices.iter().map(|&i| self.tracks[i].album.trim())
                                .collect::<BTreeSet<_>>().len()
                        } else { artist.albums.len() }),
                        meta: crate::i18n::tracks(indices.len()),
                        badge: if hires { Some("Hi-Res") } else if lossless { Some(phrase("无损", "Lossless")) } else { None },
                        indices: indices.into(),
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: phrase("当前艺术家暂无匹配曲目", "No matching tracks by this artist"),
                    })
                })
                .collect(),
            CollectionView::Folders => self
                .folder_shelf
                .iter()
                .filter_map(|folder| {
                    let indices: Vec<usize> = if has_filters {
                        folder.indices.iter().copied().filter(|&ti| matches_track(ti)).collect()
                    } else {
                        folder.indices.clone()
                    };
                    if indices.is_empty() {
                        return None;
                    }
                    let badge = if folder.hires {
                        Some("Hi-Res")
                    } else if folder.lossless {
                        Some(phrase("无损", "Lossless"))
                    } else {
                        None
                    };
                    Some(ShelfTile {
                        title: folder.name.clone(),
                        sub: folder.path.display().to_string(),
                        meta: format!("{} · {}", folder.codec, crate::i18n::tracks(indices.len())),
                        badge,
                        indices: indices.into(),
                        disc_count: 1,
                        is_folder: true,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: phrase("当前文件夹暂无匹配曲目", "No matching tracks in this folder"),
                    })
                })
                .collect(),
            CollectionView::LocalPlaylists => {
                let mut tiles = Vec::new();
                let raw_fav = self.resolved_favorite_indices();
                let fav_indices: Vec<usize> = if has_filters {
                    raw_fav.into_iter().filter(|&ti| matches_track(ti)).collect()
                } else {
                    raw_fav
                };
                if !has_filters || !fav_indices.is_empty() {
                    let hires = fav_indices
                        .iter()
                        .any(|&i| self.tracks.get(i).is_some_and(forma_library::Track::is_hires));
                    let lossless = !fav_indices.is_empty()
                        && fav_indices
                            .iter()
                            .all(|&i| self.tracks.get(i).is_some_and(|t| t.lossless));
                    tiles.push(ShelfTile {
                        title: phrase("我喜欢的音乐", "Liked songs").to_owned(),
                        sub: phrase("本地喜爱收藏", "Local favorites").to_owned(),
                        meta: crate::i18n::tracks(fav_indices.len()),
                        badge: if hires {
                            Some("Hi-Res")
                        } else if lossless {
                            Some(phrase("无损", "Lossless"))
                        } else {
                            None
                        },
                        indices: fav_indices.into(),
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: true,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: phrase("在曲目行或底部播放栏点击心形图标即可收藏到这里", "Tap the heart beside a track or on the player bar to save it here."),
                    });
                }
                for pl in &self.playlist_store.playlists {
                    let raw = self.resolved_playlist_indices(&pl.id);
                    let indices: Vec<usize> = if has_filters {
                        raw.into_iter().filter(|&ti| matches_track(ti)).collect()
                    } else {
                        raw
                    };
                    if has_filters && indices.is_empty() {
                        continue;
                    }
                    let hires = indices
                        .iter()
                        .any(|&i| self.tracks.get(i).is_some_and(forma_library::Track::is_hires));
                    let lossless = !indices.is_empty()
                        && indices
                            .iter()
                            .all(|&i| self.tracks.get(i).is_some_and(|t| t.lossless));
                    tiles.push(ShelfTile {
                        title: pl.name.clone(),
                        sub: if pl.description.is_empty() { phrase("本地自建歌单", "Local playlist").to_owned() } else { pl.description.clone() },
                        meta: crate::i18n::tracks(indices.len()),
                        badge: if hires {
                            Some("Hi-Res")
                        } else if lossless {
                            Some(phrase("无损", "Lossless"))
                        } else {
                            None
                        },
                        indices: indices.into(),
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: Some(pl.id.clone()),
                        smart_idx: None,
                        empty_hint: phrase("在任意本地曲目行点击歌单图标即可添加曲目到此歌单", "Use the playlist icon beside a local track to add it here."),
                    });
                }
                tiles
            }
            CollectionView::SmartPlaylists => self.listening_playlists(cx)
                .into_iter()
                .enumerate()
                .map(|(idx, (name, desc, indices, hires, lossless))| {
                    let empty_hint = smart_playlist_style(idx).3;
                    ShelfTile {
                        title: name.to_owned(),
                        sub: desc.to_owned(),
                        meta: crate::i18n::tracks(indices.len()),
                        badge: if !indices.is_empty() && hires {
                            Some("Hi-Res")
                        } else if !indices.is_empty() && lossless {
                            Some(phrase("无损", "Lossless"))
                        } else {
                            None
                        },
                        indices,
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: Some(idx),
                        empty_hint,
                    }
                })
                .collect(),
        };

        let total = items.iter().map(|item| item.indices.len()).sum();
        let projection = Rc::new(ShelfProjection { items, total });
        if cacheable {
            self.shelf_cache.current = Some((key, projection.clone()));
        }
        projection
    }

    fn render_collection_content(
        &mut self,
        w: f32,
        h: f32,
        page: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.show_song_surface() && !self.atlas.open && page > 0.5 {
            return self.render_all_songs(w, h, cx);
        }
        let mix = self.atlas.reveal();
        if page > 0.5 && (self.atlas.open || mix > 0.001) {
            if mix >= 0.997 {
                return self.render_atlas(w, h, page, cx);
            }
            // Keep the departing shelf in place until the first frame of
            // the chart. Neither view may intercept a click meant for the other.
            let mut stage = div().relative().w(px(w)).h(px(h)).overflow_hidden();
            if mix < 0.68 {
                stage = stage.child(div().absolute().left(px(-32.*mix)).top_0()
                    .opacity(1.-smooth_progress(mix,0.,0.68))
                    .child(self.render_library_shelf(w,h,page,cx)));
            }
            return stage.child(div().absolute().left(px(44.*(1.-mix))).top_0()
                .opacity(smooth_progress(mix,0.14,0.99))
                .child(self.render_atlas(w,h,page,cx)))
                .when(mix<0.85 || !self.atlas.open, |d|d.child(div().absolute().inset_0().occlude()))
                .into_any_element();
        }
        self.render_library_shelf(w,h,page,cx)
    }

    fn render_library_shelf(
        &mut self,
        w: f32,
        h: f32,
        page: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use forma_ui::ControlFeedback;
        let palette = self.surface_palette(SurfaceTarget::Library);
        let detail = if self.hub_album.is_some() { self.pl_mix.value().clamp(0.0, 1.0) } else { 0.0 };
        let expanded_bar = page > 0.5;
        let [_, _, page_w, page_h] = self.page_rect();
        let expanded = CollectionLayout::new(page_w, page_h, page_h, 1.0, 0.0);
        let wrap_filters = page > 0. && self.collection_view != CollectionView::SmartPlaylists
            && self.wrap_shelf_filters(expanded.shelf_width);
        let layout = CollectionLayout::new(w, h, page_h, page, detail).with_filter_wrap(wrap_filters);
        let expanded = expanded.with_filter_wrap(wrap_filters);
        let opened = CollectionLayout::new(page_w, page_h, page_h, 1.0, 1.0);
        let drawer_layout = DetailLayout::new(opened.shelf_width, opened.shelf_height);
        let grid = expanded.page_grid();
        let show_controls = expanded_bar && layout.controls > 0.01;

        let active_view = if expanded_bar {
            self.collection_view
        } else {
            CollectionView::Albums
        };
        let has_filters = expanded_bar && active_view != CollectionView::SmartPlaylists
            && (self.quality_filter != QualityFilter::All
                || self.codec_filter.is_some()
                || self.rate_filter.is_some());

        let projection = self.shelf_projection(active_view, has_filters, cx);
        let items = &projection.items;

        let available = layout.shelf_width;
        let shelf_width = available;
        let shelf_height = layout.shelf_height;
        let wide_columns = grid.columns;
        // The compact end of the shelf morph uses the return pose. Recomputing
        // it from each intermediate frame made covers accelerate and drift.
        let (compact_w, compact_h) = if page > 0.0 {
            let (center, zoom) = self.page_return_pose();
            let camera = forma_ui::Camera::new(self.hub_canvas.viewport, zoom, center);
            let [_, _, width, height] = self.projected_card_for(1, camera);
            (width, height)
        } else {
            (w, h)
        };
        let compact = CollectionLayout::new(compact_w, compact_h, page_h, 0.0, 0.0);
        let compact_tile = ((compact.shelf_width - 8.0) * 0.5)
            .min(compact.shelf_height - 48.0).clamp(1.0, 228.0);
        let meta_h = 16.0;
        // Move sleeves apart before merging rows. Keep the same path on return.
        let (column_mix, row_mix) = if wide_columns == 2 { (page, page) } else {
            (smooth_progress(page, 0.05, 0.66), smooth_progress(page, 0.66, 1.0))
        };
        let list_mix = if grid.list { smooth_progress(page, 0.48, 0.92) } else { 0.0 };
        let size = lerp(compact_tile, grid.cover, column_mix);
        let row_pitch = lerp(compact_tile + 54.0, grid.row, column_mix);
        let tile_x = |i: usize| lerp(
            (i % 2) as f32 * (compact_tile + 8.0),
            (i % wide_columns) as f32 * grid.pitch,
            column_mix,
        );
        let tile_y = |i: usize| lerp((i / 2) as f32, (i / wide_columns) as f32, row_mix) * row_pitch;
        let mut shelf = div().relative().w_full().flex_none();
        let limit = items.len();
        let scroll_handle = if self.collection_expanded_scroll_ready() {
            Some(&self.hub_shelf_scroll)
        } else if self.collection_compact_scroll_ready() {
            Some(&self.hub_compact_shelf_scroll)
        } else {
            None
        };
        let compact_view = compact.shelf_height;
        let expanded_view = expanded.shelf_height;
        let compact_content = limit.div_ceil(2) as f32 * (compact_tile + 54.0);
        let expanded_content = limit.div_ceil(wide_columns) as f32 * grid.row;
        let compact_scroll = (-f32::from(self.hub_compact_shelf_scroll.offset().y))
            .clamp(0.0, (compact_content - compact_view).max(0.0));
        let expanded_scroll = (-f32::from(self.hub_shelf_scroll.offset().y))
            .clamp(0.0, (expanded_content - expanded_view).max(0.0));
        let rows = if limit == 0 { 40.0 } else { tile_y(limit - 1) + row_pitch };
        // Hold the scroll origin while the drawer frees up the toolbar space.
        let shelf_view = if detail > 0.0 { expanded_view } else { shelf_height };
        let scroll_top = lerp(compact_scroll, expanded_scroll, page).min((rows - shelf_view).max(0.0));
        let visible_top = (scroll_top - row_pitch).max(0.0);
        let visible_bottom = scroll_top + shelf_height + row_pitch;
        let selected_rect = self.hub_album.filter(|&i| i < limit).map(|i| [
            tile_x(i), tile_y(i) - scroll_top, size, size + (42.0 + meta_h * page) * (1.0 - list_mix),
        ]);
        let shelf_interactive = detail < 0.04 && self.hub_play_handoff.is_none()
            && !self.hub_returning;

        let mut visible_rank = 0usize;
        let stagger_active = expanded_bar && !self.collection_reveal.is_settled() && detail < 0.05;
        let reveal_master = self.collection_reveal.value().clamp(0.0, 1.0);
        let first = first_visible_tile(limit, visible_top - row_pitch, tile_y);
        for (i, item) in items.iter().enumerate().skip(first) {
            let shelf_y = tile_y(i);
            if shelf_y > visible_bottom {
                break;
            }
            let left = tile_x(i);
            let base_top = if scroll_handle.is_some() { shelf_y } else { shelf_y - scroll_top };
            let (top, tile_opacity) = if stagger_active {
                let st = forma_ui::stagger_progress(reveal_master, visible_rank.min(11), 12, 0.35, 0.65);
                (base_top + (1.0 - st) * 10.0, st)
            } else {
                (base_top, 1.0)
            };
            // Fade a sleeve in as it scrolls into the compact shelf. A thin
            // slice of the next cover would otherwise look like a stray border.
            let exposed = shelf_height - (shelf_y - scroll_top);
            let tile_opacity = tile_opacity * lerp(smooth_progress(exposed, 18., 50.), 1., page);
            let shelf_interactive = shelf_interactive && tile_opacity > 0.05;
            visible_rank += 1;
            let artist = active_view == CollectionView::Artists;
            let cover = if artist { None } else { self.album_cover_of(&item.indices) };
            let current = self.online_queue.is_empty() && self.pending_online.is_none()
                && self.selected.is_some_and(|track| item.indices.contains(&track));
            let selected = self.hub_album == Some(i) && !self.hub_detail_closing;
            let title = item.title.as_str();
            let empty_sleeve = cover.is_none() && item.smart_idx.is_none() && !item.is_folder
                && !item.is_favorites && item.local_playlist_id.is_none();
            let artwork_el: AnyElement = if artist {
                artist::portrait(title, size, palette)
            } else if let Some(art) = self.custom_playlist_art(item.local_playlist_id.as_deref(), size) {
                art
            } else if item.is_favorites && cover.is_none() {
                artwork_placeholder(size, linear_gradient(
                    140.0,
                    linear_color_stop(rgb(0x9b2c3d), 0.0),
                    linear_color_stop(rgb(0x4a1623), 1.0),
                ))
                    .child(
                        Icon::new(
                            IconSource::builtin(IconKind::HeartFilled),
                            (size * 0.32).clamp(18.0, 44.0),
                            0xfaf4f5,
                        )
                        .into_element(),
                    )
                    .into_any_element()
            } else if item.local_playlist_id.is_some() && cover.is_none() {
                artwork_placeholder(size, linear_gradient(
                    145.0,
                    linear_color_stop(rgb(0x2d4a43), 0.0),
                    linear_color_stop(rgb(0x182926), 1.0),
                ))
                    .child(
                        Icon::new(
                            IconSource::builtin(IconKind::Playlist),
                            (size * 0.30).clamp(18.0, 40.0),
                            0xf0efe9,
                        )
                        .into_element(),
                    )
                    .into_any_element()
            } else if item.is_folder && cover.is_none() {
                artwork_placeholder(size, rgba(palette.elevation().well_bg))
                    .child(Icon::new(folder_icon(), (size * 0.30).clamp(18.0, 42.0), palette.text_muted).into_element())
                    .into_any_element()
            } else if let Some(sidx) = item.smart_idx {
                let (mono, c_top, c_bot, _) = smart_playlist_style(sidx);
                if cover.is_some() && !item.indices.is_empty() {
                    div()
                        .relative()
                        .w(px(size))
                        .h(px(size))
                        .child(Self::collection_artwork(cover, size, palette))
                        .when(size >= 76.0, |tile| {
                            tile.child(
                                div()
                                    .absolute()
                                    .left(px(6.0))
                                    .bottom(px(6.0))
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(RadiusScale::CHIP))
                                    .bg(rgba(0x101318b8))
                                    .font_family("Consolas")
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xf4f2ec))
                                    .child(mono),
                            )
                        })
                        .into_any_element()
                } else {
                    artwork_placeholder(size, linear_gradient(
                        145.0,
                        linear_color_stop(rgb(c_top), 0.0),
                        linear_color_stop(rgb(c_bot), 1.0),
                    ))
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_size(px((size * 0.20).clamp(13.0, 28.0)))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xf4f2ec))
                                .opacity(if item.indices.is_empty() { 0.52 } else { 0.94 })
                                .child(mono),
                        )
                        .when(size >= 92.0, |tile| {
                            tile.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(rgb(0xf4f2ec))
                                    .opacity(if item.indices.is_empty() { 0.42 } else { 0.68 })
                                    .child(if item.indices.is_empty() { phrase("待收录", "Empty") } else { phrase("智能规则", "Smart rules") }),
                            )
                        })
                        .into_any_element()
                }
            } else {
                self.shelf_sleeve(cover,item.indices.first().copied(),size)
            };
            let badge_el = item.badge.filter(|_| !empty_sleeve && page > 0.55 && !grid.list && size >= 96.0).map(|tag| {
                let bg = if tag == "Hi-Res" { palette.accent } else { palette.card };
                let fg = if tag == "Hi-Res" { palette.on_accent } else { palette.text };
                div()
                    .absolute().right(px(6.0)).top(px(6.0))
                    .px(px(5.0)).py(px(2.0)).rounded(px(RadiusScale::CHIP))
                    .bg(rgb(bg)).text_size(px(9.5)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(fg)).opacity(smooth_progress(page, 0.55, 0.9))
                    .child(tag)
            });
            let list = list_mix > 0.5;
            let tile_width = if list { grid.pitch - 12.0 } else { size };
            let captions = div().flex().flex_col().min_w_0().gap(px(if list { 2.0 } else { 4.0 }))
                .when(list, |d| d.flex_1())
                .when(!list, |d| d.w_full())
                .opacity(if list { 2.0 * list_mix - 1.0 } else { 1.0 - 2.0 * list_mix })
                .child(div().w_full().flex().items_center().gap(px(5.))
                    .when(current && size > 60., |d| d.child(self.collection_playing_mark(12., palette)))
                    .child(div().min_w_0().flex_1().truncate()
                        .text_size(px(if list { 14. } else { (size*0.115).clamp(11.,14.5) }))
                        .font_weight(if page>0.5 || current {FontWeight::SEMIBOLD} else {FontWeight::MEDIUM})
                        .text_color(rgb(if selected || current { palette.accent } else { palette.text }))
                        .child(title.to_owned())))
                .child(div().w_full().truncate().text_size(px(11.0))
                    .opacity(if list { 1.0 } else { ((size - 68.0) / 24.0).clamp(0.0, 1.0) })
                    .text_color(rgb(palette.text_muted)).child(item.sub.clone()))
                .child(div().w_full().overflow_hidden().truncate()
                    .h(px(meta_h * page)).opacity(page)
                    .text_size(px(10.5)).text_color(rgb(palette.text_muted))
                    .child(if let Some(tag) = item.badge.filter(|_| empty_sleeve) {
                        format!("{} · {}", item.meta, tag)
                    } else { item.meta.clone() }));
            let tile_key = item.local_playlist_id.as_deref().unwrap_or(title);
            shelf = shelf.child(
                div().id(ElementId::Name(format!("hub:album:{active_view:?}:{i}:{tile_key}").into()))
                    .absolute().left(px(left)).top(px(top)).w(px(tile_width)).min_w_0().flex_none().flex()
                    .when(list, |d| d.items_center().gap(px(12.0)))
                    .when(!list, |d| d.flex_col().gap(px(4.0)))
                    .opacity(tile_opacity)
                    .rounded(px(RadiusScale::TILE))
                    .when(shelf_interactive, |tile| tile.role(gpui::Role::Button)
                        .aria_label(format!("{}，{}，{}", title, item.sub, item.meta))
                        .tab_index(0).cursor_pointer()
                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.14)))
                        .aria_expanded(selected)
                        .feedback_radius(palette.accent, false, self.reduced, RadiusScale::TILE))
                    .when(shelf_interactive, |tile| tile.on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        // The selected tile leaves the focus tree during expansion.
                        this.hub_focus.focus(window, cx);
                        if this.hub_album == Some(i) && !this.hub_detail_closing {
                            this.close_collection_detail(cx);
                            return;
                        }
                        this.album_tracks_scroll = gpui::UniformListScrollHandle::new();
                        this.album_wheel_close = None;
                        this.content_wheel_scroll = None;
                        this.album_tools = false;
                        this.hub_album = Some(i);
                        this.hub_playlist = None;
                        this.hub_detail_closing = false;
                        this.open_canvas_page(1, cx);
                        cx.notify();
                    })))
                    .child(div().relative().size(px(size)).flex_none().child(artwork_el).children(badge_el))
                    .child(captions),
            );
        }
        shelf = shelf.h(px(rows));
        if items.is_empty() {
            if has_filters {
                shelf = shelf.h(px(shelf_height)).child(self.empty_filtered_shelf(shelf_height, cx));
            } else {
                let focus = self.focus.get("hub:library:folder", cx);
                shelf = shelf.child(
                    Button::new("hub:library:folder".into(), phrase("选择音乐文件夹", "Choose music folder"))
                        .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.5)
                        .variant(ButtonVariant::Primary)
                        .focus(&focus)
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.pick_library_folder(window, cx);
                        }))
                        .into_animated_element(palette, self.metrics(), self.reduced),
                );
            }
        }
        let mut body = div().relative().overflow_hidden().flex().h(px(shelf_height)).flex_none()
            .child(div().id(if page == 0.0 { "hub:library:compact-shelf" } else { "hub:library:shelf" })
                .opacity(1.0 - detail).w(px(shelf_width)).h(px(shelf_height)).flex_none()
                .min_h_0()
                .when_some(scroll_handle, |scroll, handle| scroll.overflow_y_scroll().track_scroll(handle))
                .when(scroll_handle.is_none(), |scroll| scroll.overflow_hidden())
                .child(shelf));
        if let Some((_, item)) = self.hub_album
            .and_then(|index| items.get(index).map(|item| (index, item)))
            .filter(|_| detail > 0.005)
        {
            let detail_indices = item.indices.clone();
            let disc_count = item.disc_count;
            let show_album_subtitle = active_view != CollectionView::Albums;
            let playlist_ctx = (!has_filters)
                .then(|| item.local_playlist_id.clone().map(|id| (id, detail_indices.len())))
                .flatten();
            let rows: AnyElement = if detail_indices.is_empty() {
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .p(px(20.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(palette.text))
                            .child(phrase("暂无符合条件的曲目", "No matching tracks")),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(palette.text_muted))
                            .text_center()
                            .child(item.empty_hint),
                    )
                    .into_any_element()
            } else {
                uniform_list("hub:album:tracks", detail_indices.len(),
                    cx.processor(move |this, visible: Range<usize>, _, cx| {
                        let album_art = this.album_cover_of(&detail_indices);
                        visible.filter_map(|row| {
                            let index = *detail_indices.get(row)?;
                            Some(this.canvas_local_track_row(
                                detail_indices.clone(), row,
                                index,
                                disc_count,
                                show_album_subtitle,
                                album_art.clone(),
                                drawer_layout.tracks_width,
                                playlist_ctx.as_ref().map(|(id, len)| (id.as_str(), *len)),
                                cx,
                            ))
                        }).collect()
                    }))
                    .track_scroll(&self.album_tracks_scroll)
                    .with_sizing_behavior(ListSizingBehavior::Auto)
                    .flex_1().min_h_0().w_full().into_any_element()
            };
            let metrics = self.metrics();
            let action = |id: &'static str, label: &'static str, icon, size, min_width| {
                let button = Button::new(id.into(), label);
                if drawer_layout.actions_width < min_width {
                    button.with_icon(IconSource::builtin(icon), 15.0).square(true)
                } else {
                    button.leading_icon(IconSource::builtin(icon), size)
                }
            };
            let mut extra_actions: Vec<AnyElement> = if item.indices.is_empty() {
                Vec::new()
            } else {
                let play_idx = item.indices.clone();
                let shuf_idx = item.indices.clone();
                let queue_idx = item.indices.clone();
                vec![
                    action("hub:detail:play-all", phrase("播放全部", "Play all"), IconKind::Play, 13.0, 0.0)
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_local_collection(&play_idx, false, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                    action("hub:detail:shuffle", phrase("随机", "Shuffle"), IconKind::Shuffle, 13.5, 370.0)
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_local_collection(&shuf_idx, true, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                    action("hub:detail:queue-all", phrase("全部排队", "Queue all"), IconKind::Queue, 13.5, 475.0)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.queue_local_collection(&queue_idx, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                ]
            };
            if active_view == CollectionView::Albums && !item.indices.is_empty() {
                if self.album_tools { extra_actions.clear(); }
                extra_actions.push(
                    action("hub:detail:manage",if self.album_tools{phrase("完成", "Done")}else{phrase("管理", "Manage")},IconKind::Sliders,13.,470.)
                        .variant(if self.album_tools{ButtonVariant::Tinted}else{ButtonVariant::Ghost})
                        .on_click(cx.listener(|s,_,_,cx|{cx.stop_propagation();s.album_tools=!s.album_tools;cx.notify();}))
                        .into_animated_element(palette, metrics, self.reduced).into_any_element());
                let tag_idx = item.indices.clone();
                let rg_idx = item.indices.clone();
                let del_idx = item.indices.clone();
                let del_title = item.title.clone();
                let album_track = item.indices[0];
                extra_actions.push(
                    action("hub:detail:album-info", phrase("专辑资料", "Album info"), IconKind::Disc, 13.0, 740.0)
                        .variant(ButtonVariant::Tinted)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.edit_album_info(album_track, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
                if self.album_tools {
                extra_actions.push(
                    action("hub:detail:edit-tags", phrase("编辑专辑标签", "Edit tags"), IconKind::Tag, 13.0, 650.0)
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_tag_editor_for_album(tag_idx.as_ref().clone(), cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:scan-rg", phrase("扫描响度", "Scan loudness"), IconKind::WaveScan, 13.0, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .disabled(self.library_mgr.loudness_job.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.start_loudness_scan(rg_idx.as_ref().clone(), cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:delete-album", phrase("删除专辑", "Delete album"), IconKind::Trash, 13.0, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.request_delete_tracks(
                                del_idx.as_ref().clone(),
                                crate::ui_format!("删除专辑「{del_title}」", "Delete album “{del_title}”"),
                                cx,
                            );
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
                }
            } else if let Some(pl_id) = item.local_playlist_id.clone() {
                let rename_id = pl_id.clone();
                let rename_title = item.title.clone();
                let export_id = pl_id.clone();
                let delete_id = pl_id;
                extra_actions.push(
                    action("hub:detail:pl-rename", phrase("重命名", "Rename"), IconKind::Tag, 12.5, 650.0)
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_rename_playlist_dialog(rename_id.clone(), &rename_title, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:pl-export", phrase("导出 M3U8", "Export M3U8"), IconKind::External, 12.5, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.export_m3u8_dialog(export_id.clone(), window, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:pl-delete", phrase("删除歌单", "Delete playlist"), IconKind::Trash, 12.5, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.delete_local_playlist(&delete_id, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                );
            }
            let total_seconds = item.indices.iter().filter_map(|i|self.tracks.get(*i)).map(|t|t.duration).sum::<f64>();
            let subtitle = if total_seconds>0.{format!("{}   /   {}   /   {}",item.sub,item.meta,clock(total_seconds))}else{format!("{} · {}", item.sub, item.meta)};
            let drawer = self.canvas_detail(
                &item.title, &subtitle, rows, extra_actions,
                drawer_layout.stacked.then_some(drawer_layout.cover), cx,
            );
            if let Some(origin) = selected_rect {
                let [x,y,w,h] = forma_ui::AnchoredRectMorph::new(origin, [0.0,0.0,available,shelf_height]).sample(detail);
                let cover = self.album_cover_of(&item.indices);
                let side = lerp(origin[2], drawer_layout.cover, smooth_progress(detail,0.0,0.96));
                let inset = drawer_layout.inset * detail;
                let left = if drawer_layout.stacked { 0.0 } else { side + inset * 2.0 };
                let lining = self.album_liner(&item.indices, &item.title, drawer_layout, detail);
                body = body.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
                    .overflow_hidden()
                    .child(continuous_background(
                        lerp(cover_corner_radius(origin[2]), RadiusScale::SHEET, detail),
                        color_alpha(palette.card, (255.0 * detail) as u32),
                    ))
                    .child(lining)
                    .child(div().absolute().left(px(inset)).top(px(inset))
                        .child(if let Some(art) = self.custom_playlist_art(item.local_playlist_id.as_deref(), side) {
                            art
                        } else if let Some(transfer) = self.shared_album_art() {
                            transfer.album_slot(side).into_any_element()
                        } else {
                            self.shelf_sleeve(cover,item.indices.first().copied(),side)
                        }))
                    .child(div().absolute().left(px(left)).top_0()
                        .w(px((available - left).max(1.0))).h(px(shelf_height))
                        .opacity(smooth_progress(detail, 0.33, 0.93)).child(drawer)));
            }
        }
        let metrics = self.metrics();
        let view_active = match self.collection_view {
            CollectionView::Albums => 0,
            CollectionView::Artists => 1,
            CollectionView::Folders => 2,
            CollectionView::LocalPlaylists => 3,
            CollectionView::SmartPlaylists => 4,
        };
        let local_actions = active_view == CollectionView::LocalPlaylists;
        let wide_labels = crate::i18n::wide();
        let compact_tabs = if wide_labels {
            expanded.shelf_width < 820. || (local_actions && expanded.shelf_width < 990.)
        } else {
            expanded.shelf_width < 660. || (local_actions && expanded.shelf_width < 805.)
        };
        let tab_width = match (wide_labels, compact_tabs) {
            (true, true) => 424.,
            (true, false) => 646.,
            (false, true) => 378.,
            (false, false) => 552.,
        };
        let compact_actions = wide_labels && expanded.shelf_width < tab_width + 212.;
        let action_icon = |button: Button, icon, size| {
            if compact_actions {
                button.square(true).with_icon(IconSource::builtin(icon), 14.)
            } else {
                button.leading_icon(IconSource::builtin(icon), size)
            }
        };
        let view_tabs = show_controls.then(|| {
            let focus = self.focus.get("hub:collection:views", cx);
            Tabs::<Self>::new(
                ElementId::Name("hub:collection:views".into()),
                vec![
                    phrase("歌曲", "Songs").into(),
                    phrase("专辑", "Albums").into(),
                    phrase("歌手", "Artists").into(),
                    phrase("文件夹", "Folders").into(),
                    if compact_tabs { phrase("歌单", "Playlists") } else { phrase("本地歌单", "My playlists") }.into(),
                    if compact_tabs { phrase("智能", "Smart") } else { phrase("智能歌单", "Smart lists") }.into(),
                ],
                view_active + 1,
                &focus,
                |this, index, w, cx| {
                    if index == 0 {
                        this.navigate_library(library_nav::Destination::Songs, w, cx);
                        return;
                    }
                    let next = [
                        CollectionView::Albums,
                        CollectionView::Artists,
                        CollectionView::Folders,
                        CollectionView::LocalPlaylists,
                        CollectionView::SmartPlaylists,
                    ][index - 1];
                    if this.collection_view != next {
                        this.collection_view = next;
                        this.hub_album = None;
                        this.hub_detail_closing = false;
                        this.hub_shelf_scroll = gpui::ScrollHandle::new();
                        this.trigger_collection_reveal();
                        cx.notify();
                    }
                },
            )
            .variant(TabsVariant::Segmented)
            .leading(if compact_tabs { Vec::new() } else { vec![
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Queue))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Disc))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Artist))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Folder))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Playlist))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Filter))),
            ] })
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx)
            .w(px(tab_width)).flex_none()
        });
        let filter_row = show_controls.then(|| {
            if active_view == CollectionView::SmartPlaylists {
                return div().w_full().flex().items_center().gap(px(6.))
                    .child(div().flex_none().text_size(px(11.5)).text_color(rgb(palette.text_muted)).child(phrase("我的组合", "My mix")))
                    .child(self.smart_controls(cx,compact_tabs).min_w_0());
            }
            self.collection_filters(compact_tabs, has_filters, wrap_filters, cx)
        });

        // The library caption describes the catalogue. Result counts belong
        // beside the active view, including when the current filter is empty.
        let catalogue = if has_filters { self.unfiltered_shelf_count(active_view, items.len()) } else { items.len() };
        let heading_desc = match active_view {
            CollectionView::Albums => crate::ui_format!("{} 张本地专辑", "{} local albums", catalogue),
            CollectionView::Artists => crate::ui_format!("{} 位艺术家", "{} artists", catalogue),
            CollectionView::Folders => crate::ui_format!("{} 个文件夹", "{} folders", catalogue),
            CollectionView::LocalPlaylists => crate::ui_format!("{} 个本地歌单", "{} local playlists", catalogue),
            CollectionView::SmartPlaylists => crate::ui_format!("{} 个智能规则歌单", "{} smart playlists", items.len()),
        };

        let tools_btn_label = if let Some(job) = &self.library_mgr.loudness_job {
            crate::ui_format!("分析中 {}/{}", "Analyzing {}/{}", job.done, job.total)
        } else {
            phrase("曲库管理", if w < 810. { "Manage" } else { "Manage library" }).to_string()
        };
        let tools_btn_icon = if self.library_mgr.loudness_job.is_some() {
            IconKind::WaveScan
        } else {
            IconKind::Sliders
        };
        let tools_target_tab = if self.library_mgr.loudness_job.is_some() {
            crate::library_mgr::LibraryToolsTab::Loudness
        } else {
            crate::library_mgr::LibraryToolsTab::Folders
        };

        div()
            .w(px(w))
            .h(px(h))
            .px(px(layout.pad_x))
            .py(px(layout.pad_y))
            .flex()
            .flex_col()
            .when(layout.heading > 0.01, |card| card.child(
                div().flex().items_center().justify_between().h(px(layout.heading)).flex_none().overflow_hidden()
                    .mb(px(layout.heading_gap)).opacity(layout.heading_opacity)
                    .child(if layout.compact_heading {
                        div().flex().items_center().gap(px(8.0))
                            .child(Icon::builtin(IconKind::Disc, 17.0, palette.text).into_element())
                            .child(div().text_size(px(19.0)).font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(palette.text)).child(phrase("音乐库", "Library")))
                            .child(div().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(heading_desc))
                    } else {
                        Self::canvas_heading(palette, IconKind::Disc, phrase("音乐库", "Library"), heading_desc, w, page)
                    })
                    .when(page > 0.5, |header| header.child(
                        div()
                            .opacity(smooth_progress(page, 0.5, 0.92))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("hub:library:atlas".into(), phrase("音乐地图", if w < 720. { "Map" } else { "Music Map" }))
                                    .leading_icon(IconSource::builtin(IconKind::MusicMap), 15.)
                                    .variant(ButtonVariant::Tinted)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_atlas(cx);
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(
                                self.editor_shortcut(false, "library:clips", w<850.,palette,cx)
                            )
                            .child(
                                Button::new("hub:library:tools".into(), tools_btn_label)
                                    .leading_icon(IconSource::builtin(tools_btn_icon), 13.5)
                                    .variant(if self.library_mgr.loudness_job.is_some() {
                                        ButtonVariant::Tinted
                                    } else {
                                        ButtonVariant::Secondary
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_library_tools(tools_target_tab, cx);
                                    }))
                                    .into_animated_element(palette, metrics, self.reduced),
                            )
                            .child(self.library_search_trigger(w, cx)),
                    )),
            ))
            .when(show_controls, |card| {
                let total_filtered_tracks = projection.total;
                card.child(
                    div().h(px(layout.controls)).mb(px(layout.controls_gap)).flex_none().overflow_hidden()
                        .opacity(layout.controls_opacity)
                        .flex().flex_col().gap(px(6.0))
                        .child(
                            div().flex().items_center().justify_between().gap(px(8.0))
                                .children(view_tabs)
                                .child(
                                    div().flex().items_center().gap(px(6.0))
                                        .when(active_view == CollectionView::LocalPlaylists, |row| {
                                            row.child(
                                                action_icon(Button::new("hub:pl:new".into(),
                                                    if compact_tabs && !compact_actions { phrase("新建", "New") } else { phrase("新建歌单", "New playlist") }),
                                                    IconKind::Plus, 12.)
                                                    .variant(ButtonVariant::Primary)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.open_create_playlist_dialog(None, cx);
                                                    }))
                                                    .into_animated_element(palette, metrics, self.reduced),
                                            )
                                            .child(
                                                action_icon(Button::new("hub:pl:import".into(),
                                                    if compact_tabs && !compact_actions { phrase("导入", "Import") } else { phrase("导入 M3U8", "Import M3U8") }),
                                                    IconKind::Download, 12.5)
                                                    .variant(ButtonVariant::Secondary)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.import_m3u8_dialog(window, cx);
                                                    }))
                                                    .into_animated_element(palette, metrics, self.reduced),
                                            )
                                        })
                                        .when(active_view == CollectionView::SmartPlaylists || (local_actions && expanded.shelf_width > tab_width + if wide_labels { 365. } else { 300. }), |row| {
                                            let action = Button::new("hub:pl:manage".into(),
                                                if local_actions { phrase("管理", "Manage") } else { phrase("新建智能歌单", "New smart list") });
                                            let action = if compact_actions { action_icon(action, IconKind::Plus, 13.) } else { action };
                                            row.child(action.variant(ButtonVariant::Tinted)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    if local_actions { this.open_playlist_manager(cx); } else { this.new_smart_playlist(cx); }
                                                })).into_animated_element(palette, metrics, self.reduced))
                                        })
                                        .when(expanded.shelf_width > tab_width + if local_actions { 495.0 } else { 290.0 }, |row| {
                                            let count = if has_filters {
                                                let results = crate::ui_format!("{} 项 · {} 首", "{} items · {} tracks", items.len(), total_filtered_tracks);
                                                crate::ui_format!("筛选结果 · {}", "Filtered · {}", results)
                                            } else {
                                                crate::ui_format!("共 {} 项 · {} 首", "{} items · {} tracks", items.len(), total_filtered_tracks)
                                            };
                                            row.child(div().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(count))
                                        }),
                                ),
                        )
                        .children(filter_row),
                )
            })
            .child(body)
            .into_any_element()
    }

    fn canvas_heading(palette: ControlPalette, icon: IconKind, label: &str, description: String, width: f32, open: f32) -> gpui::Div {
        let heading_font = lerp((width * 0.07).clamp(13., 21.), if width<745.{19.}else{24.}, open);
        div().flex().flex_col().gap(px(4.0)).flex_none()
            .child(div().flex().items_center().gap(px(8.0))
                .child(Icon::new(IconSource::builtin(icon), heading_font * 0.83, palette.accent).into_element())
                .child(div().text_size(px(heading_font)).line_height(px(heading_font * 1.18))
                    .font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child(label.to_owned())))
            .when(width >= 145.0 && !description.is_empty(), |header| header.child(
                div().text_size(px(11.0)).line_height(px(14.0)).text_color(rgb(palette.text_muted)).child(description),
            ))
    }

    fn collection_playing_mark(&self, size: f32, palette: ControlPalette) -> AnyElement {
        if !self.snap.playing || self.reduced {
            let kind = if self.snap.playing { IconKind::Play } else { IconKind::Pause };
            return Icon::builtin(kind, size, palette.accent).into_element();
        }
        PlayingBars::new(size).color((palette.accent << 8) | 0xff)
            .levels(self.playing_bar_levels(), true).into_any_element()
    }

    fn queue_actions(
        &self,
        id: String,
        enqueue: impl Fn(&mut AppState, QueuePlacement, &mut Context<Self>) + Clone + 'static,
        cx: &Context<Self>,
    ) -> gpui::Div {
        self.row_queue_actions(id, enqueue, false, cx)
    }

    fn row_queue_actions(
        &self,
        id: String,
        enqueue: impl Fn(&mut AppState, QueuePlacement, &mut Context<Self>) + Clone + 'static,
        compact: bool,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let mut buttons = div().flex().items_center().gap(px(2.0)).flex_none();
        for (place, label) in [(QueuePlacement::Next, phrase("下一首", "Next")), (QueuePlacement::Tail, phrase("队尾", "Last"))] {
            let action = enqueue.clone();
            let key = if place == QueuePlacement::Next { format!("{id}:next") } else { id.clone() };
            buttons = buttons.child(
                Button::new(ElementId::Name(key.into()), label)
                    .compact_icon(compact, || track_actions::queue_glyph(place))
                    .variant(if place == QueuePlacement::Next { ButtonVariant::Ghost } else { ButtonVariant::Recessed })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        action(this, place, cx);
                    }))
                    .into_animated_element(self.palette(), self.metrics(), self.reduced)
                    .px(px(6.0)).py(px(3.0)).flex_none()
                    .when(compact, |key| track_actions::compact_key(key, label, self.palette()))
            );
        }
        buttons
    }

    pub(crate) fn canvas_track_row(
        &self, index: usize, title: &str, subtitle: &str, action: QAction, cx: &mut Context<Self>,
    ) -> AnyElement {
        self.canvas_track_row_inner(index, title, subtitle, action, false, cx)
    }

    fn canvas_track_row_inner(
        &self, index: usize, title: &str, subtitle: &str, action: QAction, compact: bool, cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let queued_track = match &action {
            QAction::Local(index) => self
                .tracks
                .get(*index)
                .map(|track| QueueTrack::Local(track.path.clone(), track.cue_start)),
            QAction::Online(song) | QAction::QueuedOnline(song) => Some(QueueTrack::Online(song.clone())),
            QAction::Manual { .. } => None,
        };
        let key = action.control_id(index);
        let download = phrase("下载", "Download");
        div().id(ElementId::Name(format!("hub:canvas:track:{key}").into()))
            .role(gpui::Role::Button)
            .aria_label(crate::ui_format!("播放 {title}", "Play {title}"))
            .aria_description(subtitle.to_owned())
            .tab_index(0)
            .flex().items_center().w_full().h(px(TRACK_ROW_HEIGHT))
            .gap(px(if compact { 3. } else { 10. })).px(px(if compact { 5. } else { 8. }))
            .rounded(px(RadiusScale::CONTROL)).cursor_pointer()
            .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
            .feedback_radius(palette.accent, false, self.reduced, RadiusScale::CONTROL)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                match &action {
                    QAction::Local(index) => this.play_index(*index, cx),
                    QAction::Online(song) => this.play_browsed_online(song.clone(), cx),
                    QAction::QueuedOnline(song) => this.play_queued_online(song, cx),
                    QAction::Manual { id, .. } => this.play_manual_entry(*id, cx),
                }
            }))
            .child(div().w(px(24.0)).flex_none().text_size(px(11.0)).text_color(rgb(palette.text_muted))
                .child(format!("{:02}", index + 1)))
            .when(compact, |row| row.child(
                div().flex_1().min_w_0().flex().flex_col()
                    .child(div().truncate().text_size(px(13.)).line_height(px(17.))
                        .text_color(rgb(palette.text)).child(title.to_owned()))
                    .child(div().truncate().text_size(px(11.)).line_height(px(14.))
                        .text_color(rgb(palette.text_muted)).child(subtitle.to_owned()))
            ))
            .when(!compact, |row| row
                .child(div().flex_1().min_w_0().truncate().text_size(px(13.0))
                    .text_color(rgb(palette.text)).child(title.to_owned()))
                .child(div().max_w(px(124.0)).truncate().text_size(px(11.0))
                    .text_color(rgb(palette.text_muted)).child(subtitle.to_owned())))
            .when_some(queued_track, |row, track| {
                let online_song = match &track {
                    QueueTrack::Online(song) => Some(song.clone()),
                    QueueTrack::Local(_, _) => None,
                };
                row.when_some(online_song, |row, song| row.child(
                    Button::new(ElementId::Name(format!("hub:canvas:download:{key}").into()), download)
                        .leading_icon(IconSource::builtin(IconKind::Download), 12.5)
                        .compact_icon(compact, || IconSource::builtin(IconKind::Download))
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.download_online_track(song.clone(), cx);
                        })).into_animated_element(palette, self.metrics(), self.reduced).px(px(8.0)).py(px(3.0)).flex_none()
                        .when(compact, |key| track_actions::compact_key(key, download, palette))
                ))
                .child(self.row_queue_actions(format!("hub:canvas:enqueue:{key}"),
                    move |this, place, cx| this.queue_track(track.clone(), place, cx), compact, cx))
            })
            .into_any_element()
    }

    pub(crate) fn canvas_local_track_row(
        &self,
        order: std::sync::Arc<Vec<usize>>,
        row: usize,
        track_index: usize,
        disc_count: usize,
        show_album: bool,
        album_art: Option<std::sync::Arc<gpui::RenderImage>>,
        tracks_width: f32,
        playlist_ctx: Option<(&str, usize)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let Some(track) = self.tracks.get(track_index) else {
            return div().into_any_element();
        };
        let is_playing = self.selected == Some(track_index) && self.online_queue.is_empty();
        let is_fav = self.is_local_track_favorite(track_index);
        let num_txt = if disc_count > 1 && track.disc_no > 0 {
            format!("D{}·{:02}", track.disc_no, row + 1)
        } else {
            format!("{:02}", row + 1)
        };
        let sub_txt = if show_album {
            format!("{} · {}", track.artist, track.album)
        } else {
            track.artist.clone()
        };
        let spec_txt = track_spec_tag(track);
        let tight = tracks_width < if playlist_ctx.is_some() { 720.0 } else { 575.0 };
        let compact_queue = track_actions::compact_local_queue(
            tracks_width, playlist_ctx.is_some(), tight, crate::i18n::current(),
        );
        let sub_txt = if tight { format!("{sub_txt} · {spec_txt}") } else { sub_txt };
        let hires = track.is_hires();
        let dur_txt = clock(track.duration);
        let q_track = QueueTrack::Local(track.path.clone(), track.cue_start);
        let playlist_reorder = playlist_ctx.map(|(id, len)| (id.to_string(), len));

        div()
            .id(ElementId::Name(format!("hub:album:row:{track_index}:{row}").into()))
            .role(gpui::Role::Button)
            .aria_label(crate::ui_format!("播放 {}", "Play {}", track.title))
            .aria_description(sub_txt.clone())
            .aria_selected(is_playing)
            .flex()
            .items_center()
            .w_full()
            .h(px(46.0))
            .gap(px(if tight { 3.0 } else { 8.0 }))
            .px(px(8.0))
            .rounded(px(RadiusScale::CONTROL))
            .when(self.hub_play_handoff.is_none(), |r| {
                r.tab_index(0).cursor_pointer()
                    .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                    .feedback_radius(palette.accent, is_playing, self.reduced, RadiusScale::CONTROL)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if this.hub_play_handoff.is_none() {
                    // The album's focusable children leave the tree during the handoff.
                    this.hub_focus.focus(window, cx);
                    this.play_from_selection(&order, row, cx);
                    // The selected file may be cold even though the sleeve in
                    // the drawer is already decoded (e.g. track 12 of an album).
                    if !this.lyrics_view && !this.reduced
                        && let Some(transfer) = this.hub_play_handoff.as_mut().and_then(|h| h.album.as_mut())
                        && let Some(art) = &album_art
                    {
                        transfer.artwork = Some(art.clone());
                    }
                }
            }))
            .child(
                div()
                    .w(px(if disc_count > 1 { 38.0 } else { 24.0 }))
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(if is_playing {
                        self.collection_playing_mark(13., palette)
                    } else {
                        div()
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(num_txt)
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.5))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(if is_playing { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(rgb(if is_playing { palette.accent } else { palette.text }))
                            .child(track.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(sub_txt),
                    ),
            )
            .when(!tight, |row| row.child(
                div()
                    .flex_none()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(RadiusScale::CHIP))
                    .bg(if hires {
                        color_alpha(palette.accent, 0x22)
                    } else {
                        rgba(palette.elevation().well_bg)
                    })
                    .font_family("Consolas")
                    .text_size(px(9.5))
                    .text_color(rgb(if hires { palette.accent } else { palette.text_muted }))
                    .child(spec_txt),
            ))
            .child(
                div()
                    .flex_none()
                    .w(px(36.0))
                    .text_right()
                    .font_family("Consolas")
                    .text_size(px(10.5))
                    .text_color(rgb(palette.text_muted))
                    .child(dur_txt),
            )
            .child(
                Button::new(
                    ElementId::Name(format!("hub:album:fav:{track_index}:{row}").into()),
                    if is_fav { phrase("取消喜欢", "Unlike") } else { phrase("喜欢", "Like") },
                )
                .with_icon(
                    IconSource::builtin(if is_fav {
                        IconKind::HeartFilled
                    } else {
                        IconKind::Heart
                    }),
                    13.0,
                )
                .variant(if is_fav {
                    ButtonVariant::Tinted
                } else {
                    ButtonVariant::Ghost
                })
                .square(true)
                .selected(is_fav)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_local_favorite(track_index, cx);
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .child(
                Button::new(
                    ElementId::Name(format!("hub:album:pl:{track_index}:{row}").into()),
                    phrase("添加到歌单", "Add to playlist"),
                )
                .with_icon(IconSource::builtin(IconKind::Playlist), 13.0)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_playlist_picker(track_index, cx);
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .when(show_album || self.album_tools, |entry|entry.child(
                Button::new(
                    ElementId::Name(format!("hub:album:tag:{track_index}:{row}").into()),
                    phrase("编辑标签与封面", "Edit tags and cover"),
                )
                .with_icon(IconSource::builtin(IconKind::Tag), 13.0)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_tag_editor_for_track(track_index, cx);
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .child(
                Button::new(
                    ElementId::Name(format!("hub:album:del:{track_index}:{row}").into()),
                    phrase("删除曲目（移入回收站）", "Move track to Recycle Bin"),
                )
                .with_icon(IconSource::builtin(IconKind::Trash), 13.0)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.request_delete_tracks(vec![track_index], phrase("删除本地曲目", "Delete local track"), cx);
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            )
            .when_some(playlist_reorder, |el, (pl_id, total_len)| {
                let up_id = pl_id.clone();
                let down_id = pl_id.clone();
                let rem_id = pl_id;
                el.child(
                    Button::new(ElementId::Name(format!("hub:pl:up:{track_index}:{row}").into()), phrase("上移", "Move up"))
                        .with_icon(IconSource::builtin(IconKind::ChevronUp), 12.0)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .disabled(row == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if row > 0 {
                                this.move_playlist_track(&up_id, row, row - 1, cx);
                            }
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .block_mouse_except_scroll()
                        .when(tight, |btn| btn.size(px(30.0)))
                        .flex_none(),
                )
                .child(
                    Button::new(ElementId::Name(format!("hub:pl:down:{track_index}:{row}").into()), phrase("下移", "Move down"))
                        .with_icon(IconSource::builtin(IconKind::ChevronDown), 12.0)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .disabled(row + 1 >= total_len)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if row + 1 < total_len {
                                this.move_playlist_track(&down_id, row, row + 1, cx);
                            }
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .block_mouse_except_scroll()
                        .when(tight, |btn| btn.size(px(30.0)))
                        .flex_none(),
                )
                .child(
                    Button::new(ElementId::Name(format!("hub:pl:rm:{track_index}:{row}").into()), phrase("移出歌单", "Remove from playlist"))
                        .with_icon(IconSource::builtin(IconKind::Close), 11.5)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_track_from_playlist_at(&rem_id, row, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .when(tight, |btn| btn.size(px(30.0)))
                        .flex_none(),
                )
            })
            .when(tracks_width >= if playlist_ctx.is_some() { 930. } else { 780. }, |d| {
                d.child(Button::new(ElementId::Name(format!("hub:album:radio:{track_index}:{row}").into()), phrase("电台", "Radio"))
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.radio_from_track(track_index, cx);
                    }))
                    .into_animated_element(palette, metrics, self.reduced)
                    .px(px(6.)).py(px(3.)).flex_none())
            })
            .child(self.row_queue_actions(format!("hub:album:enqueue:{track_index}:{row}"),
                move |this, place, cx| this.queue_track(q_track.clone(), place, cx),
                compact_queue, cx))
            .into_any_element()
    }

    fn canvas_detail(
        &mut self,
        title: &str,
        subtitle: &str,
        rows: AnyElement,
        extra_actions: Vec<AnyElement>,
        header_cover: Option<f32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let focus = self.focus.get("hub:detail:back", cx);
        let stacked = header_cover.is_some();
        let large = !stacked && self.hub_album.is_some() && self.vh>560.;
        let back_btn = Button::new("hub:detail:back".into(), if stacked { phrase("返回曲库", "Library") } else { phrase("收起", "Collapse") })
            .leading_icon(IconSource::builtin(IconKind::ChevronLeft), 13.0)
            .variant(ButtonVariant::Ghost)
            .focus(&focus)
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.hub_focus.focus(window, cx);
                this.close_collection_detail(cx);
            }))
            .into_animated_element(palette, self.metrics(), self.reduced);

        let has_actions = !extra_actions.is_empty();
        let cta_t = if self.reduced {
            1.0
        } else {
            smooth_progress(self.pl_mix.value().clamp(0.0, 1.0), 0.18, 0.85)
        };
        let mut actions_bar = div()
            .relative()
            .top(px(6.0 * (1.0 - cta_t)))
            .opacity(cta_t)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        for act in extra_actions {
            actions_bar = actions_bar.child(act);
        }

        let header = div().w_full().flex_none().flex().flex_col()
            .gap(px(if stacked { 6.0 } else if large{17.}else{10.}))
            .when(large,|r|r.mt(px(13.)))
            .when_some(header_cover, |head, side| head.h(px(side)).pl(px(side + 12.0)))
            .child(div().flex().items_center().justify_between().gap(px(8.0))
                .child(div().min_w_0().flex_1().flex().flex_col().gap(px(2.0))
                    .child(div().text_size(px(if stacked { 17.0 } else if large { 31. } else { 20.0 }))
                        .line_height(px(if stacked { 22.0 } else if large{42.}else { 26.0 }))
                        .truncate().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text)).child(title.to_owned()))
                    .child(div().text_size(px(if large{13.}else{11.})).line_height(px(if large{20.}else{15.})).truncate()
                        .text_color(rgb(palette.text_muted)).child(subtitle.to_owned())))
                .child(back_btn.flex_none()))
            .when(has_actions, |panel| panel.child(actions_bar));
        div().size_full().flex().flex_col().gap(px(if stacked { 8.0 } else { 10.0 }))
            .p(px(if stacked { 10.0 } else { 14.0 }))
            .child(header)
            .child(rows)
            .into_any_element()
    }

    fn render_recommendations_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.surface_palette(SurfaceTarget::Recommendations);
        let [x, y, w, h] = self.visual_card_rect(RECOMMENDATIONS);
        let progress = self.card_page_progress(RECOMMENDATIONS);
        let detail = if self.hub_playlist.is_some() { self.pl_mix.value().clamp(0.0, 1.0) } else { 0.0 };
        let pad = (w * 0.055).min(h * 0.11).clamp(8.0, 22.0);
        let available = (w - 2.0 * pad).max(1.0);
        if self.studio.section != crate::state::studio::Section::Lists && self.hub_playlist.is_none() {
            return self.render_studio([x,y,w,h],pad,progress,cx);
        }
        let side = (available * 0.60).min(730.0);
        let preview_density = smooth_progress(h, 98.0, 152.0);
        let artwork = lerp((w * 0.16).clamp(22.0, lerp(23.0, 52.0, preview_density)), 54.0, progress);
        let row_gap = lerp(3.0, 6.0, preview_density);
        let show_counts = h >= 111.0;
        let list_interactive = self.hub_play_handoff.is_none() && !self.hub_returning;
        let mut stack=div().flex().flex_col().gap(px(row_gap));
        if progress>0.56 && detail<0.45 && !self.tracks.is_empty(){
            let fade=smooth_progress(progress,0.56,0.97)*(1.-smooth_progress(detail,0.,0.45));
            stack=stack.child(div().w_full().opacity(fade).relative().top(px(8.*(1.-fade)))
                .child(self.sound_shelf(available,cx)));
        }
        let mut lists = self.local_recommendations(cx, artwork, show_counts, list_interactive,stack);
        if let Some(home) = self.online_home.as_ref().filter(|home| !home.lists.is_empty()) {
            for (i, list) in home.lists.iter().enumerate() {
                let title = list.display_name().to_owned();
                let artist = if list.kind == netease::ListKind::Radar {
                    phrase("根据听歌喜好自动续播", "Autoplay based on your listening").into()
                } else {
                    list.count.map(|count| crate::i18n::tracks(count as usize)).unwrap_or_default()
                };
                let cover = self.online_covers.get(&list.cover_key).cloned();
                let selected = self.hub_playlist == Some(i) && !self.hub_detail_closing;
                lists = lists.child(
                    div().id(ElementId::Name(format!("hub:recommendation:{i}:{}", list.cover_key).into()))
                        .flex().items_center().gap(px(9.0)).min_w_0()
                        .rounded(px(RadiusScale::CONTROL))
                        .when(list_interactive, |row| {
                            row.role(gpui::Role::Button)
                                .aria_label(title.clone())
                                .aria_description(artist.clone())
                                .aria_expanded(selected)
                                .tab_index(0).cursor_pointer()
                                .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                                .feedback_radius(palette.accent, selected, self.reduced, RadiusScale::CONTROL)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.hub_focus.focus(window, cx);
                                    this.select_recommendation(i, cx);
                                }))
                        })
                        .child(Self::collection_artwork(cover, artwork, palette))
                        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
                            .child(div().truncate().font_weight(FontWeight::MEDIUM).text_size(px(13.0))
                                .text_color(rgb(palette.text)).child(title))
                            .when(show_counts, |row| row.child(div().text_size(px(10.0))
                                .text_color(rgb(palette.text_muted)).child(artist)))),
                );
            }
        } else if self.login_confirmed {
            lists = lists.child(div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                .child(phrase("暂无推荐内容", "No recommendations yet")));
        } else {
            let focus = self.focus.get("hub:recommendation:login", cx);
            lists = lists
                .child(div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                    .child(if self.sources.active()=="netease"{phrase("登录后查看每日推荐与私人漫游", "Sign in for daily picks and personal radio")}else{phrase("在设置中添加音源，登录后查看歌单", "Add a source in Settings and sign in to see your playlists")}))
                .child(div().flex().child(
                    Button::new("hub:recommendation:login".into(), if self.sources.active().is_empty(){phrase("添加音源", "Add source").to_string()}else{crate::ui_format!("连接{}", "Connect {}",self.sources.short())})
                        .variant(ButtonVariant::Secondary).focus(&focus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_login(cx);
                        }))
                        .into_animated_element(palette, self.metrics(), self.reduced),
                ));
        }
        let preview_h = 2.0 * artwork + row_gap;
        let full_h = (h - pad * 2.6 - 55.0).max(preview_h);
        let scroll_ready = progress > 0.99 && self.page_mix.is_settled() && !self.hub_returning;
        let mut body = div().flex().gap(px(12.0 * detail)).min_h_0().flex_1()
            .child(div().id("hub:recommendation:list").w(px((available - (side + 12.0) * detail).max(1.0)))
                .max_h(px(lerp(preview_h, full_h, progress)))
                .flex_none().min_h_0()
                .when(!scroll_ready, |list| list.overflow_hidden())
                .when(scroll_ready, |list| list.overflow_y_scroll().track_scroll(&self.hub_recommendations_scroll))
                .child(lists));
        if detail > 0.005 {
            // Use the settled inner width, not the animated clipping viewport.
            let track_actions::DrawerLayout { compact_tracks, compact_header } =
                track_actions::DrawerLayout::new(side - 28., crate::i18n::current());
            let rows = if let CollectionLoad::Failed(error) = &self.sources.collection_load {
                div().flex().items_center().gap(px(12.)).text_size(px(12.)).text_color(rgb(palette.text_muted))
                    .child(error.clone())
                    .child(Button::new("hub:playlist:retry".into(), phrase("重新加载", "Retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_collection();
                            cx.notify();
                        })).into_animated_element(palette, self.metrics(), self.reduced))
                    .into_any_element()
            } else if self.online_songs.is_empty() {
                div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                    .child(if matches!(self.sources.collection_load, CollectionLoad::Loading) {
                        phrase("正在加载歌单…", "Loading playlist…")
                    } else {
                        phrase("歌单暂无歌曲", "Empty playlist")
                    }).into_any_element()
            } else {
                uniform_list("hub:playlist:tracks", self.online_songs.len(),
                    cx.processor(move |this, visible: Range<usize>, _, cx| {
                        visible.filter_map(|row| {
                            let song = this.online_songs.get(row)?;
                            Some(this.canvas_track_row_inner(row, &song.title, &song.artist,
                                QAction::Online(song.clone()), compact_tracks, cx))
                        }).collect()
                    }))
                    .track_scroll(&self.recommendation_tracks_scroll)
                    .with_sizing_behavior(ListSizingBehavior::Auto)
                    .flex_1().min_h_0().w_full().into_any_element()
            };
            let title = self.hub_playlist
                .and_then(|index| self.online_home.as_ref()?.lists.get(index))
                .map_or_else(|| self.online_title.clone(), |list| list.display_name().to_owned());
            let outgoing = self.recommendation_leave.as_ref().map(|(title, tracks)| {
                let mut preview = div().flex().flex_col().gap(px(14.0))
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(20.0)).child(title.clone()));
                for track in tracks {
                    preview = preview.child(div().h(px(TRACK_ROW_HEIGHT)).flex_none().truncate().child(track.title.clone()));
                }
                preview
            });
            let mix = if outgoing.is_some() { self.recommendation_mix.value().clamp(0.0, 1.0) } else { 1.0 };
            let metrics = self.metrics();
            let online_actions: Vec<AnyElement> = if self.online_songs.is_empty() {
                Vec::new()
            } else {
                let songs_play = self.online_songs.clone();
                let songs_shuf = self.online_songs.clone();
                let can_import = matches!(self.sources.collection_load, CollectionLoad::Ready)
                    && self.can_save_collection(cx);
                let list_key = self.sources.collection_key.clone();
                let provider = self.sources.active().to_owned();
                let shuffle = phrase("随机", "Shuffle");
                let save = phrase("导入本机", "Save locally");
                vec![
                    Button::new("hub:playlist:play-all".into(), if self.browsing_fm { phrase("开始漫游", "Start radio") } else { phrase("播放全部", "Play all") })
                        .leading_icon(IconSource::builtin(IconKind::Play), 13.0)
                        .variant(ButtonVariant::Primary)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_online_collection(&songs_play, false, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .into_any_element(),
                    Button::new("hub:playlist:shuffle".into(), shuffle)
                        .leading_icon(IconSource::builtin(IconKind::Shuffle), 13.5)
                        .compact_icon(compact_header, || IconSource::builtin(IconKind::Shuffle))
                        .variant(ButtonVariant::Secondary)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_online_collection(&songs_shuf, true, cx);
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .when(compact_header, |key| track_actions::compact_key(key, shuffle, palette))
                        .into_any_element(),
                    Button::new("hub:playlist:import".into(), save)
                        .compact_icon(compact_header, || IconSource::builtin(IconKind::FolderPlus))
                        .variant(ButtonVariant::Secondary)
                        .disabled(!can_import)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.sources.collection_key == list_key && this.sources.active() == provider {
                                this.import_platform_playlist(cx);
                            }
                        }))
                        .into_animated_element(palette, metrics, self.reduced)
                        .when(compact_header, |key| track_actions::compact_key(key, save, palette))
                        .into_any_element(),
                ]
            };
            let subtitle = if self.browsing_fm {
                if self.personal_fm_active() { self.fm_caption().to_owned() } else { phrase("播放时自动推荐新歌", "Discover more songs as you listen").to_owned() }
            } else { crate::i18n::tracks(self.online_songs.len()) };
            let drawer = self.canvas_detail(&title, &subtitle, rows, online_actions, None, cx);
            body = body.child(div().w(px(side * detail)).overflow_hidden().opacity(detail)
                .child(div().relative().w(px(side)).h_full().overflow_hidden()
                    .child(continuous_background(RadiusScale::SHEET, rgb(palette.card)))
                    .when_some(outgoing, |frame, content| frame.child(
                        div().absolute().inset_0().p(px(14.0)).opacity(1.0 - mix)
                            .text_color(rgb(palette.text)).child(content),
                    ))
                    .child(div().absolute().left(px(10.0 * (1.0 - mix))).right_0()
                        .top_0().bottom_0().opacity(mix).child(drawer))));
        }
        self.canvas_frame(RECOMMENDATIONS, [x, y, w, h], cx)
            .p(px(pad)).flex().flex_col().gap(px(pad * 0.6))
            .when(progress>0.56 && self.hub_playlist.is_none(),|d|d.child(self.studio_tabs(available,cx)))
            .when(progress<=0.56 || self.hub_playlist.is_some(),|d|d.child(Self::canvas_heading(palette, IconKind::Playlist,phrase("推荐歌单", "Featured playlists"),
                if show_counts { self.sources.name().to_owned() } else {String::new()},w,progress)))
            .child(body).into_any_element()
    }

    fn select_recommendation(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(home) = self.online_home.as_ref() else { return };
        let Some(list) = home.lists.get(index) else { return };
        if self.hub_playlist == Some(index) && !self.hub_detail_closing {
            self.close_collection_detail(cx);
            return;
        }
        if self.hub_playlist.is_some() && self.pl_mix.value() > 0.08 && !self.reduced {
            self.recommendation_leave = Some((self.online_title.clone(), self.online_songs.iter().take(18).cloned().collect()));
            self.recommendation_mix.jump_to(0.0);
            self.recommendation_mix.retarget(1.0);
        }
        self.browsing_fm = list.kind == netease::ListKind::Radar;
        self.online_title = list.display_name().to_owned();
        self.recommendation_tracks_scroll = gpui::UniformListScrollHandle::new();
        self.sources.collection_key = Some(list.cover_key.clone());
        self.sources.collection_load = CollectionLoad::Ready;
        self.online_songs = match list.kind {
            netease::ListKind::Daily => home.daily.clone(),
            netease::ListKind::Radar => home.fm.clone(),
            netease::ListKind::Playlist => {
                self.request_collection();
                Vec::new()
            }
        };
        self.hub_album = None;
        self.hub_playlist = Some(index);
        self.hub_detail_closing = false;
        self.open_canvas_page(RECOMMENDATIONS, cx);
        cx.notify();
    }

    fn render_queue_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.surface_palette(SurfaceTarget::Queue);
        let t = self.card_page_progress(0);
        let [x, y, w, h] = self.visual_card_rect(0);
        let (base_title, _, base_meta, base_row, mid_t, near_t) = self.zoom_metrics();
        let t_title = lerp(base_title, if w<745.{19.}else{24.}, t);
        let t_meta = lerp(base_meta, 12.0, t);
        let t_row = lerp(base_row, 14.0, t);
        let expanded = t > 0.55;
        let pad = (w * 0.064).min(h * 0.12).clamp(8.0, 24.0);
        let gap = (h * 0.045).clamp(4.0, 8.0);
        if expanded && self.history_visible(cx) {
            return self.render_history([x,y,w,h],pad,t_title,cx);
        }
        let row_height = lerp((t_row * 2.3).max(24.0), 42., t);
        let visible_rows = ((h - 2.0 * pad - t_title * 1.35 - gap + 2.0) / (row_height + 2.0))
            .floor().clamp(1.0, 5.0) as usize;
        #[derive(Clone, Copy)]
        enum QueueSource {
            OnlineQueue(usize),
            OnlineDaily(usize),
            Local(usize, usize),
        }
        let source = if self.itinerary.scoped {
            QueueSource::Local(0, 0)
        } else if !self.online_queue.is_empty() {
            let start = self.online_queue_pos + 1;
            let count = self.online_queue.len().saturating_sub(start);
            if count > 0 {
                QueueSource::OnlineQueue(count)
            } else {
                QueueSource::OnlineDaily(self.online_home.as_ref().map_or(0, |home| home.daily.len()))
            }
        } else if let Some(current) = self.selected {
            let start = (current + 1).min(self.tracks.len());
            QueueSource::Local(start, self.tracks.len().saturating_sub(start))
        } else {
            QueueSource::Local(0, self.tracks.len())
        };
        let automatic_len = match source {
            QueueSource::OnlineQueue(n) | QueueSource::OnlineDaily(n) | QueueSource::Local(_, n) => n,
        };
        let manual_len = self.manual_queue.len();
        let queue_len = manual_len + automatic_len;
        let has_rows = queue_len > 0;
        let max_artist_w = (w * 0.34).max(60.0);
        let metrics = self.metrics();
        let columns = queue_layout::Columns::new(w - 2. * pad, manual_len > 0);
        let item_at = move |this: &Self, row: usize| -> Option<queue_layout::Entry> {
            use queue_layout::Entry;
            if let Some(entry) = this.manual_queue.get(row) {
                let action = QAction::Manual {
                    id: entry.id,
                    can_raise: row > 0,
                    can_lower: row + 1 < this.manual_queue.len(),
                };
                return Some(match &entry.track {
                    QueueTrack::Local(path, cue_start) => {
                        let i = this.find_local_track(path, *cue_start);
                        let mut item = Entry::local(i.and_then(|i| this.tracks.get(i)), action);
                        if this.radio_active() {
                            item.album = i.and_then(|i| this.radio_reason(i)).unwrap_or(phrase("手动加入", "Added manually")).into();
                        }
                        item
                    }
                    QueueTrack::Online(song) => {
                        let mut item = Entry::online(song, action);
                        if this.radio_active() { item.album = phrase("手动加入", "Added manually").into(); }
                        item
                    }
                });
            }
            let index = row.checked_sub(this.manual_queue.len())?;
            match source {
                QueueSource::OnlineQueue(_) => {
                    let song = this.online_queue.get(this.online_queue_pos + 1 + index)?;
                    Some(Entry::online(song, QAction::QueuedOnline(song.clone())))
                }
                QueueSource::OnlineDaily(_) => {
                    let song = this.online_home.as_ref()?.daily.get(index)?;
                    Some(Entry::online(song, QAction::Online(song.clone())))
                }
                QueueSource::Local(start, _) => {
                    let index = start + index;
                    Some(Entry::local(Some(this.tracks.get(index)?), QAction::Local(index)))
                }
            }
        };
        let station=self.radio_active();
        let reduced = self.reduced;
        let build_row = move |i: usize, entry: queue_layout::Entry, row_op: f32, cx: &mut Context<Self>| {
            let queue_layout::Entry { title, artist, album, seconds, action } = entry;
            let artist=if expanded && station && !columns.album(){album.clone()}else{artist};
            let lead=expanded && i==0;
            let row_id = format!("hub:queue:{}", action.control_id(i));
            let actions = match &action {
                QAction::Manual { id, can_raise, can_lower } if expanded => {
                    let id = *id;
                    let buttons = [
                        (phrase("上移", "Move up"), IconKind::ChevronUp, Some(-1), *can_raise),
                        (phrase("下移", "Move down"), IconKind::ChevronDown, Some(1), *can_lower),
                        (phrase("移除", "Remove"), IconKind::Close, None, true),
                    ].into_iter().map(|(label, glyph, adjustment, enabled)| {
                        let key = match adjustment { Some(-1) => "上移", Some(_) => "下移", None => "移除" };
                        Button::new(ElementId::Name(format!("hub:queue:manual:{id}:{key}").into()), label)
                            .with_icon(IconSource::builtin(glyph), 13.).square(true)
                            .variant(ButtonVariant::Ghost).disabled(!enabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.edit_queue(id, adjustment, cx);
                            })).into_animated_element(palette, metrics, reduced).size(px(28.)).p_0()
                    });
                    Some(div().id(ElementId::Name(format!("hub:queue:edit:{id}").into())).flex().items_center().gap(px(2.0)).flex_none()
                        .block_mouse_except_scroll()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .children(buttons))
                }
                _ => None,
            };
            let row = div()
                .id(ElementId::Name(row_id.into()))
                .role(gpui::Role::Button)
                .aria_label(crate::ui_format!("播放 {title}", "Play {title}"))
                .w_full()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .h(px(row_height))
                .when(!expanded, |r| r.px(px(6.0)))
                .rounded(px(RadiusScale::CONTROL))
                .opacity(row_op)
                .when(lead,|r|r.bg(color_alpha(palette.accent,21)))
                .when(expanded && i%2==1, |r|r.bg(color_alpha(palette.text,6)))
                .aria_description(artist.clone())
                .when(row_op > 0.05, |row| row
                    .cursor_pointer().tab_index(0)
                    .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                    .feedback_radius(palette.accent, false, reduced, RadiusScale::CONTROL)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        match &action {
                            QAction::Online(song) => this.play_online(song.clone(), cx),
                            QAction::QueuedOnline(song) => this.play_queued_online(song, cx),
                            QAction::Local(index) => this.play_index(*index, cx),
                            QAction::Manual { id, .. } => this.play_manual_entry(*id, cx),
                        }
                    })));
            if expanded {
                let time = if seconds > 0. && seconds.is_finite() { clock(seconds) } else { "—".into() };
                return row.child(columns.cells(palette,
                    [format!("{:02}", i + 1), title, artist, album, time], false,
                    actions.map(|buttons| buttons.into_any_element()))).into_any_element();
            }
            row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(t_row))
                        .text_color(rgb(palette.text))
                        .child(title),
                )
                .child(
                    div()
                        .max_w(px(max_artist_w))
                        .truncate()
                        .text_size(px(t_meta))
                        .text_color(rgb(palette.text_muted))
                        .child(artist),
                )
                .into_any_element()
        };

        let body = if expanded {
            uniform_list(
                "hub:queue:list",
                queue_len,
                cx.processor(move |this, visible: Range<usize>, _, cx| {
                    visible
                        .filter_map(|i| {
                            let entry = item_at(this, i)?;
                            Some(build_row(i, entry, 1.0, cx))
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.hub_queue_scroll)
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        } else {
            let preview_n = queue_len.min(visible_rows);
            let mut list = div().w_full().max_w(px(840.0)).flex().flex_col().gap(px(2.0));
            for i in 0..preview_n {
                let row_op = match i {
                    0 | 1 => 1.0,
                    2 => mid_t,
                    _ => near_t,
                };
                if let Some(entry) = item_at(self, i) {
                    list = list.child(build_row(i, entry, row_op, cx));
                }
            }
            list.into_any_element()
        };
        self.canvas_frame(0, [x, y, w, h], cx)
        .child(
            div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .gap(px(gap))
                .p(px(pad))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex().items_center().gap(px(8.0))
                                .child(Icon::new(IconSource::builtin(IconKind::Queue), t_title * 0.83, palette.accent).into_element())
                                .child(div().text_size(px(t_title)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child(phrase("聆听序列", "Play queue"))),
                        )
                        .child(
                            div()
                                .text_size(px(t_meta))
                                .text_color(rgb(palette.text_muted))
                                .opacity(mid_t)
                                .min_w_0().truncate()
                                .child(if self.personal_fm_active() {
                                    let station = if self.mixed_fm() { phrase("混合漫游", "Mixed radio") } else { phrase("私人漫游", "Personal radio") };
                                    if expanded { format!("{station} · {}", self.fm_caption()) } else { station.into() }
                                } else if expanded && w > 480. {
                                    crate::ui_format!("接下来 {queue_len} 首", "Up next · {queue_len}")
                                } else if expanded {
                                    String::new()
                                } else if manual_len > 0 {
                                    crate::ui_format!("已排队 {manual_len} 首", "Queued · {manual_len}")
                                } else if !self.online_queue.is_empty() {
                                    phrase("接下来", "Up next").into()
                                } else {
                                    phrase("播放列表", "Queue").into()
                                }),
                        )
                        .when(expanded, |bar| bar.child(div().flex_1()).child(
                            Button::new("queue:organize".into(), phrase("歌单管理", "Playlists"))
                                .variant(ButtonVariant::Tinted)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_playlist_manager(cx);
                                })).into_animated_element(palette, metrics, self.reduced)
                        ).child(
                            Button::new("queue:history".into(), phrase("最近播放", "Recently played"))
                                .variant(ButtonVariant::Secondary)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.show_history(true, cx);
                                })).into_animated_element(palette, metrics, self.reduced)
                        )),
                )
                .when(expanded, |column| column.child(self.queue_manager(cx)))
                .when(expanded && has_rows, |column| column.child(columns.header(palette, self.radio_active())))
                .when(has_rows, |column| column.child(body))
                .when(!has_rows, |column| column.child(
                    div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                        .when(expanded, |d| d.flex_1().flex().flex_col().gap(px(12.)).items_center().justify_center()
                            .child(Icon::builtin(IconKind::Queue, 30., palette.text_muted).into_element()))
                        .child(if self.personal_fm_active() { self.fm_caption() } else if expanded { phrase("在曲目旁选择「下一首」或「队尾」即可排队", "Use Next or Last beside a track to queue it.") } else { phrase("暂无曲目", "No tracks yet") }),
                )),
        )
        .into_any_element()
    }

    fn render_card_body(&mut self, i: usize, _w: f32, _h: f32, s: f32) -> AnyElement {
        let palette = self.palette();
        let pad = (20.0 * s).round();
        let progress = |target| {
            let duration = self.transport_duration();
            let ratio = if duration > 0. { (self.snap.position / duration) as f32 } else { 0. };
            let height = (4. * s).max(2.);
            div().flex_1().h(px(height)).child(
                forma_ui::ProgressBar::new(ElementId::named_usize("room:progress", i), ratio)
                    .surface(self.surfaces.get(target))
                    .height(height)
                    .label(phrase("播放进度", "Playback progress"))
                    .into_element(palette, self.metrics()),
            )
        };
        let mut col = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px((6.0 * s).max(2.0)))
            .p(px(pad))
            .w_full();

        let kicker = match i {
            0 => phrase("空间 01 · 首页", "Space 01 · Home"),
            1 => phrase("空间 02 · 曲库", "Space 02 · Library"),
            2 => phrase("空间 03 · 播放", "Space 03 · Player"),
            _ => phrase("空间 04 · 设置", "Space 04 · Settings"),
        };
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px((5.0 * s).max(3.0)))
                .child(
                    div()
                        .w(px((5.0 * s).max(3.0)))
                        .h(px((5.0 * s).max(3.0)))
                        .rounded(px(3.0))
                        .bg(rgba(0x5676ffcc)),
                )
                .child(
                    div()
                        .text_size(px((11.0 * s).max(8.0)))
                        .text_color(rgb(palette.text_muted))
                        .child(kicker),
                ),
        );

        match i {
            0 => {
                let (title, sub) = if let Some(now) = &self.now_online {
                    (now.title.clone(), now.artist.clone())
                } else {
                    (
                        self.current_track()
                            .map(|t| t.title.clone())
                            .unwrap_or_else(|| phrase("还没有播放记录", "Nothing played yet").into()),
                        self.current_track()
                            .map(|t| format!("{} · {}", t.artist, t.album))
                            .unwrap_or_else(|| phrase("从曲库选一首开始", "Pick a song from your library").into()),
                    )
                };
                let meta = crate::ui_format!(
                    "上次听到 {} / {}", "Last position · {} / {}",
                    clock(self.snap.position),
                    clock(self.snap.duration)
                );
                col = col
                    .child(
                        div()
                            .text_size(px((21.0 * s).max(12.0)))
                            .text_color(rgb(palette.text))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px((13.0 * s).max(9.0)))
                            .text_color(rgb(palette.text_muted))
                            .truncate()
                            .child(sub),
                    )
                    .child(
                        div()
                            .text_size(px((11.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(meta),
                    )
                    .child(div().flex_1());
                let thumb = (40.0 * s).round();
                let mut foot = div().flex().flex_row().items_center().gap(px(10.0 * s));
                let thumb_img = if !self.online_queue.is_empty() {
                    self.playing_online_cover()
                } else {
                    self.selected.and_then(|t| self.cover_of(t))
                };
                if let Some(img) = thumb_img {
                    foot = foot.child(Self::collection_artwork(Some(img), thumb, palette));
                }
                foot = foot.child(progress(SurfaceTarget::Queue));
                col = col.child(foot);
            }
            1 => {
                let albums = self.album_shelf.len();
                let artists = self.artist_shelf.len();
                let (khz, bits) = highest_spec(&self.tracks);
                col = col
                    .child(
                        div()
                            .text_size(px((21.0 * s).max(12.0)))
                            .text_color(rgb(palette.text))
                            .child(phrase("曲库", "Library")),
                    )
                    .child(
                        div()
                            .text_size(px((13.0 * s).max(9.0)))
                            .text_color(rgb(palette.text_muted))
                            .truncate()
                            .child(format!("{} · {} · {}",
                                crate::i18n::tracks(self.tracks.len()),
                                crate::i18n::units(albums, "专辑", "album"),
                                crate::i18n::units(artists, "歌手", "artist")
                            )),
                    )
                    .child(
                        div()
                            .text_size(px((11.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(crate::ui_format!("最高 {} kHz / {} bit", "Up to {} kHz / {} bit", rate_khz(khz), bits)),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0 * s))
                            .text_size(px((10.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(phrase("FLAC / ALAC · 本地无损", "FLAC / ALAC · Local lossless")),
                    );
            }
            2 => {
                let (title, sub) = if let Some(now) = &self.now_online {
                    (now.title.clone(), now.artist.clone())
                } else {
                    (
                        self.current_track()
                            .map(|t| t.title.clone())
                            .unwrap_or_else(|| phrase("未选择曲目", "No track selected").into()),
                        self.current_track()
                            .map(|t| format!("{} · {}", t.artist, t.album))
                            .unwrap_or_else(|| phrase("曲库里点一首开始", "Choose a song in your library").into()),
                    )
                };
                let meta = if self.selected.is_some() {
                    format!(
                        "{} · {}",
                        self.snap.spec.codec,
                        source_resolution(&self.snap.spec),
                    )
                } else {
                    phrase("WASAPI · 等待播放", "WASAPI · Ready").into()
                };
                col = col
                    .child(
                        div()
                            .text_size(px((21.0 * s).max(12.0)))
                            .text_color(rgb(palette.text))
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px((13.0 * s).max(9.0)))
                            .text_color(rgb(palette.text_muted))
                            .truncate()
                            .child(sub),
                    )
                    .child(
                        div()
                            .text_size(px((11.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(meta),
                    )
                    .child(div().flex_1());
                let thumb = (40.0 * s).round();
                let mut foot = div().flex().flex_row().items_center().gap(px(10.0 * s));
                let thumb_img = if !self.online_queue.is_empty() {
                    self.playing_online_cover()
                } else {
                    self.selected.and_then(|t| self.cover_of(t))
                };
                if let Some(img) = thumb_img {
                    foot = foot.child(Self::collection_artwork(Some(img), thumb, palette));
                }
                foot = foot.child(progress(SurfaceTarget::Playback));
                col = col.child(foot);
            }
            _ => {
                let mode = match self.snap.mode {
                    forma_audio::OutputMode::Exclusive => phrase("WASAPI 独占", "WASAPI exclusive"),
                    forma_audio::OutputMode::Shared => phrase("WASAPI 共享", "WASAPI shared"),
                };
                let thumb = (40.0 * s).round();
                col = col
                    .child(
                        div()
                            .text_size(px((21.0 * s).max(12.0)))
                            .text_color(rgb(palette.text))
                            .child(phrase("设置", "Settings")),
                    )
                    .child(
                        div()
                            .text_size(px((13.0 * s).max(9.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(phrase("输出 · 外观 · 账号", "Output · Appearance · Account")),
                    )
                    .child(
                        div()
                            .text_size(px((11.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(mode),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0 * s))
                            .child(
                                div()
                                    .w(px(thumb))
                                    .h(px(thumb))
                                    .rounded(px(6.0 * s))
                                    .bg(rgba(0x1a1d2210))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px((16.0 * s).max(10.0)))
                                    .text_color(rgb(palette.text))
                                    .child("⛭"),
                            ),
                    );
            }
        }
        col.into_any_element()
    }

    /* ══════════ expansion ══════════ */

    fn expansion_rects(&self, e: &Expansion) -> ([f32; 4], [f32; 4]) {
        let (icon_slot, panel_slot) = self.slots();
        let p = e.prog.value().clamp(0.0, 1.0);
        (
            rect_lerp(e.origin, icon_slot, p),
            rect_lerp(e.origin, panel_slot, p),
        )
    }

    fn render_expansion(
        &mut self,
        e: &Expansion,
        top: bool,
        top_prog: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (icon, panel) = self.expansion_rects(e);
        let prog = e.prog.value().clamp(0.0, 1.0);
        // A parent space stays present while a nested expansion closes: it
        // rises from the dim layer back to full light with the child's spring.
        let dim = if top {
            1.0
        } else {
            0.4 + 0.6 * (1.0 - top_prog)
        };
        let palette = self.palette();

        let room_material = self.surfaces.sheet(match e.room {
            Room::Play => SurfaceTarget::Playback,
            Room::Settings => SurfaceTarget::Settings,
            Room::Home => SurfaceTarget::Queue,
            Room::Library => SurfaceTarget::Library,
        }, self.reduced).without_shadow();
        let icon_el = div()
            .absolute()
            .left(px(icon[0]))
            .top(px(icon[1]))
            .w(px(icon[2]))
            .h(px(icon[3]))
            .rounded(px(RadiusScale::TILE))
            .overflow_hidden()
            .opacity(dim)
            .child(GlassSheet::new("hub:room:identity:material".into(), GlassTier::Card)
                .material_config(room_material)
                .backdrop(self.surface_backdrop(false))
                .background(palette))
            .child(if top || e.entity.is_none() {
                self.render_identity_body(e, icon[2])
            } else {
                div().into_any_element()
            });

        let content_op = if top {
            ((prog - 0.45) / 0.55).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let panel_w = panel[2];
        let panel_h = panel[3];

        let mut panel_el = div()
            .absolute()
            .left(px(panel[0]))
            .top(px(panel[1]))
            .w(px(panel_w))
            .h(px(panel_h))
            .rounded(px(RadiusScale::SHEET))
            .overflow_hidden()
            .opacity((0.35 + 0.65 * prog) * dim)
            .flex()
            .flex_col()
            .child(GlassSheet::new("hub:room:material".into(), GlassTier::Sheet)
                .material_config(room_material)
                .backdrop(self.surface_backdrop(false))
                .background(palette))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .opacity(if top { content_op } else { 1.0 })
                    .child(if top {
                        self.render_room_body(e, panel_w, panel_h, window, cx)
                    } else {
                        div().into_any_element()
                    }),
            );
        if !top {
            panel_el = panel_el.occlude();
        }

        if icon[2] < 2.0 || icon[3] < 2.0 {
            panel_el.into_any_element()
        } else {
            div()
                .child(icon_el)
                .child(panel_el)
                .into_any_element()
        }
    }

    fn room_title(&self, e: &Expansion) -> (String, String) {
        if let Some((kind, idx)) = e.entity {
            match kind {
                LibKind::Albums => {
                    if let Some(a) = self.album_shelf.get(idx) {
                        let title = if a.title.trim().is_empty() {
                            phrase("未命名专辑", "Untitled album").to_string()
                        } else {
                            a.title.clone()
                        };
                        let artist = if a.artist.trim().is_empty() {
                            phrase("未知艺术家", "Unknown artist")
                        } else {
                            a.artist.as_str()
                        };
                        return (title, format!("{} · {} · {}", phrase("专辑", "Album"), artist, crate::i18n::tracks(a.indices.len())));
                    }
                }
                LibKind::Artists => {
                    if let Some(a) = self.artist_shelf.get(idx) {
                        return (a.name.clone(), crate::ui_format!("歌手 · {} · {}", "Artist · {} · {}", crate::i18n::units(a.albums.len(), "专辑", "album"), crate::i18n::tracks(a.indices.len())));
                    }
                }
                LibKind::Songs => {}
            }
            (phrase("详情", "Details").into(), String::new())
        } else {
            match e.room {
                Room::Home => (phrase("首页", "Home").into(), self.sources.name().into()),
                Room::Library => (phrase("曲库", "Library").into(), String::new()),
                Room::Play => (
                    phrase("正在播放", "Now playing").into(),
                    self.current_track()
                        .map(|t| format!("{} · {}", t.artist, t.album))
                        .or_else(|| self.now_online.as_ref().map(|n| n.artist.clone()))
                        .unwrap_or_default(),
                ),
                Room::Settings => (phrase("设置", "Settings").into(), phrase("输出 · 外观 · 账号", "Output · Appearance · Account").into()),
            }
        }
    }

    fn render_panel_header(&mut self, e: &Expansion, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let (title, meta) = self.room_title(e);
        let back = Button::new("hub:back".into(), phrase("返回", "Back"))
            .variant(ButtonVariant::Ghost)
            .leading_icon(IconSource::builtin(IconKind::ChevronLeft), 13.)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.hub_close_top(cx);
            }))
            .into_animated_element(palette, self.metrics(), self.reduced)
            .h(px(30.)).px(px(7.)).py_0().text_size(px(12.));
        div()
            .h(px(HEADER_H))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .px(px(16.0))
            .child(back)
            .child(
                div()
                    .text_size(px(22.0))
                    .text_color(rgb(palette.text))
                    .child(title),
            )
            .child(div().flex_1())
            .child(
                div()
                    .max_w(px((w - 420.0).max(160.0)))
                    .truncate()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_muted))
                    .child(meta),
            )
            .into_any_element()
    }

    fn render_identity_body(&mut self, e: &Expansion, w: f32) -> AnyElement {
        let palette = self.palette();
        let inner = (w - 40.0).max(120.0);
        let mut col = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(20.0))
            .w_full()
            .h_full();

        if let Some((kind, idx)) = e.entity {
            col = col.child(self.render_entity_identity(kind, idx, inner, &palette));
        } else {
            let card_i = e.root;
            col = col.child(self.render_card_body(card_i, inner, 200.0, 1.0));
        }

        if let Some(now) = &self.now_online {
            col = col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .mt(px(4.0))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(rgba(0x2fbf7acc)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text))
                            .child(crate::ui_format!("正在播放 · {}", "Now playing · {}", now.title)),
                    ),
            );
        }
        col = col
            .child(div().h(px(1.0)).w_full().bg(rgba(0x1a1d220f)))
            .child(div().flex_1());

        // Kind-specific extras: information lives only on the left column.
        let mut extra = div().flex().flex_col().gap(px(6.0));
        let row = |k: &str, v: String| {
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(76.0))
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                        .child(k.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text))
                        .truncate()
                        .child(v),
                )
                .into_any_element()
        };
        let (khz, bits) = highest_spec(&self.tracks);
        if let Some((kind, idx)) = e.entity {
            match kind {
                LibKind::Albums => {
                    if let Some(a) = self.album_shelf.get(idx) {
                        extra = extra
                            .child(row(phrase("曲目", "Tracks"), crate::i18n::tracks(a.indices.len())))
                            .child(row(phrase("时长", "Duration"), clock(total_duration(&self.tracks, Some(&a.indices)))))
                            .child(row(
                                phrase("最高规格", "Peak format"),
                                format!("{} kHz / {} bit", rate_khz(khz), bits),
                            ));
                    }
                }
                LibKind::Artists => {
                    if let Some(a) = self.artist_shelf.get(idx) {
                        extra = extra
                            .child(row(phrase("专辑", "Albums"), crate::ui_format!("{} 张", "{}", a.albums.len())))
                            .child(row(phrase("曲目", "Tracks"), crate::i18n::tracks(a.indices.len())))
                            .child(row(phrase("总时长", "Total time"), clock(total_duration(&self.tracks, Some(&a.indices)))));
                    }
                }
                LibKind::Songs => {}
            }
        } else {
            match e.room {
                Room::Home => {
                    extra = extra
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(11.0))
                                        .bg(rgba(0x1a1d2214))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.0))
                                        .child(phrase("云", "ID")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(palette.text))
                                        .child(if self.login_confirmed {
                                            crate::ui_format!("{} · 已登录", "{} · Signed in",self.sources.name())
                                        } else {
                                            crate::ui_format!("{} · 未登录", "{} · Signed out",self.sources.name())
                                        }),
                                ),
                        )
                        .child(row(phrase("无损", "Lossless"), crate::ui_format!("{} / {} 首", "{} / {}", self.tracks.iter().filter(|t| t.lossless).count(), self.tracks.len())))
                        .child(row(phrase("最高规格", "Peak format"), format!("{} kHz / {} bit", rate_khz(khz), bits)))
                        .child(row(phrase("每日推荐", "Daily picks"), phrase("登录后自动同步", "Syncs on sign-in").into()));
                }
                Room::Library => {
                    extra = extra
                        .child(row(phrase("曲目", "Tracks"), crate::i18n::tracks(self.tracks.len())))
                        .child(row(phrase("专辑", "Albums"), crate::ui_format!("{} 张", "{}", self.album_shelf.len())))
                        .child(row(phrase("歌手", "Artists"), crate::ui_format!("{} 位", "{}", self.artist_shelf.len())))
                        .child(row(phrase("总时长", "Total time"), clock(total_duration(&self.tracks, None))));
                }
                Room::Play => {
                    extra = extra
                        .child(row(phrase("缓冲", "Buffer"), format!("{:.2} s", self.snap.buffered)))
                        .child(row(phrase("欠载", "Underruns"), crate::ui_format!("{} 次", "{}", self.snap.underruns)))
                        .child(row(phrase("音量", "Volume"), format!("{:.0}%", self.snap.volume * 100.0)))
                        .child(row(
                            phrase("状态", "Status"),
                            if self.snap.playing { phrase("播放中", "Playing") } else { phrase("暂停", "Paused") }.into(),
                        ));
                }
                Room::Settings => {
                    for (mat, role) in [
                        (phrase("流明 Lumen", "Lumen"), phrase("根卡片", "Main card")),
                        (phrase("轨道 Orbit", "Orbit"), phrase("左身份卡", "Identity card")),
                        (phrase("澄澈 Clear", "Clear"), phrase("面板 / 头部", "Panels / Headers")),
                        (phrase("星云 Nebula", "Nebula"), phrase("菜单 / 弹层", "Menus / Popovers")),
                    ] {
                        extra = extra.child(row(mat, role.into()));
                    }
                }
            }
        }
        col.child(extra).into_any_element()
    }

    fn render_entity_identity(
        &mut self,
        kind: LibKind,
        idx: usize,
        _w: f32,
        palette: &ControlPalette,
    ) -> AnyElement {
        let (title, sub, cover) = match kind {
            LibKind::Albums => {
                let groups = &self.album_shelf;
                let Some(a) = groups.get(idx) else {
                    return div().into_any_element();
                };
                let cover = a
                    .indices
                    .first()
                    .and_then(|&i| self.cover_of(i));
                (a.title.clone(), a.artist.clone(), cover)
            }
            LibKind::Artists => {
                let groups = &self.artist_shelf;
                let Some(a) = groups.get(idx) else {
                    return div().into_any_element();
                };
                let cover = a.indices.first().and_then(|&i| self.cover_of(i));
                (a.name.clone(), crate::ui_format!("{} 专辑", "{} albums", a.albums.len()), cover)
            }
            LibKind::Songs => {
                let cover = self.cover_of(idx);
                let t = self.tracks.get(idx);
                (
                    t.map(|t| t.title.clone()).unwrap_or_default(),
                    t.map(|t| t.artist.clone()).unwrap_or_default(),
                    cover,
                )
            }
        };
        let size = 96.0;
        let source = match kind {
            LibKind::Albums => self.album_shelf.get(idx).and_then(|a| a.indices.first().copied()),
            LibKind::Artists => self.artist_shelf.get(idx).and_then(|a| a.indices.first().copied()),
            LibKind::Songs => Some(idx),
        };
        let img = self.shelf_sleeve(cover, source, size);
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(img)
            .child(
                div()
                    .text_size(px(20.0))
                    .text_color(rgb(palette.text))
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_muted))
                    .truncate()
                    .child(sub),
            )
            .into_any_element()
    }

    fn render_room_body(
        &mut self,
        e: &Expansion,
        w: f32,
        h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some((kind, idx)) = e.entity {
            return self.render_entity_room(
                kind,
                idx,
                w,
                h,
                e.prog.value().clamp(0.0, 1.0),
                cx,
            );
        }
        match e.room {
            Room::Home => self.render_home_room(w, h, cx),
            Room::Library => self.render_lib_room(w, h, cx),
            Room::Play => self.render_play_room(w, h, 1.0, window, cx),
            Room::Settings => self.render_settings_room(w, h, window, cx),
        }
    }

    /* ══════════ rooms ══════════ */

    fn render_home_room(&mut self, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let inner_w = (w - 32.0).max(200.0);
        let online = self.online_home.clone();

        let header: AnyElement = if let Some(home) = &online {
            let nick = if home.nickname.is_empty() {
                self.sources.short().to_string()
            } else {
                home.nickname.clone()
            };
            let vip = if home.vip { " · VIP" } else { "" };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .text_color(rgb(palette.text))
                        .child(format!("{nick}{vip}")),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                            .child(if self.sources.active()=="netease"{phrase("每日推荐 / 私人漫游 / 歌单", "Daily picks / Personal radio / Playlists")}else{self.sources.name()}),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(15.0))
                        .text_color(rgb(palette.text))
                        .child(phrase("在线推荐", "Online picks")),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                        .child(if self.sources.active().is_empty(){phrase("请在设置中添加音乐源", "Add a music source in Settings").to_string()}else{crate::ui_format!("登录{}后同步歌单", "Sign in to {} to sync playlists",self.sources.name())}),
                )
                .into_any_element()
        };

        // Cover wall: real NetEase shelves when signed in, demo covers before.
        let wall: AnyElement = if let Some(home) = &online {
            let cols = ((inner_w + 10.0) / 72.0).floor().clamp(2.0, 4.0) as usize;
            let lists: Vec<netease::OnlineList> =
                home.lists.iter().take(cols * 2).cloned().collect();
            let mut wall = div().flex().flex_col().gap(px(10.0));
            for (ci, chunk) in lists.chunks(cols).enumerate() {
                let count = chunk.len();
                let tw = ((inner_w - (count.saturating_sub(1)) as f32 * 10.0) / count as f32)
                    .clamp(44.0, 150.0);
                let mut row = div().flex().flex_row().gap(px(10.0));
                for (j, l) in chunk.iter().enumerate() {
                    let i = ci * cols + j;
                    let cover = self.online_covers.get(&l.cover_key).cloned();
                    let img = match cover {
                        Some(img) => Self::collection_artwork(Some(img), tw, palette),
                        None => Self::glass_cover(Sleeve::new(l.display_name(), "", palette.is_dark()), tw).into_any_element(),
                    };
                    let kind = l.kind;
                    let key = l.cover_key.clone();
                    let daily = home.daily.clone();
                    let fm = home.fm.clone();
                    let detail_title = l.name.clone();
                    let name = l.display_name().to_owned();
                    let count_label = if kind == netease::ListKind::Radar {
                        phrase("自动续播", "Autoplay").to_owned()
                    } else {
                        l.count.map(|c| crate::i18n::tracks(c as usize)).unwrap_or_else(|| phrase("歌单", "Playlist").into())
                    };
                    row = row.child(
                        div()
                            .id(ElementId::Name(format!("hub:online:{i}:{key}").into()))
                            .w(px(tw))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .role(gpui::Role::Button)
                            .aria_label(name.clone())
                            .aria_description(count_label.clone())
                            .tab_index(0).cursor_pointer()
                            .rounded(px(RadiusScale::TILE))
                            .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                            .feedback_radius(palette.accent, false, self.reduced, RadiusScale::TILE)
                            .on_click(cx.listener(move |this, _, _, cx| match kind {
                                netease::ListKind::Daily => {
                                    this.sources.collection_key = Some(key.clone());
                                    this.sources.collection_load = CollectionLoad::Ready;
                                    this.browsing_fm = false;
                                    this.online_title = phrase("每日推荐", "Daily picks").into();
                                    this.online_songs = daily.clone();
                                    this.online_open = true;
                                    this.online_status = phrase("点击歌曲开始播放", "Select a song to play").into();
                                    cx.notify();
                                }
                                netease::ListKind::Radar => {
                                    this.sources.collection_key = Some(key.clone());
                                    this.sources.collection_load = CollectionLoad::Ready;
                                    this.browsing_fm = true;
                                    this.online_title = phrase(netease::FM_TITLE, "Personal radio").into();
                                    this.online_songs = fm.clone();
                                    this.online_open = true;
                                    this.online_status = phrase("点击歌曲开始播放", "Select a song to play").into();
                                    cx.notify();
                                }
                                netease::ListKind::Playlist => {
                                    this.sources.collection_key = Some(key.clone());
                                    this.online_title = detail_title.clone();
                                    this.online_songs.clear();
                                    this.request_collection();
                                    cx.notify();
                                }
                            }))
                            .child(img)
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(rgb(palette.text))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(10.0))
                                    .text_color(rgb(palette.text_muted))
                                    .child(count_label),
                            ),
                    );
                }
                wall = wall.child(row);
            }
            wall.into_any_element()
        } else {
            let recs: [(&str, &str, usize); 4] = [
                (phrase("每日推荐", "Daily picks"), phrase("登录后同步", "Sync on sign-in"), 0),
                (if self.sources.active()=="netease"{phrase(netease::FM_TITLE, "Personal radio")}else{phrase("我的歌单", "My playlists")}, phrase("登录后同步", "Sync on sign-in"), 1),
                (phrase("深夜 City Pop", "Late Night City Pop"), phrase("示例歌单", "Sample playlist"), 2),
                (phrase("黄昏后摇", "Dusk Post-Rock"), phrase("示例歌单", "Sample playlist"), 3),
            ];
            let rec_w = ((inner_w - 3.0 * 12.0) / 4.0).max(44.0);
            let mut rec_row = div().flex().flex_row().gap(px(12.0));
            for (ri, (title, sub, track)) in recs.iter().enumerate() {
                let track = *track;
                let cover = self.cover_of(track);
                let img = self.shelf_sleeve(cover, Some(track), rec_w);
                rec_row = rec_row.child(
                    div()
                        .id(ElementId::Name(format!("hub:rec:{ri}:{title}").into()))
                        .w(px(rec_w))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .role(gpui::Role::Button)
                        .aria_label(title.to_string())
                        .aria_description(phrase("登录查看", "Sign in to view"))
                        .tab_index(0).cursor_pointer()
                        .rounded(px(RadiusScale::TILE))
                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                        .feedback_radius(palette.accent, false, self.reduced, RadiusScale::TILE)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_login(cx);
                        }))
                        .child(img)
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(rgb(palette.text))
                                .child(title.to_string()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(10.0))
                                .text_color(rgb(palette.text_muted))
                                .child(sub.to_string()),
                        ),
                );
            }
            rec_row.into_any_element()
        };

        // Preview rows: online daily picks when signed in, local recent before.
        let mut rows = div().flex().flex_col().gap(px(2.0));
        let list_header: String;
        if let Some(home) = &online {
            list_header = phrase("每日推荐", "Daily picks").into();
            let n = (((h - 232.0) / 30.0).floor() as usize).clamp(1, 10);
            for (i, s) in home.daily.iter().take(n).enumerate() {
                let s2 = s.clone();
                rows = rows.child(
                    div()
                        .id(ElementId::Name(format!("hub:daily:{i}:{}:{}", s.provider, s.id).into()))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .h(px(28.0))
                        .px(px(6.0))
                        .rounded(px(RadiusScale::CONTROL))
                        .role(gpui::Role::Button)
                        .aria_label(crate::ui_format!("播放 {}", "Play {}", s.title))
                        .aria_description(s.artist.clone())
                        .tab_index(0).cursor_pointer()
                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                        .feedback_radius(palette.accent, false, self.reduced, RadiusScale::CONTROL)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.play_online(s2.clone(), cx)
                        }))
                        .child(
                            div()
                                .w(px(18.0))
                                .flex_none()
                                .text_size(px(10.0))
                                .text_color(rgb(palette.text_muted))
                                .child(format!("{:02}", i + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(rgb(palette.text))
                                .child(s.title.clone()),
                        )
                        .child(
                            div()
                                .max_w(px((inner_w * 0.36).max(60.0)))
                                .truncate()
                                .text_size(px(10.5))
                                .text_color(rgb(palette.text_muted))
                                .child(s.artist.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(rgb(palette.text_muted))
                                .child(clock(s.duration)),
                        ),
                );
            }
        } else {
            list_header = phrase("最近添加", "Recently added").into();
            let n = (((h - 232.0) / 30.0).floor() as usize).clamp(1, 10);
            for i in 0..self.tracks.len().min(n) {
                let t = &self.tracks[i];
                rows = rows.child(
                    div()
                        .id(ElementId::Name(format!("hub:recent:{i}:{}", t.title).into()))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .h(px(28.0))
                        .px(px(6.0))
                        .rounded(px(RadiusScale::CONTROL))
                        .role(gpui::Role::Button)
                        .aria_label(crate::ui_format!("播放 {}", "Play {}", t.title))
                        .aria_description(t.artist.clone())
                        .tab_index(0).cursor_pointer()
                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                        .feedback_radius(palette.accent, false, self.reduced, RadiusScale::CONTROL)
                        .on_click(cx.listener(move |this, _, _, cx| this.play_index(i, cx)))
                        .child(
                            div()
                                .w(px(18.0))
                                .flex_none()
                                .text_size(px(10.0))
                                .text_color(rgb(palette.text_muted))
                                .child(format!("{:02}", i + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(rgb(palette.text))
                                .child(t.title.clone()),
                        )
                        .child(
                            div()
                                .max_w(px((inner_w * 0.36).max(60.0)))
                                .truncate()
                                .text_size(px(10.5))
                                .text_color(rgb(palette.text_muted))
                                .child(format!("{} · {}", t.artist, t.album)),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(rgb(palette.text_muted))
                                .child(clock(t.duration)),
                        ),
                );
            }
        }

        let account_label = if let Some(home) = &self.online_home {
            if home.nickname.is_empty() {
                crate::ui_format!("{} · 已登录", "{} · Signed in",self.sources.name())
            } else {
                format!("{} · {}",self.sources.name(), home.nickname)
            }
        } else if self.login_confirmed {
            crate::ui_format!("{} · 已登录", "{} · Signed in",self.sources.name())
        } else {
            crate::ui_format!("{} · 未登录", "{} · Signed out",self.sources.name())
        };
        let account_action = if self.sources.active().is_empty(){phrase("添加音源", "Add source")}else if self.login_confirmed {
            phrase("账号", "Account")
        } else {
            phrase("扫码登录", "Scan to sign in")
        };
        let login = ReliefMotion::default();
        let login_content = div()
            .w_full().min_w_0().flex().items_center().gap(px(8.))
            .child(div().w(px(20.)).flex_none().text_center().text_size(px(10.))
                .child(login.lettering(phrase("云", "ID"), palette.text, palette)))
            .child(div().flex_1().min_w_0().text_size(px(12.))
                .child(login.lettering(account_label.clone(), palette.text, palette)))
            .child(div().flex_none().flex().items_center().gap(px(5.)).text_size(px(11.))
                .child(login.lettering(account_action, palette.text_muted, palette))
                .child(Icon::builtin(IconKind::ChevronRight, 11., palette.text_muted)
                    .relief(login.clone(), palette).into_element()));
        let footer = if let Some(home) = &online {
            crate::ui_format!(
                "{} 首每日推荐 · {} 个歌单 · {}", "{} daily picks · {} playlists · {}",
                home.daily.len(),
                home.lists.len(),
                self.online_status
            )
        } else {
            crate::ui_format!(
                "本机曲库 {} · 最高 {} kHz / {} bit", "Local · {} · Up to {} kHz / {} bit",
                crate::i18n::tracks(self.tracks.len()),
                rate_khz(highest_spec(&self.tracks).0),
                highest_spec(&self.tracks).1
            )
        };

        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .child(header)
            .child(wall)
            .child(div().h(px(1.0)).w_full().bg(rgba(0x1a1d220f)))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(palette.text))
                    .child(list_header),
            )
            .child(rows)
            .child(div().flex_1())
            .child(
                div()
                    .id(ElementId::Name("hub:home:login".into()))
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .role(gpui::Role::Button)
                    .aria_label(account_action)
                    .aria_description(account_label)
                    .tab_index(0).cursor_pointer()
                    .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                    .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, login.clone())
                    .on_click(cx.listener(|this, _, _, cx| this.open_login(cx)))
                    .child(login.wrap(login_content)),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(10.0))
                    .text_color(rgb(palette.text_muted))
                    .child(footer),
            )
            .into_any_element()
    }

    fn render_lib_room(&mut self, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let _ = h;
        let palette = self.palette();
        let active = match self.hub_lib_kind {
            LibKind::Songs => 0,
            LibKind::Albums => 1,
            LibKind::Artists => 2,
        };
        let pill_focus = self.focus.get("hub.lib.pills", cx);
        let pills = Tabs::<Self>::new(
            ElementId::Name("hub:lib:pills".into()),
            vec![phrase("歌曲", "Songs").into(), phrase("专辑", "Albums").into(), phrase("歌手", "Artists").into()],
            active,
            &pill_focus,
            |this, index, _, cx| {
                this.switch_lib_kind([LibKind::Songs, LibKind::Albums, LibKind::Artists][index], cx);
            },
        )
        .variant(TabsVariant::Segmented).reduced_motion(self.reduced)
        .into_element(palette, self.metrics(), cx);

        let (_, tw, th) = self.lib_metrics(w, h);
        let count = self.lib_count();
        let albums = self.album_shelf.clone();
        let artists = self.artist_shelf.clone();

        let room = div().relative().w_full().h_full();
        let mut grid = room.child(
            div()
                .absolute()
                .left(px(GRID_PAD))
                .top(px(PILLS_TOP))
                .child(pills),
        );
        for i in 0..count.min(MAX_SLOTS) {
            let sx = self.hub_slots[i][0].value();
            let sy = self.hub_slots[i][1].value();
            let so = self.hub_slots[i][2].value().clamp(0.0, 1.0);
            if so < 0.02 {
                continue;
            }
            let (title, sub, cover, source) = match self.hub_lib_kind {
                LibKind::Songs => {
                    let t = &self.tracks[i];
                    (
                        t.title.clone(),
                        format!("{} · {}", t.artist, clock(t.duration)),
                        self.cover_of(i),
                        Some(i),
                    )
                }
                LibKind::Albums => {
                    let a = &albums[i];
                    (
                        a.title.clone(),
                        format!("{} · {}", a.artist, crate::i18n::tracks(a.indices.len())),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        a.indices.first().copied(),
                    )
                }
                LibKind::Artists => {
                    let a = &artists[i];
                    (
                        a.name.clone(),
                        format!("{} · {}", crate::i18n::units(a.albums.len(), "专辑", "album"), crate::i18n::tracks(a.indices.len())),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        a.indices.first().copied(),
                    )
                }
            };
            let cover_w = (tw - 16.0).min(th - 52.0).clamp(56.0, 130.0);
            let img = self.shelf_sleeve(cover, source, cover_w);
            let kind = self.hub_lib_kind;
            let mut tile = div()
                .id(ElementId::Name(format!("hub:tile:{kind:?}:{i}:{title}").into()))
                .absolute()
                .left(px(GRID_PAD + sx))
                .top(px(GRID_TOP + sy))
                .w(px(tw))
                .h(px(th))
                .rounded(px(RadiusScale::TILE))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .opacity(so)
                .role(gpui::Role::Button)
                .aria_label(title.clone())
                .aria_description(sub.clone())
                .tab_index(0).cursor_pointer()
                .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                .feedback_radius(palette.accent, false, self.reduced, RadiusScale::TILE)
                .on_click(cx.listener(move |this, _, _, cx| match kind {
                    LibKind::Songs => this.play_index(i, cx),
                    _ => this.open_entity(kind, i, cx),
                }))
                .child(img)
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(rgb(palette.text))
                        .child(title),
                );
            if th >= 92.0 {
                tile = tile.child(
                    div()
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(rgba(0x303b4073))
                        .child(sub),
                );
            }
            grid = grid.child(tile);
        }

        grid.into_any_element()
    }

    /// Static, id-free replay of the library grid for the parent space behind
    /// a nested detail. Looks identical to the live grid but carries no input.
    fn render_library_preview(&mut self, w: f32, h: f32) -> AnyElement {
        let palette = self.palette();
        let active = match self.hub_lib_kind {
            LibKind::Songs => 0,
            LibKind::Albums => 1,
            LibKind::Artists => 2,
        };
        let labels = [phrase("歌曲", "Songs"), phrase("专辑", "Albums"), phrase("歌手", "Artists")];
        let mut root = div().relative().w_full().h_full();

        let mut pills = div().relative().h(px(34.0));
        for i in 0..3 {
            let (x, pw) = self
                .hub_lib_morph
                .element(i as u64)
                .map(|el| (el.rect().x, el.rect().w))
                .unwrap_or((i as f32 * (PILL_MIN + PILL_GAP), PILL_MIN));
            pills = pills.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(0.0))
                    .w(px(pw))
                    .h(px(34.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .bg(if i == active {
                        rgba(0x1a1d2212)
                    } else {
                        rgba(0x00000000)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .text_color(if i == active {
                        rgb(palette.text)
                    } else {
                        rgb(palette.text_muted)
                    })
                    .child(labels[i]),
            );
        }
        root = root.child(
            div()
                .absolute()
                .left(px(GRID_PAD))
                .top(px(PILLS_TOP))
                .child(pills),
        );

        let (_, tw, th) = self.lib_metrics(w, h);
        let count = self.lib_count();
        let albums = self.album_shelf.clone();
        let artists = self.artist_shelf.clone();
        for i in 0..count.min(MAX_SLOTS) {
            let sx = self.hub_slots[i][0].value();
            let sy = self.hub_slots[i][1].value();
            let so = self.hub_slots[i][2].value().clamp(0.0, 1.0);
            if so < 0.02 {
                continue;
            }
            let (title, sub, cover, source) = match self.hub_lib_kind {
                LibKind::Songs => {
                    let t = &self.tracks[i];
                    (
                        t.title.clone(),
                        format!("{} · {}", t.artist, clock(t.duration)),
                        self.cover_of(i),
                        Some(i),
                    )
                }
                LibKind::Albums => {
                    let a = &albums[i];
                    (
                        a.title.clone(),
                        format!("{} · {}", a.artist, crate::i18n::tracks(a.indices.len())),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        a.indices.first().copied(),
                    )
                }
                LibKind::Artists => {
                    let a = &artists[i];
                    (
                        a.name.clone(),
                        format!("{} · {}", crate::i18n::units(a.albums.len(), "专辑", "album"), crate::i18n::tracks(a.indices.len())),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        a.indices.first().copied(),
                    )
                }
            };
            let cover_w = (tw - 16.0).min(th - 52.0).clamp(56.0, 130.0);
            let img = self.shelf_sleeve(cover, source, cover_w);
            let mut tile = div()
                .absolute()
                .left(px(GRID_PAD + sx))
                .top(px(GRID_TOP + sy))
                .w(px(tw))
                .h(px(th))
                .rounded(px(RadiusScale::TILE))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .opacity(so)
                .child(img)
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(rgb(palette.text))
                        .child(title),
                );
            if th >= 92.0 {
                tile = tile.child(
                    div()
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(rgba(0x303b4073))
                        .child(sub),
                );
            }
            root = root.child(tile);
        }
        root.into_any_element()
    }

    fn render_entity_room(
        &mut self,
        kind: LibKind,
        idx: usize,
        w: f32,
        h: f32,
        prog: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let indices: Vec<usize> = match kind {
            LibKind::Albums => self.album_shelf
                .get(idx)
                .map(|a| a.indices.clone())
                .unwrap_or_default(),
            LibKind::Artists => self.artist_shelf
                .get(idx)
                .map(|a| a.indices.clone())
                .unwrap_or_default(),
            LibKind::Songs => vec![idx],
        };
        let (kind_title, sub) = match kind {
            LibKind::Albums => self.album_shelf
                .get(idx)
                .map(|a| {
                    (
                        if a.title.trim().is_empty() {
                            phrase("未命名专辑", "Untitled album").to_string()
                        } else {
                            a.title.clone()
                        },
                        a.artist.clone(),
                    )
                })
                .unwrap_or_default(),
            LibKind::Artists => self.artist_shelf
                .get(idx)
                .map(|a| (a.name.clone(), crate::ui_format!("{} 张专辑", "{} albums", a.albums.len())))
                .unwrap_or_default(),
            LibKind::Songs => {
                let t = self.tracks.get(idx);
                (
                    t.map(|t| t.title.clone()).unwrap_or_default(),
                    t.map(|t| t.artist.clone()).unwrap_or_default(),
                )
            }
        };
        let cover = indices.first().and_then(|&i| self.cover_of(i));

        let smooth = prog * prog * (3.0 - 2.0 * prog);
        let cover_base = (h * 0.60).min(w * 0.30).clamp(120.0, 300.0);
        let cover_size = cover_base * (0.30 + 0.70 * smooth);
        let content_op = ((prog - 0.30) / 0.70).clamp(0.0, 1.0);

        let cover_el = self.shelf_sleeve(cover, indices.first().copied(), cover_size);

        let playall_focus = self.focus.get("hub.entity.playall", cx);
        let first_track = indices.first().copied();
        let play_all = Button::new(ElementId::Name("hub:entity:playall".into()), phrase("播放全部", "Play all"))
            .variant(ButtonVariant::Primary)
            .focus(&playall_focus)
            .disabled(first_track.is_none() || content_op <= 0.05)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(first) = first_track {
                    this.play_index(first, cx);
                }
            }))
            .into_animated_element(palette, metrics, self.reduced);

        let mut rows = div().flex().flex_col().gap(px(1.0));
        for (n, &ti) in indices.iter().enumerate() {
            let t = &self.tracks[ti];
            rows = rows.child(
                div()
                    .id(ElementId::Name(format!("hub:entity:row:{ti}:{n}").into()))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(38.0))
                    .px(px(6.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .when(content_op > 0.05, |row| row
                        .role(gpui::Role::Button)
                        .aria_label(crate::ui_format!("播放 {}", "Play {}", t.title))
                        .aria_description(t.artist.clone())
                        .tab_index(0).cursor_pointer()
                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                        .feedback_radius(palette.accent, false, self.reduced, RadiusScale::CONTROL))
                    .on_click(cx.listener(move |this, _, _, cx| this.play_index(ti, cx)))
                    .child(
                        div()
                            .w(px(22.0))
                            .flex_none()
                            .text_size(px(10.5))
                            .text_color(rgba(0x303b4066))
                            .child(format!("{:02}", n + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(13.0))
                            .text_color(rgb(palette.text))
                            .child(t.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgba(0x303b4080))
                            .child(clock(t.duration)),
                    ),
            );
        }

        div()
            .w_full()
            .h_full()
            .flex()
            .flex_row()
            .gap(px(28.0))
            .p(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .w(px(cover_base + 8.0))
                    .flex_none()
                    .child(cover_el)
                    .child(
                        div()
                            .opacity(content_op)
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.0))
                                    .text_color(rgb(palette.text))
                                    .child(kind_title),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgba(0x303b4080))
                                    .child(sub),
                            )
                            .child(play_all),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .flex_1()
                    .opacity(content_op)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(0x303b4080))
                            .child(crate::ui_format!("曲目 · {} 首", "Tracks · {}", indices.len())),
                    )
                    .child(rows),
            )
            .into_any_element()
    }

    fn empty_lyrics(&self, palette: ControlPalette, cx: &mut Context<Self>) -> AnyElement {
        let sources = &self.lyric_sources;
        let (message, detail, action) = if self.lyrics_pending || self.pending_online.is_some() {
            (phrase("正在获取歌词…", "Loading lyrics…"), None, None)
        } else if self.current_track().is_none() && self.now_online.is_none() {
            let search = Button::new("hub:lyrics:search".into(), phrase("搜索歌曲", "Search songs"))
                .leading_icon(IconSource::builtin(IconKind::Search), 14.)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_search(cx);
                }));
            (phrase("选一首歌，查看同步歌词", "Pick a song to see synced lyrics"), None, Some(search))
        } else {
            let import = (sources.ready && sources.key.is_some()).then(|| {
                Button::new("hub:lyrics:pick".into(), phrase("导入歌词", "Import lyrics"))
                    .leading_icon(IconSource::builtin(IconKind::Folder), 14.)
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.pick_lyric_file(window, cx);
                    }))
            });
            (phrase("这首歌暂无歌词", "No lyrics for this track"), sources.status.clone(), import)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .text_center()
            .child(div().text_size(px(15.)).text_color(rgb(palette.text)).child(message))
            .when_some(detail, |col, text| {
                col.child(div().text_size(px(12.)).text_color(rgb(palette.text_muted)).child(text))
            })
            .when_some(action, |col, button| {
                col.child(button.variant(ButtonVariant::Recessed).into_animated_element(palette, self.metrics(), self.reduced))
            })
            .into_any_element()
    }

    fn render_play_room(
        &mut self,
        w: f32,
        h: f32,
        page: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.surface_palette(SurfaceTarget::Playback);
        let type_w = w;
        let audio_format = self.snapshot_matches_track(&self.snap).then(|| {
            format!("{}  ·  {}", self.snap.spec.codec, source_resolution(&self.snap.spec))
        });
        let output_status = if self.snap.output_reconnecting {
            Some(phrase("正在重新连接音频输出…", "Reconnecting audio output…").to_owned())
        } else {
            self.snap
                .output_error
                .as_ref()
                .map(|error| crate::ui_format!("音频输出中断 · {}", "Audio interrupted · {}", signal::device_issue(error)))
        };
        let (track_title, artist) = if let Some(pending) = &self.pending_online {
            let status = if self.now_online.is_some() { phrase("正在缓冲音频", "Buffering audio") } else { phrase("正在获取音频", "Loading audio") };
            (pending.title.clone(), format!("{} · {status}", pending.artist))
        } else if let Some(now) = &self.now_online {
            let artist = if self.online_buffering {
                crate::ui_format!("{} · 正在缓冲音频", "{} · Buffering audio", now.artist)
            } else if self.now_quality.is_empty() {
                now.artist.clone()
            } else {
                format!("{} · {} · {}", now.artist, now.provider.as_deref().map(crate::catalog::short).unwrap_or(phrase("在线", "Online")), self.now_quality)
            };
            (now.title.clone(), artist)
        } else if let Some(song) = self.online_queue.get(self.online_queue_pos) {
            (song.title.clone(), song.artist.clone())
        } else {
            (
                self.current_track()
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| phrase("未选择曲目", "No track selected").into()),
                self.current_track()
                    .map(|t| match (t.artist.trim(), t.album.trim()) {
                        ("", album) => album.to_owned(),
                        (artist, "") => artist.to_owned(),
                        (artist, album) => format!("{artist} · {album}"),
                    })
                    .unwrap_or_else(|| phrase("从曲库选一首开始", "Pick a song from your library").into()),
            )
        };
        let controls_reveal = smooth_progress(page, 0.35, 1.0);
        let horizontal_pad = (w * 0.036).clamp(12.0, 28.0);
        let vertical_pad = (h * 0.026).clamp(10.0, 20.0);
        let stage_w = (w - 2.0 * horizontal_pad).max(1.0);
        let stage_h = (h - 2.0 * vertical_pad).max(1.0);
        let transport_width = lerp(0.93, 0.76, smooth_progress(stage_w, 530.0, 950.0));
        let bar_w = (w * lerp(0.90, transport_width, page)).min(850.0).min(stage_w);
        let presentation = self.lyrics_mix.value() * controls_reveal;
        // The cover reaches its column before lyrics start painting. At narrow
        // widths that column disappears and the lyrics use the entire stage.
        let migration = smooth_progress(presentation, 0.0, 0.56);
        let lyric_opacity = smooth_progress(presentation, 0.56, 1.0);
        let inset = (stage_w * 0.046).clamp(12.0, 66.0);
        let column_presence = smooth_progress(stage_w, 620.0, 900.0);
        let gutter = (stage_w * 0.046).clamp(20.0, 64.0) * column_presence;
        let hero_width = bar_w.min(560.0);
        let hide_side_cover = self.lyric_style.hides_card_cover(self.reduced)
            || (self.current_track().is_none() && self.now_online.is_none() && self.pending_online.is_none());
        let lyric_artwork_width = if hide_side_cover {
            0.0
        } else {
            (stage_w * 0.29).min(360.0) * column_presence
        };
        let cover_opacity = if hide_side_cover {
            (1.0 - migration).clamp(0.0, 1.0)
        } else {
            lerp(1.0, smooth_progress(lyric_artwork_width, 105.0, 165.0), migration)
        };
        let cover_left = lerp((stage_w - hero_width) * 0.5, inset, migration);
        let cover_width = lerp(hero_width, lyric_artwork_width, migration).max(1.0);
        let lyrics_left = if hide_side_cover { inset } else { inset + lyric_artwork_width + gutter };
        let lyrics_width = (stage_w - lyrics_left - inset).max(1.0);
        // Keep long translated lines below the buttons, even in a short window.
        let lyric_top = (52.0 - vertical_pad).max(0.0);
        let lyrics_height = (stage_h - lyric_top).max(1.0);
        let format_reveal = controls_reveal * smooth_progress(stage_h, 122.0, 194.0)
            * smooth_progress(cover_width, 165.0, 208.0);
        let title_size = lerp((type_w * 0.050).clamp(12.0, 34.0), 24.0, migration)
            .min((stage_h * 0.105).clamp(15.0, 34.0));
        let artwork_gap = (stage_h * 0.043).clamp(7.0, 17.0);
        let overview_lyric_opacity = 1.0 - smooth_progress(page, 0.15, 0.42);
        let overview_lyric = self.lyric.as_ref()
            .filter(|_| overview_lyric_opacity > 0.02)
            .and_then(|loaded| {
                let index = loaded.lyrics.active(self.lyric_time()).unwrap_or(0);
                loaded.lyrics.lines.get(index)
            })
            .map(|line| {
                let translation = line.translation.as_ref()
                    .filter(|s| self.show_translation && !s.trim().is_empty()).cloned();
                (line.text.clone(), translation)
            });
        // Reserve a full hit target around the preview. Shrink its layout box
        // along with its opacity so the cover never jumps at the crossover.
        let preview_height = overview_lyric.as_ref().map_or(0.0, |(_, trans)| {
            if trans.is_some() { 50.0 } else { 34.0 }
        }) * overview_lyric_opacity;
        let metadata_height = title_size * 1.24
            + if artist.is_empty() { 0.0 } else { 22.0 }
            + if preview_height > 0.0 { preview_height + 4.0 } else { 0.0 }
            + if audio_format.is_some() { 30.0 * format_reveal } else { 0.0 };
        let available_for_cover = (stage_h - metadata_height - artwork_gap).max(16.0);
        // Leave a clear lane for the two top corners while the card is on
        // the desk. The buttons fade as the page grows.
        let hero_cover = (h * lerp(0.60, 0.52, page))
            .min(hero_width * 0.79)
            .min((w - 148.0 * (1.0 - smooth_progress(page, 0.02, 0.22))).max(64.0))
            .min(available_for_cover)
            .clamp(16.0, 440.0);
        let lyric_cover = (lyric_artwork_width * 0.83).min(available_for_cover).min(310.0);
        let cover_size = lerp(hero_cover, lyric_cover, migration).min(cover_width).max(1.0);

        let pal = self.displayed_art_light();
        let breath = self.play_breath.value().clamp(0.0, 1.0);
        let pulse = if self.reduced { 0.0 } else { self.audio_energy.0 * 0.008 * breath };
        let visual_scale = lerp(0.935, 1.0, breath) * (1.0 + pulse);
        let display_cover = (cover_size * visual_scale).max(1.0);
        let glow_alpha = lerp(0.14, 0.26, breath * controls_reveal).clamp(0.10, 0.28);
        let glow_blur = lerp(18.0, 32.0, breath);
        let glow_shadow = vec![
            BoxShadow::new(px(0.0), px(3.0), rgba(0x00000024).into()).blur_radius(px(10.0)),
            BoxShadow::new(px(0.0), px(lerp(8.0, 14.0, breath)), rgb(pal[0]).opacity(glow_alpha).into())
                .blur_radius(px(glow_blur)),
        ];
        let img = if let Some(transfer) = self.shared_album_art() {
            transfer.player_slot(cover_size, display_cover)
        } else {
            self.moving_artwork(cover_size, display_cover, glow_shadow)
        };

        let rain_mode = matches!(
            self.stage_backdrop_mode,
            crate::lyric_backdrop::StageBackdropMode::NebbiaCover
                | crate::lyric_backdrop::StageBackdropMode::NebbiaNight
        );
        let mut lyric_palette = self.stage_backdrop_mode.lyric_palette(palette);
        if self.lyric_style.is_kinetic() {
            lyric_palette.accent = self.displayed_art_light()[2];
        } else if lyric_opacity > 0.0 {
            lyric_palette.accent = crate::lyric_backdrop::lyric_accent(
                self.displayed_art_light()[2],
                !rain_mode && self.theme_light,
            );
        }
        let seek_lyric = cx.weak_entity();
        let instrumental = self.instrumental_active();
        let full_lyric = instrumental || (self.lyric_style.directed()
            && self.lyric.as_ref().is_some_and(|l| !l.lyrics.lines.is_empty()));
        let mut lyrics = (lyric_opacity > 0.0).then(|| match self.lyric.as_ref().filter(|s| !s.lyrics.lines.is_empty()) {
            Some(stage) => stage.render(
                window,
                lyric_palette,
                if full_lyric { w } else { lyrics_width },
                if full_lyric { h } else { lyrics_height },
                self.lyric_time(),
                crate::lyrics_page::LyricDisplay {
                    visual: self.track_visual.active(),
                    safe_edges: (52., vertical_pad),
                    corner_radius: canvas_card_radius(w, h),
                    song_id: self.stage_song_id(),
                    album: self.stage_backdrop.album_colors(self.lyric_style),
                    font: self.lyric_fonts.get(self.lyric_style),
                    mad_element: self.mad_element(),
                    ink: self.stage_backdrop.ink_coverage(stage, self.lyric_time(), rain_mode),
                    style: if self.lyric_style == crate::lyrics_page::LyricStyle::Nebbia && self.reduced {
                        crate::lyrics_page::LyricStyle::Still
                    } else {
                        self.lyric_style
                    },
                    translation: self.show_translation,
                    romanization: self.show_romanization,
                    word_reveal: self.word_reveal,
                    reduced: self.reduced,
                    browse_line: self.lyric_browse.map(|(line, _)| line),
                    scroll_pos: Some(self.lyric_scroll_spring.value()),
                    audio_energy: self.audio_energy,
                },
                move |time, _, cx| { let _ = seek_lyric.update(cx, |this, cx| this.commit_lyric_seek(time, cx)); },
            ),
            None if instrumental => div().relative().size_full().overflow_hidden()
                .child(self.instrumental_stage(w, h, canvas_card_radius(w, h)))
                .child(div().absolute().left_0().right_0().bottom(px(12.)).h(px(96.))
                    .child(self.empty_lyrics(lyric_palette, cx)))
                .into_any_element(),
            None => self.empty_lyrics(lyric_palette, cx),
        });

        let mut root = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .flex()
            .flex_col()
            .items_center()
            .px(px(horizontal_pad))
            .py(px(vertical_pad));

        let cover_layer = div()
            .absolute()
            .left(px(cover_left)).top_0().bottom_0()
            .w(px(cover_width))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .gap(px((h * 0.02).clamp(8.0, 14.0)))
            .opacity(cover_opacity)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(artwork_gap))
                    .child(img)
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .text_center()
                            .child(self.play_motion.label(
                                div()
                                    .w_full()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(title_size))
                                    .line_height(px(title_size * 1.24))
                                    .text_color(rgb(palette.text))
                                    .truncate()
                                    .child(track_title), false,
                            ))
                            .when(!artist.is_empty(), |meta| meta.child(self.play_motion.label(
                                div()
                                    .w_full()
                                    .text_size(px((type_w * 0.024).clamp(11.0, 15.0)))
                                    .line_height(px(18.0))
                                    .text_color(rgb(palette.text_muted))
                                    .truncate()
                                    .child(artist), true,
                            )))
                            .when_some(overview_lyric, |meta, (line_text, trans)| {
                                let motion = ReliefMotion::default();
                                // Each line keeps its own truncation and alignment.
                                let caption = div().w_full().flex_none().flex().flex_col()
                                    .items_center().gap(px(2.))
                                    .child(div().w_full().flex_none()
                                        .text_size(px((type_w * 0.026).clamp(12.0, 15.5)))
                                        .line_height(px(20.)).font_weight(FontWeight::MEDIUM)
                                        .opacity(0.88)
                                        .child(motion.lettering(line_text, palette.text, palette)))
                                    .when_some(trans, |col, tr| col.child(
                                        div().w_full().flex_none().text_size(px(11.)).line_height(px(15.))
                                            .opacity(0.82).child(motion.lettering(tr, palette.text_muted, palette))
                                    ));
                                meta.child(
                                    div()
                                        .id("hub:player:lyric-preview")
                                        .relative()
                                        .role(gpui::Role::Button)
                                        .aria_label(phrase("打开歌词页", "Show lyrics"))
                                        .aria_keyshortcuts("L")
                                        .tab_index(0)
                                        .cursor_pointer()
                                        .rounded(px(RadiusScale::CONTROL))
                                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                                        .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, motion.clone())
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.hub_focus.focus(window, cx);
                                            this.show_player_face(true, cx);
                                        }))
                                        .w_full()
                                        .h(px(preview_height))
                                        .overflow_hidden()
                                        .justify_center()
                                        .px(px(10.0))
                                        .opacity(overview_lyric_opacity)
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .child(motion.wrap(caption)),
                                )
                            })
                            .when_some(self.online_play_error.clone().or(output_status), |meta, error| {
                                meta.child(div().text_size(px(12.0)).text_color(rgb(palette.error)).child(error))
                            })
                            .when_some(audio_format.filter(|_| format_reveal > 0.01), |meta, spec| {
                                let signal_color = if !self.snap.output_open {
                                    palette.text_muted
                                } else if self.snap.bit_perfect || self.snap.dsd_dop {
                                    0x9c6ade
                                } else if !self.snap.resampled && self.snap.exact_pcm {
                                    0x2fb36d
                                } else {
                                    0xe59f24
                                };
                                let mut badge_txt = spec;
                                if self.snap.dsd_dop && self.snap.output_open {
                                    badge_txt.push_str(" · DoP");
                                } else if self.snap.dsp_active {
                                    badge_txt.push_str(" · DSP");
                                } else if self.snap.bit_perfect {
                                    badge_txt.push_str(phrase(" · 符合直通条件", " · Bit-perfect eligible"));
                                }
                                let badge_focus = self.focus.get("hub.play.signal", cx);
                                let motion = ReliefMotion::default();
                                let signal = div().flex().min_w_0().items_center().gap(px(5.))
                                    .child(Icon::builtin(IconKind::WaveScan, 13., signal_color)
                                        .relief(motion.clone(), palette).into_element())
                                    .child(div().min_w_0().font_family("Consolas").text_size(px(11.))
                                        .child(motion.lettering(badge_txt.clone(), palette.text_muted, palette)));
                                meta.child(
                                    div()
                                        .h(px(26.0 * format_reveal))
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(format_reveal)
                                        .child(
                                            div()
                                                .id("hub:play:signal-badge")
                                                .relative()
                                                .max_w_full()
                                                .role(gpui::Role::Button)
                                                .aria_label(phrase("信号链路与输出详情", "Signal path and output"))
                                                .tab_index(0)
                                                .track_focus(&badge_focus.tab_stop(true))
                                                .aria_description(badge_txt)
                                                .cursor_pointer()
                                                .px(px(9.0))
                                                .py(px(3.0))
                                                .rounded(px(8.))
                                                .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                                                .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, motion.clone())
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    let trigger = this.focus.get("hub.play.signal", cx);
                                                    this.dialog_focus_pending = true;
                                                    this.overlay.update(cx, |o, cx| o.open(&trigger, cx));
                                                    cx.notify();
                                                }))
                                                .flex()
                                                .items_center()
                                                .child(motion.wrap(signal)),
                                        ),
                                )
                            }),
                    ),
            );

        if full_lyric && let Some(scene) = lyrics.take() {
            root = root.child(div().absolute().inset_0().opacity(lyric_opacity).child(scene));
        }
        root = root.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .w_full()
                .when(cover_opacity > 0.0, |stage| stage.child(cover_layer))
                .when_some(lyrics, |stage, lyrics| stage.child(
                    div().absolute().top(px(lyric_top)).bottom_0().left(px(lyrics_left))
                        .w(px(lyrics_width)).opacity(lyric_opacity).id("hub:lyric-scroll")
                        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                            if event.modifiers.control {
                                return;
                            }
                            cx.stop_propagation();
                            if !this.lyric_style.is_scrolling() {
                                return;
                            }
                            let Some(stage) = &this.lyric else { return; };
                            if stage.lyrics.lines.is_empty() {
                                return;
                            }
                            let delta = match event.delta {
                                ScrollDelta::Lines(point) => point.y,
                                ScrollDelta::Pixels(point) => f32::from(point.y) / 58.0,
                            };
                            let active = stage.lyrics.active(this.lyric_time()).unwrap_or(0) as f32;
                            let position = this.lyric_browse.map_or(active, |(position, _)| position);
                            this.lyric_browse = Some(((position - delta).clamp(0.0, (stage.lyrics.lines.len() - 1) as f32),
                                std::time::Instant::now()));
                            cx.notify();
                        })).child(lyrics),
                )),
        );

        let tools = smooth_progress(page, 0.68, 0.97);
        if tools > 0.0 {
            let back = Button::new("hub:player:back".into(), phrase("返回", "Back"))
                .with_icon(IconSource::builtin(IconKind::ChevronLeft), 16.)
                .square(true)
                .variant(ButtonVariant::Recessed)
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.hub_focus.focus(window, cx);
                    this.navigate_back(cx);
                }))
                .into_animated_element(if self.lyrics_view { lyric_palette } else { palette }, self.metrics(), self.reduced)
                .aria_keyshortcuts("Escape");
            root = root.child(div().absolute().top(px(10.)).left(px(10.)).opacity(tools).child(back));
            root = root.child(div().absolute().top(px(10.0)).right(px(10.0))
                .opacity(tools).flex().items_center().gap(px(6.0))
                .child(self.editor_shortcut(false, "player:clips", w<810., if self.lyrics_view { lyric_palette } else { palette },cx))
                .when(self.lyrics_view, |tools| {
                    tools.child(self.editor_shortcut(true,"player:studio",w<810.,lyric_palette,cx))
                        .child(self.scene_button("hub:player:scenes", w < 730., cx))
                })
                .child(self.player_face_button(true, false, cx))
                .child(self.immersive_entry_button("play.stage.immersive", cx)));
        }
        root.into_any_element()
    }

    pub(crate) fn render_lyric_source_controls(
        &mut self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sources = &self.lyric_sources;
        let preferences = &sources.preferences;
        let source = preferences.source();
        let offset = source.offset_ms;
        let source_label: String = if !sources.ready {
            phrase("正在读取歌词设置…", "Loading lyric settings…").into()
        } else {
            preferences.selected().map_or_else(|| phrase("自动匹配", "Auto-match").into(), |saved| saved.label.clone())
        };
        let timing: String = match offset.cmp(&0) {
            std::cmp::Ordering::Less => crate::ui_format!("歌词提前 {} ms", "Lyrics {} ms early", -offset),
            std::cmp::Ordering::Equal => phrase("歌词偏移 0 ms", "Lyric offset 0 ms").into(),
            std::cmp::Ordering::Greater => crate::ui_format!("歌词延后 {offset} ms", "Lyrics {offset} ms late"),
        };
        let caption = |text: String| {
            div().min_w_0().truncate().text_size(px(12.0)).text_color(rgb(palette.text_muted)).child(text)
        };
        let mut button = |id: &'static str, label: &'static str, active: bool, enabled: bool| {
            let focus = self.focus.get(id, cx);
            Button::new(id.into(), label)
                .variant(if active { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                .disabled(!enabled)
                .focus(&focus)
        };
        let versions = button("hub:lyrics:versions", phrase("版本", "Versions"), sources.menu_open, sources.ready)
            .trailing_icon(IconSource::builtin(if sources.menu_open { IconKind::ChevronUp } else { IconKind::ChevronDown }))
            .selected(sources.menu_open)
            .variant(if sources.menu_open { ButtonVariant::Tinted } else { ButtonVariant::Ghost });
        let import = button("hub:lyrics:import", phrase("导入", "Import"), false, sources.ready)
            .leading_icon(IconSource::builtin(IconKind::Folder), 13.)
            .variant(ButtonVariant::Ghost);
        let search = button(
            "hub:lyrics:search",
            if sources.searching { phrase("正在搜索…", "Searching…") } else { phrase("搜索在线版本", "Search online") },
            false, sources.ready && !sources.searching,
        );
        let earlier = button("hub:lyrics:earlier", "−", false, sources.ready && offset > -OFFSET_LIMIT_MS);
        let later = button("hub:lyrics:later", "+", false, sources.ready && offset < OFFSET_LIMIT_MS);
        let reset = button("hub:lyrics:reset", phrase("重置歌词偏移", "Reset lyric offset"), false, sources.ready && offset != 0)
            .with_icon(IconSource::builtin(IconKind::Refresh), 13.);
        let choices = if sources.menu_open {
            [
                ("hub:lyrics:auto", phrase("自动匹配", "Auto-match"), LyricSourceChoice::Automatic, true),
                ("hub:lyrics:imported", phrase("已导入", "Imported"), LyricSourceChoice::Imported, source.imported.is_some()),
                ("hub:lyrics:online", phrase("已选在线", "Online"), LyricSourceChoice::Online, source.online.is_some()),
            ].into_iter().filter_map(|(id, label, choice, available)| {
                available.then(|| (button(id, label, false, true)
                    .selected(choice == source.choice && !preferences.workshop_active()), choice))
            }).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let studio_edit = (sources.menu_open && preferences.workshop_copy().is_some()).then(||
            button("hub:lyrics:studio-copy", phrase("工作室校准版", "Studio edit"), false, true)
                .selected(preferences.workshop_active()));
        let apply = sources.preview.as_ref().filter(|_| sources.menu_open)
            .map(|_| button("hub:lyrics:apply", phrase("使用此版本", "Use this version"), true, true));
        let row = || div().w_full().min_w_0().flex().items_center().gap(px(8.));
        // Shared column width keeps the version controls aligned with the offset stepper.
        // Reserve space for the longest Japanese and German action labels.
        let button_group = || div().w(px(179.)).flex_none().flex().items_center().gap(px(2.))
            .relative().p(px(2.));
        let divider = || div().w(px(1.)).flex_none().h(px(13.)).bg(rgb(palette.text).opacity(0.12));
        let compact = |b: Button| {
            b.into_animated_element(palette, metrics, self.reduced)
                .flex_none().h(px(27.)).px(px(9.)).py_0().rounded(px(7.)).text_size(px(12.))
        };
        let source_action = |b| compact(b).flex_1().min_w_0().px(px(2.));
        let adjust = |b: Button, delta: Option<i32>, label: &'static str| {
            b.variant(ButtonVariant::Ghost).square(true)
                .on_click(cx.listener(move |this, _, _, cx| this.change_lyric_offset(delta, cx)))
                .into_animated_element(palette, metrics, self.reduced)
                .size(px(27.)).rounded(px(7.)).text_size(px(16.)).aria_label(label)
        };
        let value = if offset == 0 { "0 ms".to_string() } else { format!("{offset:+} ms") };
        let mut controls = div().w_full().min_w_0().flex().flex_col().gap(px(7.))
            .child(row()
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .child(div().truncate().text_size(px(11.5)).line_height(px(15.))
                        .text_color(rgb(palette.text_muted)).child(phrase("歌词来源", "Lyric source")))
                    .child(div().truncate().text_size(px(13.)).line_height(px(18.))
                        .text_color(rgb(palette.text)).font_weight(FontWeight::MEDIUM).child(source_label)))
                .child(button_group()
                    .child(source_action(versions.on_click(cx.listener(|this, _, _, cx| {
                        this.lyric_sources.menu_open = !this.lyric_sources.menu_open;
                        cx.notify();
                    }))).aria_label(if sources.menu_open { phrase("收起版本", "Hide versions") } else { phrase("歌词版本", "Lyric versions") })
                        .aria_expanded(sources.menu_open))
                    .child(divider())
                    .child(source_action(import.on_click(cx.listener(|this, _, window, cx| {
                        this.pick_lyric_file(window, cx);
                    }))).aria_label(phrase("导入歌词…", "Import lyrics…")))))
            .child(row()
                .child(div().flex_1().min_w_0().truncate().text_size(px(12.))
                    .text_color(rgb(palette.text_muted)).child(phrase("歌词偏移", "Lyric offset")))
                .child(button_group().id("hub:lyrics:offset").role(gpui::Role::Group).aria_label(timing)
                    .child(forma_ui::instrument_panel(palette, 9., self.surfaces.get(SurfaceTarget::Settings)))
                    .child(adjust(earlier, Some(-100), phrase("歌词提前 100 ms", "Lyrics 100 ms earlier")))
                    .child(div().flex_1().min_w_0().flex().justify_center().font_family("Consolas")
                        .text_size(px(12.)).text_color(rgb(palette.text)).child(value))
                    .child(adjust(later, Some(100), phrase("歌词延后 100 ms", "Lyrics 100 ms later")))
                    .child(divider())
                    .child(adjust(reset, None, phrase("重置歌词偏移", "Reset lyric offset")))));
        if let Some(status) = &sources.status {
            controls = controls.child(div().text_size(px(12.0))
                .text_color(rgb(palette.text_muted)).child(status.clone()));
        }
        if sources.menu_open {
            controls = controls.child(div().flex().flex_wrap().gap(px(4.0))
                .children(choices.into_iter().map(|(button, choice)| {
                    compact(button.on_click(cx.listener(move |this, _, _, cx| this.use_lyric_source(choice, cx))))
                }))
                .children(studio_edit.map(|b| compact(b.on_click(cx.listener(
                    |this, _, _, cx| this.restore_workshop_version(cx)
                )))))
                .child(compact(search.on_click(cx.listener(|this, _, _, cx| this.search_lyric_versions(cx))))));
            if sources.preview_loading {
                controls = controls.child(caption(phrase("正在读取预览…", "Loading preview…").into()));
            }
            if let (Some(preview), Some(apply)) = (&sources.preview, apply) {
                controls = controls.child(div().flex().flex_col().gap(px(4.0)).p(px(8.0))
                    .rounded(px(RadiusScale::TILE)).bg(color_alpha(palette.text, 0x0c))
                    .child(caption(preview.label.clone()))
                    .children(preview.lyrics.lines.iter().filter(|line| !line.text.trim().is_empty()).take(4)
                        .map(|line| div().line_clamp(2).text_size(px(13.0)).text_color(rgb(palette.text)).child(line.text.clone())))
                    .child(compact(apply.on_click(cx.listener(|this, _, _, cx| this.apply_lyric_preview(cx))))));
            }
            for (index, song) in sources.candidates.iter().enumerate() {
                let id = format!("hub:lyrics:preview:{index}");
                let focus = self.focus.get(&id, cx);
                let mut details = format!("{} · {}",crate::catalog::short(&song.provider),song.artist);
                if !song.album.is_empty() {
                    details.push_str(&format!(" · {}", song.album));
                }
                if song.duration > 0.0 {
                    details.push_str(&format!(" · {}", clock(song.duration)));
                }
                let candidate = song.clone();
                controls = controls.child(div().flex().items_center().justify_between().gap(px(8.0))
                    .child(div().flex_1().min_w_0()
                        .child(div().truncate().text_size(px(13.0)).text_color(rgb(palette.text)).child(song.title.clone()))
                        .child(caption(details)))
                    .child(Button::new(id.into(), phrase("预览", "Preview")).variant(ButtonVariant::Ghost).focus(&focus)
                        .on_click(cx.listener(move |this, _, _, cx| this.preview_lyric_version(candidate.clone(), cx)))
                        .into_animated_element(palette, metrics, self.reduced)));
            }
        }
        controls
    }

    fn render_settings_room(&mut self, w: f32, h: f32, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let width = (w - 24.).max(1.);
        let nav = self.settings_nav(width.min(624.), cx);
        // Two 12 dp insets, a 10 dp gap and the 34 dp navigation row.
        let body = self.render_settings_body(width, h - 68., self.palette(), self.metrics(), _window, cx);
        div().w(px(w)).h(px(h)).p(px(12.)).flex().flex_col().gap(px(10.))
            .child(nav)
            .child(div().flex_1().min_h_0().w_full().child(body))
            .into_any_element()
    }

    /* ══════════ Hi-Fi meters ══════════ */

    pub(crate) fn render_hifi_meters(&self, width: f32) -> AnyElement {
        let palette = self.palette();
        let inner_w = (width - 24.0).max(160.0);
        let spec = Spectrum::new(inner_w, 60.0)
            .colors(
                (palette.accent << 8) | 0xe2,
                (palette.text << 8) | 0xf4,
                (palette.border << 8) | 0x44,
            )
            .data(self.bands.clone(), self.peaks.values().to_vec(), self.snap.playing);

        let track_w = (inner_w - 78.0).max(64.0);
        let material = self.surfaces.get(SurfaceTarget::Settings);
        let bar_row = |ch_label: &'static str, linear: f32, hold: f32| {
            let ratio = meter_ratio(linear);
            let hold_ratio = meter_ratio(hold);
            let db = db_from_linear(linear);
            let fill_color = if db > -3.0 {
                0xe24a4a
            } else if db > -12.0 {
                0xe59f24
            } else {
                0x2fb36d
            };
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .w(px(12.0))
                        .font_family("Consolas")
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text_muted))
                        .child(ch_label),
                )
                .child(
                    div()
                        .relative()
                        .w(px(track_w))
                        .h(px(7.0))
                        .rounded(px(3.5))
                        .overflow_hidden()
                        .child(workspace_bar::meter_channel(palette, material, 3.5))
                        .child(
                            div().absolute().top(px(1.)).bottom(px(1.)).left_0()
                                .w(px(track_w * ratio)).rounded(px(2.5))
                                .bg(workspace_bar::meter_ink(rgb(fill_color))),
                        )
                        .when(hold_ratio > 0.01, |bar| {
                            bar.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(px((track_w * hold_ratio - 1.5).max(0.0)))
                                    .w(px(2.0))
                                    .bg(rgb(palette.text)),
                            )
                        }),
                )
                .child(
                    div()
                        .w(px(54.0))
                        .text_right()
                        .font_family("Consolas")
                        .text_size(px(10.0))
                        .text_color(rgb(palette.text_muted))
                        .child(format!("{db:>5.1} dB")),
                )
        };

        let gonio_size = 74.0;
        let gonio = Goniometer::new(gonio_size)
            .colors((0x2fb36d << 8) | 0xde, (palette.border << 8) | 0x6e)
            .data(self.stereo_tap.clone(), self.snap.playing);
        let corr = self.meter.correlation.clamp(-1.0, 1.0);
        let corr_color = if corr < -0.15 {
            0xe24a4a
        } else if corr < 0.25 {
            0xe59f24
        } else {
            0x2fb36d
        };
        let corr_bar_w = (inner_w - gonio_size - 22.0).max(60.0);
        let half_corr_w = corr_bar_w * 0.5;
        let (fill_left, fill_w) = if corr >= 0.0 {
            (half_corr_w, (half_corr_w * corr).max(if self.snap.playing { 3.0 } else { 0.0 }))
        } else {
            let w = (half_corr_w * (-corr)).max(3.0);
            ((half_corr_w - w).max(0.0), w)
        };

        let lufs_txt = if self.snap.playing {
            format!("{:.1} LUFS", self.meter.momentary_lufs)
        } else {
            "--.- LUFS".into()
        };
        let dr_txt = if self.snap.playing {
            format!("DR {:.1}", self.meter.dr_estimate)
        } else {
            "DR --".into()
        };

        let metric_readout = |label: &'static str, val: String| {
            div()
                .flex_1()
                .min_w_0()
                .px(px(4.0))
                .py(px(5.5))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(div().text_size(px(10.0)).text_color(rgb(palette.text_muted)).child(label))
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text))
                        .child(val),
                )
        };

        div()
            .w_full()
            .relative()
            .p(px(13.0))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(forma_ui::instrument_panel(palette, RadiusScale::TILE, self.surfaces.get(SurfaceTarget::Settings)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child(phrase("频谱与相位仪表", "Spectrum and phase")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family("Consolas")
                                    .text_size(px(10.0))
                                    .text_color(rgb(palette.text_muted))
                                    .child("4096-pt"),
                            )
                            .when(self.meter_clip_hold > 0.0, |row| {
                                row.child(
                                    div()
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(RadiusScale::CHIP))
                                        .bg(rgb(0xe24a4a))
                                        .font_family("Consolas")
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xffffff))
                                        .child("CLIP"),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .w(px(inner_w))
                    .relative()
                    .rounded(px(RadiusScale::CHIP))
                    .py(px(4.0))
                    .child(forma_ui::instrument_panel(palette, RadiusScale::CHIP, material))
                    .child(spec),
            )
            .child(
                div()
                    .w(px(inner_w))
                    .flex()
                    .justify_between()
                    .font_family("Consolas")
                    .text_size(px(9.5))
                    .text_color(rgb(palette.text_muted))
                    .child("20Hz")
                    .child("200Hz")
                    .child("2kHz")
                    .child("20kHz"),
            )
            .child(
                div()
                    .pt(px(2.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().w(px(12.0)))
                            .child(
                                div()
                                    .w(px(track_w))
                                    .flex()
                                    .justify_between()
                                    .font_family("Consolas")
                                    .text_size(px(8.5))
                                    .text_color(rgb(palette.text_muted))
                                    .opacity(0.75)
                                    .child("-60")
                                    .child("-24")
                                    .child("-12")
                                    .child("-6")
                                    .child("0dB"),
                            )
                            .child(div().w(px(54.0))),
                    )
                    .child(bar_row("L", self.meter.peak_l, self.meter_peak_hold[0]))
                    .child(bar_row("R", self.meter.peak_r, self.meter_peak_hold[1])),
            )
            .child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .p(px(4.0))
                            .child(gonio)
                            .child(
                                div()
                                    .absolute()
                                    .top(px(3.0))
                                    .left(px(5.0))
                                    .font_family("Consolas")
                                    .text_size(px(8.5))
                                    .text_color(rgb(palette.text_muted))
                                    .child("L"),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(3.0))
                                    .right(px(5.0))
                                    .font_family("Consolas")
                                    .text_size(px(8.5))
                                    .text_color(rgb(palette.text_muted))
                                    .child("R"),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(div().text_size(px(10.5)).text_color(rgb(palette.text_muted)).child(phrase("相位相关度", "Phase correlation")))
                                    .child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(corr_color))
                                            .child(format!("{corr:+.2}")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .relative()
                                            .w(px(corr_bar_w))
                                            .h(px(6.0))
                                            .rounded(px(3.0))
                                            .child(workspace_bar::meter_channel(palette, material, 3.))
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(1.))
                                                    .bottom(px(1.))
                                                    .left(px(fill_left))
                                                    .w(px(fill_w))
                                                    .rounded(px(2.))
                                                    .bg(workspace_bar::meter_ink(rgb(corr_color))),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(-1.0))
                                                    .bottom(px(-1.0))
                                                    .left(px(half_corr_w - 0.5))
                                                    .w(px(1.5))
                                                    .bg(rgba(palette.elevation().cap_border)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(corr_bar_w))
                                            .flex()
                                            .justify_between()
                                            .font_family("Consolas")
                                            .text_size(px(8.5))
                                            .text_color(rgb(palette.text_muted))
                                            .opacity(0.75)
                                            .child("-1")
                                            .child("0")
                                            .child("+1"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(metric_readout(phrase("响度", "Loudness"), lufs_txt))
                                    .child(metric_readout(phrase("动态", "Dynamics"), dr_txt)),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn tuning_console(&self, prefix: &str, width: f32) -> bool {
        prefix == "hub"
            && self.page_rect()[3] >= 467.
            && width >= if crate::i18n::wide() { 574. } else { 520. }
    }

    fn eq_reset_button(&self, prefix: &str, large: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let flat = self.dsp.preamp_db.abs() < 0.05
            && self.dsp.bands.iter().all(|band| band.gain_db.abs() < 0.05);
        let key = Button::new(ElementId::Name(format!("{prefix}:dsp:eq:reset").into()), phrase("归零", "Reset"))
            .leading_icon(IconSource::builtin(IconKind::Refresh), if large { 15. } else { 12.5 })
            .variant(ButtonVariant::Elevated)
            .disabled(flat)
            .focus(&self.focus.get(&format!("{prefix}.dsp.reset"), cx))
            .on_click(cx.listener(|this, _, _, cx| this.reset_eq_bands(cx)));
        let key = if large {
            key.ceramic_size(if crate::i18n::wide() { 132. } else { 94. }, 42.)
        } else { key };
        key.into_animated_element(self.palette(), self.metrics(), self.reduced)
    }

    pub(crate) fn render_dsp_controls(
        &mut self,
        id_prefix: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut palette = self.palette();
        let metrics = self.metrics();
        let compact = width < 480.;
        let small = id_prefix == "hub" && self.page_rect()[3] < 404.;
        let console = self.tuning_console(id_prefix, width);
        if console && !palette.is_dark() {
            palette.text = 0x393732;
            palette.text_muted = 0x67625c;
        }
        let padding = if compact {12.} else {18.};
        let inner_w = (width - padding*2.).max(100.);
        let stack = width < if crate::i18n::wide() { 574. } else { 495. };
        let key_width = (inner_w * 0.154).clamp(if crate::i18n::wide() { 91. } else { 78. }, 105.);
        let key_height = (key_width * 0.5).clamp(40., 48.);
        let key_bank = |keys: ChipGroup, count: usize| {
            let keys = keys.segmented(true).compact(compact).align_end(!stack);
            let keys = if console { keys.key_size(key_width, key_height) } else { keys };
            keys.into_animated_element(palette, metrics, self.reduced)
                .when(console, |d| d.flex_none().w(px(key_width * count as f32)))
        };

        let peq_toggle = PillSwitch::new(
            ElementId::Name(format!("{id_prefix}:dsp:peq:toggle").into()),
            self.dsp.peq_enabled,
            &self.focus.get(&format!("{id_prefix}.dsp.peq.toggle"), cx),
        )
        .label(phrase("启用 10 段参数均衡", "Enable 10-band parametric EQ"))
        .reduced_motion(self.reduced)
        .on_toggle(|this: &mut Self, enabled, _, cx| {
            let mut next = this.dsp.clone();
            next.peq_enabled = enabled;
            this.set_dsp(next, cx);
        })
        .into_element(palette, metrics, cx);

        let preset_chips = [
            ("直通", forma_audio::DspConfig::preset_flat as fn() -> forma_audio::DspConfig),
            ("暖声", forma_audio::DspConfig::preset_warm),
            ("人声", forma_audio::DspConfig::preset_vocal),
            ("Harman", forma_audio::DspConfig::preset_harman),
        ]
        .into_iter()
        .map(|(label, make)| {
            let active = self.dsp.peq_enabled && self.dsp.peq_preset_name == label
                || (!self.dsp.peq_enabled && label == "直通" && self.dsp.peq_preset_name == "直通");
            Chip::new(
                preset_label(label),
                active,
                cx.listener(move |this, _, _, cx| {
                    let mut next = make();
                    next.crossfeed = this.dsp.crossfeed;
                    next.replay_gain = this.dsp.replay_gain;
                    next.rg_prevent_clipping = this.dsp.rg_prevent_clipping;
                    next.dsd_mode = this.dsp.dsd_mode;
                    this.set_dsp(next, cx);
                }),
            )
        })
        .collect();
        let preset_group = key_bank(ChipGroup::new(
            ElementId::Name(format!("{id_prefix}:dsp:presets").into()),
            phrase("EQ 预设", "EQ presets"),
            preset_chips,
        ).selection(ChipSelection::Single), 4);

        let import_btn = Button::new(ElementId::Name(format!("{id_prefix}:dsp:autoeq:import").into()), phrase("导入 AutoEQ", "Import AutoEQ"))
            .leading_icon(IconSource::builtin(IconKind::Download), 13.0)
            .variant(ButtonVariant::Secondary)
            .focus(&self.focus.get(&format!("{id_prefix}.dsp.import"), cx))
            .on_click(cx.listener(|this, _, window, cx| this.import_autoeq_file(window, cx)))
            .into_animated_element(palette, metrics, self.reduced);

        let reset_btn = (!console).then(|| self.eq_reset_button(id_prefix, false, cx));

        // Live EQ acoustic response curve (driven by fluid visual DSP springs)
        let visual_dsp = self.visual_dsp_config();
        let curve_samples = 104usize;
        let curve_freqs: Vec<f32> = (0..curve_samples)
            .map(|i| 20.0 * 1000.0_f32.powf(i as f32 / (curve_samples - 1) as f32))
            .collect();
        let eval_rate = self.snap.output_rate.max(44_100) as f32;
        let curve_db = visual_dsp.bands_response_db(eval_rate, &curve_freqs);
        let curve_color = if self.dsp.peq_enabled {
            (palette.accent << 8) | 0xf0
        } else {
            (palette.text_muted << 8) | 0x99
        };
        let curve_fill = if self.dsp.peq_enabled {
            (palette.accent << 8) | 0x2c
        } else {
            (palette.text_muted << 8) | 0x18
        };
        let eq_curve = EqCurve::new((inner_w - 139.).max(80.), 39.)
            .colors(curve_color, curve_fill, (palette.border << 8) | 0x36, (palette.text_muted << 8) | 0x51)
            .data(curve_db);
        let fader_h = if small {65.} else if compact {86.} else if console {104.} else {123.};
        let active_peq = self.dsp.peq_enabled;
        let active_drag_band = self.eq_band_drag.get();
        let values = visual_dsp.bands.iter().take(10).map(|b| b.gain_db).collect();
        let ink = if active_peq {palette.accent} else {palette.text_muted};
        let mut fader_rack = div().relative().w_full().flex_none().flex().items_center()
            .child(equalizer::envelope(values, fader_h, ink, active_peq));
        for idx in 0..visual_dsp.bands.len().min(10) {
            let band = visual_dsp.bands[idx];
            let target_gain = self.dsp.bands.get(idx).map_or(band.gain_db, |b| b.gain_db).clamp(-12.0, 12.0);
            let gain = band.gain_db.clamp(-12.0, 12.0);
            let freq_lbl = if band.freq >= 1000.0 {
                format!("{:.0}k", band.freq / 1000.0)
            } else {
                format!("{:.0}", band.freq)
            };
            let val_lbl = if target_gain.abs() < 0.05 {
                "0".to_owned()
            } else {
                format!("{target_gain:+.1}")
            };
            let val_color = if active_peq && target_gain.abs() >= 0.05 {
                palette.accent
            } else {
                palette.text_muted
            };
            let thumb_y = equalizer::thumb(gain, fader_h-2.);
            let is_dragging = active_drag_band == Some(idx);

            let hit_bounds: Rc<Cell<(f32, f32)>> = Rc::new(Cell::new((0.0, fader_h)));
            let hit_paint = hit_bounds.clone();
            let hit_down = hit_bounds.clone();
            let hit_move = hit_bounds.clone();
            let y_to_gain = move |pointer_y: gpui::Pixels, bounds: (f32, f32)| -> f32 {
                equalizer::gain(f32::from(pointer_y)-bounds.0,bounds.1)
            };

            let fader_focus = self.focus.get(&format!("{id_prefix}.dsp.fader.{idx}"), cx);
            let fader_track = div()
                .id(ElementId::Name(format!("{id_prefix}:dsp:fader:{idx}").into()))
                .track_focus(&fader_focus.clone().tab_stop(true))
                .tab_index(0)
                .role(gpui::Role::Slider)
                .aria_orientation(gpui::Orientation::Vertical)
                .aria_label(crate::ui_format!("均衡器 {:.0} Hz", "EQ {:.0} Hz", band.freq))
                .aria_description(phrase("单位 dB，方向键微调，Shift 加方向键大步调节，0 归零", "Adjust dB with arrows. Hold Shift for larger steps. Press 0 to reset."))
                .aria_min_numeric_value(-12.)
                .aria_max_numeric_value(12.)
                .aria_numeric_value_step(0.5)
                .aria_numeric_value(f64::from(target_gain))
                .relative()
                .w_full()
                .h(px(fader_h))
                .cursor_pointer()
                .rounded(px(6.0))
                .border_1()
                .border_color(rgba(0))
                .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                .child(canvas(
                    move |bounds, _, _| {
                        hit_paint.set((f32::from(bounds.origin.y), f32::from(bounds.size.height)));
                    },
                    |_, _, _, _| {},
                ).absolute().inset_0())
                .child(equalizer::handle(thumb_y,palette,active_peq,is_dragging))
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                    let key = &ev.keystroke;
                    let Some(band) = this.dsp.bands.get(idx) else { return };
                    let next = if key.key == "0" && !key.modifiers.modified() {
                        Some(0.)
                    } else {
                        forma_ui::slider_key_value(key, band.gain_db, -12., 12., 0.5)
                    };
                    if let Some(gain) = next {
                        cx.stop_propagation();
                        this.set_eq_band_gain(idx, gain, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, w, cx| {
                        cx.stop_propagation();
                        fader_focus.focus(w, cx);
                        this.eq_band_drag.set(Some(idx));
                        let gain = y_to_gain(ev.position.y, hit_down.get());
                        this.set_eq_band_gain(idx, gain, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.set_eq_band_gain(idx, 0.0, cx);
                    }),
                )
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                    if this.eq_band_drag.get() != Some(idx) {
                        return;
                    }
                    cx.stop_propagation();
                    let gain = y_to_gain(ev.position.y, hit_move.get());
                    this.set_eq_band_gain(idx, gain, cx);
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if this.eq_band_drag.get() == Some(idx) {
                            this.eq_band_drag.set(None);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if this.eq_band_drag.get() == Some(idx) {
                            this.eq_band_drag.set(None);
                            cx.notify();
                        }
                    }),
                )
                .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                    cx.stop_propagation();
                    let dy = match ev.delta {
                        ScrollDelta::Lines(p) => p.y,
                        ScrollDelta::Pixels(p) => f32::from(p.y) / 24.0,
                    };
                    if dy.abs() > 0.01 {
                        let current = this.dsp.bands.get(idx).map_or(0.0, |b| b.gain_db);
                        let delta = if dy > 0.0 { 0.5 } else { -0.5 };
                        this.set_eq_band_gain(idx, current + delta, cx);
                    }
                }));

            let fader_track = forma_ui::RangeActions::stepped(-12., 12., 0.5).bind(
                fader_track,
                target_gain,
                cx.listener(move |this, &gain, _, cx| {
                    this.eq_band_drag.set(None);
                    this.set_eq_band_gain(idx, gain, cx);
                }),
            );
            fader_rack = fader_rack.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .h(px(equalizer::LABEL)).line_height(px(equalizer::LABEL))
                            .font_family("Consolas")
                            .text_size(px(if inner_w < 324. {8.5} else {11.}))
                            .font_weight(if gain.abs() >= 0.05 && active_peq {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(val_color))
                            .child(val_lbl),
                    )
                    .child(fader_track)
                    .child(
                        div()
                            .font_family("Consolas")
                            .h(px(equalizer::LABEL)).line_height(px(equalizer::LABEL))
                            .text_size(px(if compact {10.}else{11.5}))
                            .text_color(rgb(palette.text_muted))
                            .child(freq_lbl),
                    ),
            );
        }

        let extra_bands_note = if self.dsp.bands.len() > 10 {
            crate::ui_format!(" · AutoEQ 共 {} 段", " · AutoEQ · {} bands", self.dsp.bands.len())
        } else {
            String::new()
        };

        let preamp_focus = self.focus.get(&format!("{id_prefix}.dsp.preamp"), cx);
        let preamp_slider = TactileSlider::new(
            ElementId::Name(format!("{id_prefix}:dsp:preamp").into()),
            self.dsp.preamp_db,
            -12.0,
            6.0,
            &preamp_focus,
            self.preamp_drag.clone(),
            |this: &mut Self, db, _, cx| this.set_eq_preamp(db, cx),
        )
        .label(phrase("前置增益", "Preamp gain"))
        .thumb_value(visual_dsp.preamp_db)
        .tactile()
        .fill(true)
        .step(0.5)
        .reduced_motion(self.reduced)
        .trailing_value(format!("{:+.1} dB", self.dsp.preamp_db))
        .into_element(palette, metrics, cx);

        let auto_preamp_btn = Button::new(
            ElementId::Name(format!("{id_prefix}:dsp:preamp:auto").into()),
            phrase("自动防削波", "Auto headroom"),
        )
        .variant(ButtonVariant::Tinted)
        .focus(&self.focus.get(&format!("{id_prefix}.dsp.preamp.auto"), cx))
        .on_click(cx.listener(|this, _, _, cx| this.apply_auto_preamp(cx)))
        .into_animated_element(palette, metrics, self.reduced);

        let console_label = |label: &'static str| div().min_w_0().text_size(px(if inner_w < 600. {15.} else {16.}))
            .line_height(px(23.)).text_color(rgb(palette.text)).child(label);
        let title = |label: &'static str| div().min_w_0().text_size(px(14.))
            .line_height(px(20.)).font_weight(FontWeight::MEDIUM).text_color(rgb(palette.text)).child(label);
        let note = |label: String| div().min_w_0().text_size(px(11.5)).line_height(px(17.))
            .text_color(rgb(palette.text_muted)).child(label);
        let eq_heading = div().w_full().flex().items_center().justify_between().gap(px(8.))
            .child(div().flex_1().min_w_0().flex().items_center().gap(px(8.)).flex_wrap()
                .child(title(phrase("10 段参数均衡", "10-band parametric EQ")))
                .child(peq_toggle))
            .children(reset_btn);
        let preset_name = preset_label(&self.dsp.peq_preset_name);
        let custom_name = !matches!(self.dsp.peq_preset_name.as_str(),"直通" | "暖声" | "人声" | "Harman");
        let preset_title = phrase("均衡预设","EQ presets");
        let mut preset_row = Some(self.settings_focus_row(id_prefix, "eq-presets", cx).child(
            div().w_full().flex().items_center().justify_between().gap(px(6.))
                .when(!console, |r| r.flex_wrap())
                .child(div().flex().min_w_0().gap(px(3.)).flex_col()
                    .when(console, |d| d.flex_1())
                    .child(if console { console_label(preset_title) } else { title(preset_title) })
                    .when(custom_name, |d| d.child(note(preset_name.to_owned()).truncate())))
                .child(preset_group)));
        let overview_presets = if console { preset_row.take() } else { None };
        let eq_card = div().w_full().relative().flex_none().flex().flex_col().gap(px(if small {6.} else {12.}))
            .px(px(padding)).py(px(if small {10.}else{15.}))
            .child(forma_ui::instrument_panel(palette, 19., self.surfaces.get(SurfaceTarget::Settings)))
            .child(self.settings_focus_row(id_prefix,"eq-switch",cx).child(eq_heading))
            .child(self.settings_focus_row(id_prefix,"eq-bands",cx).child(fader_rack))
            .children(preset_row)
            .when_some(self.autoeq_error.clone(), |panel, err| panel.child(
                div().w_full().text_size(px(12.)).text_color(rgb(palette.error)).child(err)))
            .child(self.settings_focus_row(id_prefix,"eq-auto",cx).child(
                div().w_full().flex().items_center().justify_between().flex_wrap().gap(px(5.))
                    .child(note(crate::ui_format!("拖动、滚轮或方向键微调 · 右键或 0 归零{extra_bands_note}", "Drag, scroll or use arrows · Right-click or press 0 to reset{extra_bands_note}")))
                    .child(import_btn)));
        let preamp = div().flex().items_center().flex_wrap().gap(px(9.)).w_full()
            .child(title(phrase("前置", "Preamp")))
            .child(div().flex_1().min_w(px(123.)).child(preamp_slider))
            .child(auto_preamp_btn);
        let response = div().w_full().flex().items_center().gap(px(10.))
            .child(div().flex_none().w(px(102.)).flex().flex_col()
                .child(title(phrase("均衡频响","EQ response")))
                .child(note("20 Hz–20 kHz".into()).whitespace_nowrap()))
            .child(div().flex_1().min_w_0().overflow_hidden().child(eq_curve))
            .child(div().flex_none().w(px(17.)).text_size(px(9.5)).line_height(px(14.))
                .font_family("Consolas").text_color(rgb(palette.text_muted)).flex().flex_col()
                .child("+12").child("  0").child("-12"));

        let cf_enabled = self.dsp.crossfeed != forma_audio::CrossfeedMode::Off;
        let cf_chips = forma_audio::CrossfeedMode::ALL
            .into_iter()
            .filter(|mode| !console || *mode != forma_audio::CrossfeedMode::Off)
            .map(|mode| {
                Chip::new(
                    match mode {
                        forma_audio::CrossfeedMode::Off => phrase("关闭", "Off"),
                        forma_audio::CrossfeedMode::Default => phrase("标准", "Standard"),
                        _ => mode.label_zh(),
                    },
                    self.dsp.crossfeed == mode || (console && !cf_enabled && self.last_crossfeed == mode),
                    cx.listener(move |this, _, _, cx| {
                        let mut next = this.dsp.clone();
                        next.crossfeed = mode;
                        this.set_dsp(next, cx);
                    }),
                )
            })
            .collect();
        let cf_group = key_bank(ChipGroup::new(
            ElementId::Name(format!("{id_prefix}:dsp:cf").into()),
            phrase("BS2B 耳机交叉馈送", "BS2B crossfeed"),
            cf_chips,
        ).disabled(console && !cf_enabled).selection(ChipSelection::Single), 3);

        let cur_rg_badge = self
            .current_track()
            .and_then(|t| {
                t.rg_track_gain
                    .map(|g| crate::ui_format!("音轨 {g:+.1} dB", "Track {g:+.1} dB"))
                    .or_else(|| t.rg_album_gain.map(|g| crate::ui_format!("专辑 {g:+.1} dB", "Album {g:+.1} dB")))
                    .or_else(|| (self.dsp.replay_gain != forma_audio::ReplayGainMode::Off)
                        .then(|| phrase("当前曲目无 RG 标签", "No ReplayGain tags").to_owned()))
            });

        let rg_chips = forma_audio::ReplayGainMode::ALL
            .into_iter()
            .map(|mode| {
                Chip::new(
                    match mode {
                        forma_audio::ReplayGainMode::Off => phrase("关闭", "Off"),
                        forma_audio::ReplayGainMode::Track => phrase("单曲", "Track"),
                        forma_audio::ReplayGainMode::Album => phrase("专辑", "Album"),
                    },
                    self.dsp.replay_gain == mode,
                    cx.listener(move |this, _, _, cx| {
                        let mut next = this.dsp.clone();
                        next.replay_gain = mode;
                        this.set_dsp(next, cx);
                    }),
                )
            })
            .collect();
        let rg_group = key_bank(ChipGroup::new(
            ElementId::Name(format!("{id_prefix}:dsp:rg").into()),
            phrase("ReplayGain 响度均衡", "ReplayGain"),
            rg_chips,
        ).selection(ChipSelection::Single), 3);

        let rg_clip_switch = PillSwitch::new(
            ElementId::Name(format!("{id_prefix}:dsp:rg:clip").into()),
            self.dsp.rg_prevent_clipping,
            &self.focus.get(&format!("{id_prefix}.dsp.rg.clip"), cx),
        )
        .label(phrase("防削波保护", "Prevent clipping"))
        .large(console)
        .reduced_motion(self.reduced)
        .on_toggle(|this: &mut Self, prevent, _, cx| {
            let mut next = this.dsp.clone();
            next.rg_prevent_clipping = prevent;
            this.set_dsp(next, cx);
        })
        .into_element(palette, metrics, cx);

        let dsd_tabs = Tabs::new(
            ElementId::Name(format!("{id_prefix}:dsp:dsd:tabs").into()),
            vec![phrase("DoP 直通优先", "Prefer DoP").into(), phrase("PCM 降采样", "PCM downsample").into()],
            usize::from(self.dsp.dsd_mode == forma_audio::DsdMode::PcmOnly),
            &self.focus.get(&format!("{id_prefix}.dsp.dsd.tabs"), cx),
            |this: &mut Self, idx, _, cx| {
                let mut next = this.dsp.clone();
                next.dsd_mode = if idx == 0 {
                    forma_audio::DsdMode::DopPreferred
                } else {
                    forma_audio::DsdMode::PcmOnly
                };
                this.set_dsp(next, cx);
            },
        )
        .variant(TabsVariant::Segmented)
        .fit_content()
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);

        let dsd_badge = if self.snap.output_error.as_deref() == Some(forma_audio::sink::DOP_OUTPUT_ERROR) {
            (phrase("DoP 已暂停", "DoP paused"), palette.error)
        } else if self.snap.dsd_dop && self.snap.output_open && !self.snap.output_reconnecting {
            (if self.snap.playing { phrase("DoP 直通中", "DoP active") } else { phrase("DoP 已暂停", "DoP paused") }, 0x9c6ade)
        } else {
            (phrase("自动协商", "Auto"), palette.text_muted)
        };

        let row = |label: &'static str, hint: String, control: AnyElement| {
            div().w_full().min_w_0().flex_none().flex().gap(px(8.))
                .when(stack, |d|d.flex_col().items_start())
                .when(!stack, |d|d.items_center().justify_between())
                .child(div().min_w_0().flex().flex_col().gap(px(2.)).child(title(label)).child(note(hint)))
                .child(control)
        };
        let mut content = div().w_full().flex().flex_col().gap(px(17.));
        let mut processing = div().w_full().flex_none().flex().flex_col()
            .px(px(padding)).gap(px(if compact {13.} else {18.}))
            .child(self.settings_focus_row(id_prefix,"preamp",cx).child(preamp))
            .child(response);
        if let Some(presets) = overview_presets {
            // Keep the four everyday adjustments on the same faceplate. The
            // editing rack remains live and reachable immediately below it.
            let cf_switch = PillSwitch::new(
                ElementId::Name(format!("{id_prefix}:dsp:cf:toggle").into()),
                cf_enabled,
                &self.focus.get(&format!("{id_prefix}.dsp.cf.toggle"), cx),
            )
            .label(phrase("BS2B 耳机交叉馈送", "BS2B crossfeed"))
            .large(true)
            .reduced_motion(self.reduced)
            .on_toggle(|this: &mut Self, enabled, _, cx| {
                let mut next = this.dsp.clone();
                next.crossfeed = if enabled { this.last_crossfeed } else { forma_audio::CrossfeedMode::Off };
                this.set_dsp(next, cx);
            })
            .into_element(palette, metrics, cx);
            let level = self.settings_focus_row(id_prefix, "replaygain", cx).child(
                div().w_full().flex().items_center().justify_between().gap(px(8.))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.))
                        .child(console_label(phrase("响度均衡", "ReplayGain")))
                        .when_some(cur_rg_badge, |d, gain| d.child(note(gain))))
                    .child(rg_group));
            use gpui::{AnimationExt, SpringAnimation, SpringConfig, SpringPlayback};
            let playback = if self.reduced { SpringPlayback::Completed } else { SpringPlayback::Running };
            let modes = div().flex_none().with_spring(
                "crossfeed-modes",
                SpringAnimation::new(SpringConfig::new(740., 54., 1.))
                    .to(if cf_enabled { 1. } else { 0. })
                    .playback(playback),
                move |d, t| {
                    let amount = t.clamp(0., 1.);
                    // Preserve the entire mode bank's footprint during travel.
                    // A keyboard user can reach the choices on the first frame.
                    if cf_enabled || amount > 0.004 {
                        d.opacity(amount).child(cf_group)
                    } else {
                        d
                    }
                },
            );
            let headphones = self.settings_focus_row(id_prefix, "crossfeed", cx).child(
                div().w_full().flex().items_center().justify_between().gap(px(8.))
                    .child(console_label(phrase("耳机交叉馈送", "BS2B crossfeed")))
                    .child(div().flex_none().flex().items_center().gap(px(16.))
                        .child(modes)
                        .child(cf_switch)));
            let limiter = self.settings_focus_row(id_prefix, "clipping", cx).child(
                div().w_full().flex().items_center().justify_between().gap(px(8.))
                    .child(console_label(phrase("防削波保护", "Prevent clipping")))
                    .child(rg_clip_switch));
            let pitch = (self.page_rect()[3] * 0.11).clamp(58., 75.);
            content = content.child(div().w_full().flex_none().flex().flex_col().pr(px(padding))
                .children([presets, level, headphones, limiter].into_iter()
                    .map(|row| row.flex().items_center().min_h(px(pitch)))));
        } else {
            processing = processing
                .child(self.settings_focus_row(id_prefix,"crossfeed",cx).child(row(
                    phrase("BS2B 耳机交叉馈送", "BS2B crossfeed"),
                    phrase("缓解耳机头中效应", "Softer stereo separation on headphones").into(),
                    cf_group.into_any_element())))
                .child(self.settings_focus_row(id_prefix,"replaygain",cx).child(row(
                    phrase("ReplayGain 响度均衡", "ReplayGain"),
                    cur_rg_badge.unwrap_or_else(|| phrase("当前曲目无 RG 标签", "No ReplayGain tags").to_owned()),
                    rg_group.into_any_element())))
                .child(self.settings_focus_row(id_prefix,"clipping",cx).child(
                    div().w_full().flex().items_center().justify_between().gap(px(10.))
                        .child(title(phrase("防削波限幅保护", "Prevent clipping"))).child(rg_clip_switch)));
        }
        let processing = processing
            .child(self.settings_focus_row(id_prefix,"dsd",cx).child(
                div().w_full().flex().gap(px(8.))
                    .when(stack,|d|d.flex_col().items_start())
                    .when(!stack,|d|d.items_center().justify_between())
                    .child(div().min_w_0().flex().flex_col().gap(px(2.))
                        .child(title(phrase("DSD 硬解 / DoP", "Native DSD / DoP")))
                        .child(note(dsd_badge.0.into()).text_color(rgb(dsd_badge.1))))
                    .child(dsd_tabs.max_w_full())));
        content.child(eq_card).child(processing)
            .when(id_prefix == "hub" && width >= 790., |d|d.child(self.output_explanation()))
            .into_any_element()
    }

    /* ══════════ output dialog ══════════ */

    pub fn render_output_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.overlay.read(cx).is_visible();
        if !visible {
            return div().into_any_element();
        }
        let palette = self.surface_palette(SurfaceTarget::Settings);
        let metrics = self.metrics();
        let progress = self.overlay.read(cx).progress();
        let focus = self.focus.get("hub.dlg", cx);
        let close_focus = self.focus.get("hub.dlg.close", cx);
        let request = if self.audio_output.requires_exclusive() { phrase("严格独占", "Exclusive only") }
            else if self.audio_output.mode == forma_audio::OutputMode::Exclusive { phrase("独占优先", "Prefer exclusive") }
            else { phrase("共享模式", "Shared") };
        let (device_label, device) = self.output_endpoint();
        let mix_txt = self
            .snap
            .route
            .mix_format
            .filter(|_| self.snap.output_open && self.snap.playing && !self.snap.output_reconnecting)
            .map(|(rate, bits)| format!("{} kHz / {} bit", rate_khz(rate), bits))
            .unwrap_or_else(|| phrase("待探测", "Not checked").to_owned());
        let actual = if self.snap.output_reconnecting { phrase("正在重连", "Reconnecting") }
            else if self.snap.output_error.is_some() { phrase("输出失败", "Output failed") }
            else if !self.snap.output_open { phrase("待播放", "Ready") }
            else if !self.snap.playing { phrase("已暂停", "Paused") }
            else if self.snap.dsd_dop { phrase("DoP 直通", "DoP") }
            else if self.snap.mode == forma_audio::OutputMode::Exclusive { phrase("独占", "Exclusive") }
            else { phrase("共享", "Shared") };
        let stat_cell = |label: &'static str, value: String| {
            div()
                .flex_1()
                .min_w_0()
                .px(px(14.0))
                .py(px(7.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(10.0)).text_color(rgb(palette.text_muted)).child(label))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text))
                        .child(value),
                )
        };
        let diag_grid = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0)).flex_none()
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(6.0))
                    .child(stat_cell(device_label, device.to_owned()))
                    .child(stat_cell(phrase("请求 / 状态", "Requested / Active"), format!("{request} → {actual}"))),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(6.0))
                    .child(stat_cell(phrase("系统混音格式", "System mix format"), mix_txt))
                    .child(stat_cell(
                        phrase("环形缓冲 / 欠载", "Buffer / Underruns"),
                        crate::ui_format!("{:.2}s · {} 次", "{:.2} s · {}", self.snap.buffered, self.snap.underruns),
                    )),
            );

        let close = Button::new(ElementId::Name("hub:dlg.close".into()), phrase("完成", "Done"))
            .variant(ButtonVariant::Elevated)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);
        let dialog_w = (self.vw - 36.).clamp(300., 560.);
        let meter_w = (dialog_w - metrics.card_padding * 2.0 - 2.0).max(232.);
        // Keep the title and Done button fixed inside the usable client area.
        // Reserve both borders, card padding, two gaps and a margin for the lip.
        let chrome = 2. * (metrics.card_padding + 1.) + 20. + (1.5 * metrics.title_size).ceil() + 36.;
        let scroll_h = (self.vh - chrome - 32.).clamp(48., 576.);
        let details_content = div().id("hub:output:detail-scroll")
            .w_full().max_h(px(scroll_h)).overflow_y_scroll()
            .track_scroll(&self.output_detail_scroll)
            .child(div().w_full().flex().flex_col().gap(px(10.0))
                .child(self.render_signal_path(None))
                .child(self.output_explanation())
                .child(diag_grid)
                .child(self.render_hifi_meters(meter_w)));
        Dialog::<Self>::new(ElementId::Name("hub:dlg".into()), phrase("信号链路与输出详情", "Signal path and output"), &focus)
            .reduced_motion(self.reduced)
            .width(dialog_w)
            .content(div().relative().w_full()
                .child(details_content)
                .child(forma_ui::scroll_hint(&self.output_detail_scroll, palette).right(px(-9.))))
            .action(close)
            .transition(progress)
            .backed_glass(GlassSheet::new("hub.output.glass".into(), GlassTier::Popover)
                .material_config(self.surfaces.sheet(SurfaceTarget::Settings, self.reduced))
                .backdrop(self.surface_backdrop(false)))
            .on_close(|this, _window, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            })
            .into_element(palette, metrics, cx)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, w, cx| {
                if ev.keystroke.modifiers != Default::default() {
                    return;
                }
                let scroll = &this.output_detail_scroll;
                let page = (scroll.bounds().size.height - px(28.)).max(px(28.));
                let mut offset = scroll.offset();
                let bottom = -scroll.max_offset().y;
                offset.y = match ev.keystroke.key.as_str() {
                    "home" => px(0.),
                    "end" => bottom,
                    "pageup" => offset.y + page,
                    "pagedown" => offset.y - page,
                    "up" => offset.y + px(32.),
                    "down" => offset.y - px(32.),
                    _ => return,
                }.clamp(bottom, px(0.));
                scroll.set_offset(offset);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }))
            .into_any_element()
    }
}

impl AppState {
    /* ══════════ search overlay ══════════ */

    fn render_search_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rect = self.visual_card_rect(SEARCH);
        let palette = self.surface_palette(SurfaceTarget::Search);
        let title_size = (rect[3] * 0.34).clamp(10.0, 18.0);
        let focus = self.focus.get(SEARCH_CARD_FOCUS, cx);
        self.canvas_frame(SEARCH, rect, cx)
            .role(gpui::Role::Button)
            .aria_label(phrase("搜索", "Search"))
            .aria_keyshortcuts("Ctrl+K")
            .track_focus(&focus.clone().tab_stop(true)).tab_index(0)
            .cursor_pointer()
            .feedback_radius(palette.accent, false, self.reduced, canvas_card_radius(rect[2], rect[3]))
            .child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                if focus.is_focused(window) {
                    let radius = canvas_card_radius(bounds.size.width.into(), bounds.size.height.into());
                    forma_ui::paint_squircle_border(window, bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, 1.5, rgb(palette.focus_ring));
                }
            }).absolute().inset_0())
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.hub_drag = None;
                cx.stop_propagation();
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_search_from(false, cx);
            }))
            .child(div().relative().size_full().flex().items_center().justify_between()
                .px(px((rect[3] * 0.28).clamp(6.0, 16.0))).gap(px(6.0))
                .child(div().min_w_0().flex().items_center().gap(px(8.0))
                    .child(Icon::new(IconSource::builtin(IconKind::Search), title_size, palette.text).into_element())
                    .child(div().truncate().text_size(px(title_size))
                        .font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child(phrase("搜索", "Search"))))
                .when(rect[2] > 130.0, |row| row.child(div().flex_none()
                    .font_family("Consolas")
                    .text_size(px((title_size * 0.72).clamp(9.0, 12.0)))
                    .text_color(rgb(palette.text_muted)).child("Ctrl+K"))))
            .into_any_element()
    }

    pub(crate) fn search_anchor(&self, library: bool) -> Option<[f32; 4]> {
        let rect = if library {
            if self.card_page_progress(1) <= 0.5 {
                return None;
            }
            self.library_search_anchor.get()?
        } else {
            if self.entity_fade(SEARCH) <= 0.05 {
                return None;
            }
            let [x, y, w, h] = self.visual_card_rect(SEARCH);
            [x + SPACE_INSET, y + SPACE_INSET, w, h]
        };
        let [x, y, w, h] = rect;
        (w > 0.0 && h > 0.0 && (0.0..=self.vw).contains(&(x + w * 0.5))
            && (0.0..=self.vh).contains(&(y + h * 0.5))).then_some(rect)
    }

    fn library_search_trigger(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let id = LIBRARY_SEARCH_FOCUS;
        let focus = self.focus.get(id, cx);
        let anchor = self.library_search_anchor.clone();
        let content_top = self.content_top;
        let (trigger_opacity, _, _) = search_handoff_opacities(self.search_mix.value());
        let opacity = if self.search_from_library { trigger_opacity } else { 1.0 };
        Button::new(id.into(), phrase("搜索曲库", if width < 810. { "Search" } else { "Search library" }))
            .leading_icon(IconSource::builtin(IconKind::Search), 13.5)
            .variant(ButtonVariant::Recessed)
            .focus(&focus)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_search_from(true, cx);
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced).relative().opacity(opacity)
            .child(gpui::canvas(move |bounds, _, _| {
                anchor.set(Some([bounds.origin.x.into(), f32::from(bounds.origin.y) - content_top,
                    bounds.size.width.into(), bounds.size.height.into()]));
            }, |_, _, _, _| {}).absolute().inset_0()).into_any_element()
    }

    fn search_card_pose(&mut self, rect: [f32; 4], reveal: f32) -> SearchCardPose {
        let previous = self.search_card_motion.take();
        let [x, y, w, h] = rect;
        let fallback = [x + w * 0.04, y + h * 0.04, w * 0.92, h * 0.92];
        let anchor_pose = |anchor: [f32; 4]| SearchCardPose {
            rect: anchor,
            radius: if self.search_from_library { anchor[2].min(anchor[3]) * 0.5 }
                else { canvas_card_radius(anchor[2], anchor[3]) },
            opacity: 1.0,
        };
        let expanded = SearchCardPose { rect, radius: RadiusScale::SHEET, opacity: 1.0 };
        let floating = SearchCardPose { rect: fallback, radius: RadiusScale::SHEET, opacity: 0.0 };
        let (to, to_reveal) = if self.search_open {
            (expanded, 1.0)
        } else {
            (self.search_anchor(self.search_from_library).map_or(floating, anchor_pose), 0.0)
        };
        let motion = match previous {
            Some(motion) if motion.to == to && motion.to_reveal == to_reveal => motion,
            // Resize and reversal keep the current outline as the next segment's start.
            Some(motion) => SearchCardMotion {
                from: motion.sample(reveal),
                to,
                from_reveal: reveal,
                to_reveal,
            },
            None => SearchCardMotion {
                from: self.search_origin.map_or(floating, anchor_pose),
                to,
                from_reveal: 0.0,
                to_reveal,
            },
        };
        let pose = motion.sample(reveal);
        self.search_card_motion = Some(motion);
        pose
    }

    pub fn render_search(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let reveal = self.search_mix.value();
        if !self.search_open && reveal <= 0.0 {
            self.search_card_motion = None;
            return div().into_any_element();
        }
        use crate::state::{SearchScope, SearchSelection};
        let palette = self.surface_palette(SurfaceTarget::Search);
        let metrics = self.metrics();
        let width = (self.vw - 48.0).clamp(270.0, 756.0);
        let query_empty = self.result_query.trim().is_empty();
        let compact = self.vh < 432.0;
        // Leave room for the version picker and its playback actions on short windows.
        let margin = if compact { 24.0 } else { (self.vh - 540.0).clamp(48.0, 96.0) };
        let available = self.vh - crate::immersive::LINE_CLEARANCE;
        let height = (available - margin).clamp(220.0, 648.0);
        let padding = if compact { 14.0 } else { 18.0 };
        let gap = if compact { 7.0 } else { 10.0 };
        let destination = [(self.vw - width) * 0.5, (available - height) * 0.5, width, height];
        let SearchCardPose { rect: [x, y, w, h], radius, opacity } = self.search_card_pose(destination, reveal);
        let result_reveal = self.result_mix.value();
        let local_reveal = self.local_result_mix.value();
        let online_reveal = self.online_result_mix.value();
        let (activity, phase) = self.search_activity();
        self.search_input.update(cx, |input, cx| {
            input.set_activity(activity, phase, cx);
            input.set_palette(palette, cx);
            input.set_surface(self.surfaces.get(SurfaceTarget::Search), self.reduced, cx);
            let close_width = if crate::i18n::wide() { 72. } else { 62. };
            let controls = if compact { close_width + gap } else { 0. };
            input.set_width(width - 2.0 * padding - controls - 4.0, cx);
        });
        let close_focus = self.focus.get("hub.search.close", cx);
        let close = Button::new("hub:search:close".into(), phrase("关闭", "Close"))
            .variant(ButtonVariant::Ghost).focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| this.close_search(cx)));
        let search_header = if compact {
            div().w_full().flex_none().flex().items_center().gap(px(gap))
                .child(self.search_input.clone())
                .child(close.into_animated_element(palette, metrics, self.reduced))
        } else {
            div().w_full().flex_none().flex().flex_col().gap(px(gap))
                .child(div().flex().items_center().justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(19.0))
                        .text_color(rgb(palette.text)).child(phrase("搜索", "Search")))
                    .child(div().flex().items_center().gap(px(6.))
                        .child(Button::new("search:downloads".into(), phrase("下载中心", "Downloads"))
                            .variant(ButtonVariant::Ghost)
                            .leading_icon(IconSource::builtin(IconKind::Download), 14.)
                            .on_click(cx.listener(|s, _, w, cx| s.open_download_center(w, cx)))
                            .into_animated_element(palette, metrics, self.reduced))
                        .child(close.into_animated_element(palette, metrics, self.reduced))))
                .child(self.search_input.clone())
        };
        let scopes = [SearchScope::All, SearchScope::Local, SearchScope::Clips, SearchScope::Online];
        let scope = scopes.iter().position(|scope| *scope == self.search_scope).unwrap_or(0);
        let filters = Tabs::new("hub:search:scope".into(), [phrase("全部", "All"), phrase("本地曲库", "Library"), phrase("片段", "Clips"), phrase("在线", "Online")].map(str::to_owned).to_vec(),
            scope, &self.focus.get("hub.search.scope", cx), move |this: &mut Self, index, window, cx| {
                let scope = scopes[index];
                if this.search_scope != scope {
                    this.search_scope = scope;
                    this.search_changed(cx);
                }
                this.search_input.read(cx).focus_handle(cx).focus(window, cx);
            }).variant(TabsVariant::Segmented)
                .reduced_motion(self.reduced).into_element(palette, metrics, cx);

        let mut list = div().id("hub:search:results").flex().flex_col().min_h_0()
            .flex_1().opacity(result_reveal).mt(px(8.0 * (1.0 - result_reveal))).overflow_y_scroll()
            .track_scroll(&self.search_scroll)
            .on_scroll(cx.listener(|this, _, _, _| {
                this.search_keyboard_scroll = false;
            }));
        let header = |title: String| {
            div().px(px(8.0)).py(px(7.0)).text_size(px(11.0))
                .text_color(rgb(palette.text_muted)).child(title)
        };
        const RESULT_ROW_HEIGHT: f32 = 44.0;
        const RESULT_HEADER_HEIGHT: f32 = 30.0;
        let reveal_item = |child: AnyElement, height: f32, progress: f32| {
            // Keep text and controls at their normal size while the slot grows.
            let extent = smooth_progress(progress, 0.0, 0.92);
            div().w_full().h(px(height * extent)).flex_none().overflow_hidden()
                .child(div().w_full().h(px(height))
                    .opacity(smooth_progress(progress, 0.15, 0.95)).child(child))
        };
        let command_section = (self.search_scope != SearchScope::Clips).then(|| self.render_command_palette_section(&self.result_query, cx)).flatten();
        let generation = self.search_generation;
        let row = |index: usize, title: String, detail: String, duration: f64| {
            let selection = SearchSelection::Local(index);
            let selected = Some(selection) == self.search_selected;
            let track_index = self.search_local[index];
            div().id(ElementId::Name(format!("hub:search:result:local:{generation}:{track_index}").into()))
                .relative().role(gpui::Role::Button).aria_selected(selected)
                .aria_label(crate::ui_format!("{title}，{detail}", "{title}, {detail}"))
                .w_full().h(px(RESULT_ROW_HEIGHT)).flex_none().px(px(9.0)).gap(px(9.0))
                .flex().items_center().rounded(px(RadiusScale::CONTROL)).cursor_pointer()
                .key_feedback(palette, selected, self.reduced, RadiusScale::CONTROL)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.search_generation == generation {
                        this.choose_search_result(selection, cx);
                    }
                }))
                .when(width >= 520., |r| {
                    r.child(div().size(px(32.)).flex_none()
                        .child(self.shelf_sleeve(self.cover_of(track_index), Some(track_index), 32.)))
                })
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                    .child(div().truncate().text_size(px(13.5)).font_weight(search_catalog::result_weight(selected))
                        .text_color(rgb(palette.text)).child(search_catalog::title(title,&self.result_query,palette)))
                    .child(div().truncate().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(detail)))
                .when(width >= 620., |r|r.child(div().text_size(px(11.)).text_color(rgb(palette.text_muted))
                    .child(track_spec_tag(&self.tracks[track_index]))))
                .when(width > 395.0 && duration > 0.0, |r| r.child(
                    div().flex_none().font_family("Consolas").text_color(rgb(palette.text_muted)).text_size(px(11.0)).child(clock(duration))
                ))
                .child(self.local_heart(format!("hub:search:love:{generation}:{track_index}"), track_index, cx))
                .child(self.queue_actions(format!("hub:search:enqueue:local:{generation}:{track_index}"),
                    move |this, place, cx| {
                        if this.search_generation == generation {
                            this.queue_search_result(selection, place, cx);
                        }
                    }, cx))
        };
        let command_only = self.result_query.trim().starts_with('>')
            || self.result_query.trim().starts_with('＞');
        let indexing = matches!(self.search_scope, SearchScope::All | SearchScope::Local) && self.search_index.pending();
        if !self.search_clips.is_empty() {
            list = list.child(header(crate::ui_format!("收藏片段 · {}", "Saved clips · {}", self.search_clips.len())));
            for (index, (clip, title, subtitle)) in self.search_clips.iter().enumerate() {
                let selection = SearchSelection::Clip(index);
                let selected = Some(selection) == self.search_selected;
                list = list.child(div().id(ElementId::Name(format!("hub:clip-hit:{generation}:{clip}").into()))
                    .relative().role(gpui::Role::Button).aria_label(crate::ui_format!("播放片段 {title}", "Play clip {title}"))
                    .aria_selected(selected).aria_description(subtitle.clone())
                    .w_full().h(px(49.)).flex_none().px(px(10.)).gap(px(11.))
                    .flex().items_center().rounded(px(RadiusScale::CONTROL)).cursor_pointer()
                    .key_feedback(palette, selected, self.reduced, RadiusScale::CONTROL)
                    .on_click(cx.listener(move |this,_,_,cx|{
                        cx.stop_propagation();
                        if this.search_generation==generation {this.choose_search_result(selection,cx);}
                    }))
                    .child(Icon::builtin(IconKind::WaveScan,18.,palette.accent).into_element())
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                        .child(div().truncate().text_color(rgb(palette.text)).text_size(px(13.))
                            .font_weight(search_catalog::result_weight(selected)).child(title.clone()))
                        .child(div().truncate().text_color(rgb(palette.text_muted)).text_size(px(11.)).child(subtitle.clone())))
                    .child(Icon::builtin(IconKind::Play,13.,palette.text_muted).into_element()));
            }
        }
        if self.search_scope == SearchScope::Clips {
            if self.search_clips.is_empty() {
                list = list.child(header(if query_empty {phrase("还没有收藏片段，播放本地歌曲后可选取喜欢的部分。", "Play a local song and save a section to see it here.")}else{phrase("没有符合条件的收藏片段", "No matching clips")}.into()));
            }
            list=list.child(div().mt(px(8.)).child(self.editor_shortcut(false,"search:open-clips",false,palette,cx)));
        } else if query_empty {
            list = list.child(header(if self.search_scope == SearchScope::Online {
                phrase("按歌曲、歌手、专辑搜索，或输入 > 执行全局指令", "Search by song, artist or album. Type > for commands.")
            } else {
                phrase("可搜索拼音、歌词和收藏片段，输入 > 查看全部指令", "Search lyrics, clips or Pinyin. Type > for all commands.")
            }.into()));
        } else if !command_only {
            if !self.search_local.is_empty() {
                list = list.child(reveal_item(header(crate::ui_format!("本地曲库 · {}", "Library · {}", self.search_local.len()))
                    .into_any_element(), RESULT_HEADER_HEIGHT, local_reveal));
                for (index, &track) in self.search_local.iter().enumerate() {
                    if let Some(track) = self.tracks.get(track) {
                        let (title, detail) = match self.search_lyrics.get(index).and_then(Option::as_ref) {
                            Some(hit) => {
                                let label = hit.seconds.map_or_else(|| phrase("歌词", "Lyrics").to_owned(),
                                    |t| crate::ui_format!("歌词 · {}", "Lyrics · {}", clock(t)));
                                (crate::ui_format!("「{}」", "“{}”", hit.text), format!("{label} · {} · {}", track.title, track.artist))
                            }
                            None => (track.title.clone(), format!("{} · {}", track.artist, track.album)),
                        };
                        list = list.child(reveal_item(row(index, title, detail, track.duration)
                            .into_any_element(), RESULT_ROW_HEIGHT, local_reveal));
                    }
                }
            }
            if !self.search_online.is_empty() {
                let total = self.results.groups.iter().map(|g|g.versions.len()).sum::<usize>();
                let status = if self.search_loading {
                    crate::ui_format!("    ·    已返回 {}/{} 个平台", "    ·    {}/{} sources",self.results.responded,self.results.providers.len())
                } else {
                    self.search_error.as_ref().map_or(String::new(),|e|format!("    ·    {e}"))
                };
                list = list.child(reveal_item(header(crate::ui_format!("在线 · {} 首歌曲  /  {} 个版本{status}", "Online · Songs {} / Versions {}{status}",self.search_online.len(),total))
                    .into_any_element(), RESULT_HEADER_HEIGHT, online_reveal));
                for (index, _) in self.search_online.iter().enumerate() {
                    let (item, height) = self.search_online_row(index, width - 2.0 * padding, cx);
                    list = list.child(reveal_item(item, height, online_reveal));
                }
            }
            if indexing && !self.local_search_pending() {
                list = list.child(header(phrase("正在索引本地歌词，完成后自动更新…", "Indexing local lyrics… Results will update automatically.").into()));
            }
            if self.search_loading {
                if self.search_online.is_empty() && self.results.providers.len() > 1 {
                    list = list.child(header(crate::ui_format!("已返回 {} / {} 个平台", "{} / {} sources responded", self.results.responded, self.results.providers.len())));
                }
            } else if let Some(error) = &self.search_error {
                let retry_focus = self.focus.get("hub.search.retry", cx);
                list = list.child(div().flex().child(Button::new("hub:search:retry".into(), crate::ui_format!("{error}　·　重试", "{error} · Retry"))
                    .variant(ButtonVariant::Ghost).focus(&retry_focus)
                    .on_click(cx.listener(|this, _, _, cx| this.search_changed(cx)))
                    .into_animated_element(palette, metrics, self.reduced)));
            } else if !indexing && !self.local_search_pending() && self.search_local.is_empty() && self.search_online.is_empty() && self.search_clips.is_empty() && command_section.is_none() {
                list = list.child(header(phrase("没有匹配的歌曲。试试其他关键词。", "No matching songs. Try another search.").into()));
            }
        }
        if let Some(commands) = command_section {
            list = list.child(commands);
        }
        let has_anchor = self.search_anchor(self.search_from_library).is_some() || self.search_origin.is_some();
        let (_, handoff_opacity, raw_label_opacity) = search_handoff_opacities(reveal);
        let panel_opacity = opacity * if has_anchor { handoff_opacity } else { 1.0 };
        let content_opacity = smooth_progress(reveal, 0.22, 0.72);
        let label_opacity = if has_anchor { raw_label_opacity } else { 0.0 };
        let card_tint_opacity = if self.search_from_library && has_anchor {
            1.0 - smooth_progress(reveal, 0.0, 0.35)
        } else {
            0.0
        };
        div().id("hub:search:overlay").absolute().top_0().left_0().right_0()
            .bottom(px(crate::immersive::LINE_CLEARANCE))
            .bg(color_alpha(0x0b0d10, (80.0 * reveal) as u32))
            .when(self.search_open, |overlay| {
                overlay.occlude().on_click(cx.listener(|this, _, _, cx| this.close_search(cx)))
            })
            .child(div().id("hub:search:panel").absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).overflow_hidden().rounded(px(radius))
                .track_focus(&self.focus.get("hub.search.panel", cx))
                .opacity(panel_opacity).flex().flex_col().gap(px(10.0))
                // The sampled image contains no foreground labels. Only
                // suppress bleed-through when the desktop is the source.
                .when(self.surface_backdrop(false).is_none(), |panel| {
                    panel.bg(rgb(palette.canvas).opacity(content_opacity * 0.32))
                })
                .child(GlassSheet::new("hub.search.glass".into(), GlassTier::Popover)
                    .material_config(self.surfaces.sheet(SurfaceTarget::Search, self.reduced))
                    .radius(radius).backdrop(self.surface_backdrop(false))
                    .background(palette))
                .when(card_tint_opacity > 0.005, |panel| {
                    panel.child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                        forma_ui::paint_squircle_fill(window, bounds, radius, CONTINUOUS_RECT_SMOOTHNESS,
                            rgb(palette.card).opacity(card_tint_opacity));
                    }).absolute().inset_0())
                })
                .when(label_opacity > 0.005, |panel| {
                    panel.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(label_opacity)
                            .child(
                                div()
                                    .text_size(px(metrics.body_size))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text))
                                    .child(if self.search_from_library { phrase("搜索曲库", "Search library") } else { phrase("搜索", "Search") }),
                            ),
                    )
                })
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    if !this.search_open { return; }
                    let input = this.search_input.read(cx);
                    if input.is_composing(cx) { return; }
                    let focus = input.focus_handle(cx);
                    let editing = focus.is_focused(window);
                    match event.keystroke.key.as_str() {
                        key if event.keystroke.modifiers.control && key.eq_ignore_ascii_case("k") => {
                            focus.focus(window, cx);
                        }
                        "up" if editing => this.step_search_result(-1, cx),
                        "down" if editing => this.step_search_result(1, cx),
                        "enter" if editing && event.keystroke.modifiers.control => this.queue_selected_search_result(QueuePlacement::Next, cx),
                        "enter" if editing && event.keystroke.modifiers.shift => this.queue_selected_search_result(QueuePlacement::Tail, cx),
                        "enter" if editing && this.search_scope != SearchScope::Clips && !this.local_search_pending()
                            && (command_only || (this.search_clips.is_empty() && this.search_local.is_empty() && this.search_online.is_empty()
                            && !this.local_search_pending() && !this.search_loading && !query_empty)) => {
                            if let Some(command) = command_palette::matching_commands(&this.result_query, this).first() {
                                this.execute_palette_command(command.id, window, cx);
                            }
                        }
                        "enter" if editing => this.play_selected_search_result(cx),
                        "escape" => this.close_search(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().w(px(width)).h(px(height)).flex_none().p(px(padding)).flex().flex_col().gap(px(gap)).opacity(content_opacity)
                .child(search_header)
                .child(filters)
                .when(!command_only && matches!(self.search_scope, SearchScope::All | SearchScope::Online) && self.sources.selection.added.len() > 1, |panel| panel.child(self.catalog_filter(width - 2.0 * padding, cx)))
                .when(!self.download_status.is_empty() && !command_only && !matches!(self.search_scope, SearchScope::Clips | SearchScope::Local), |panel| {
                    let status = ReliefMotion::default();
                    let caption = div().px(px(8.)).py(px(7.)).text_size(px(11.))
                        .child(status.lettering(self.download_status.clone(), palette.text_muted, palette));
                    panel.child(div().id("search:download-status").relative()
                        .role(gpui::Role::Button)
                        .aria_label(phrase("打开下载中心", "Open Downloads"))
                        .aria_description(self.download_status.clone())
                        .tab_index(0).cursor_pointer()
                        .flex_none().rounded(px(8.))
                        .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                        .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, status.clone())
                        .on_click(cx.listener(|s, _, w, cx| {
                            cx.stop_propagation();
                            s.open_download_center(w, cx);
                        }))
                        .child(status.wrap(caption)))
                })
                .child(list)
                .when(!query_empty && !compact, |panel| panel.child(
                    div().flex().justify_between().gap(px(8.0)).text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                        .child(if self.search_scope == SearchScope::Clips || matches!(self.search_selected,Some(SearchSelection::Clip(_))) {phrase("↑ ↓ 选择片段  ·  回车从收藏位置播放", "↑ ↓ Select clip · Enter Play from bookmark")} else if command_only {phrase("回车执行第一条指令", "Enter Run first command")} else {phrase("Enter 播放  ·  Ctrl+Enter 下一首  ·  Shift+Enter 队尾", "Enter Play · Ctrl+Enter Next · Shift+Enter Last")})
                        .when(!self.manual_queue.is_empty() && (!crate::i18n::wide() || width > 410.), |footer| {
                            footer.child(crate::ui_format!("已排队 {} 首", "Queued · {}", self.manual_queue.len()))
                        }),
                )))
                .when(!self.search_open, closing_sheet))
            .into_any_element()
    }

}

impl AppState {
    /* ══════════ netease online list overlay ══════════ */

    pub fn render_online_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.online_open {
            return div().into_any_element();
        }
        let palette = self.surface_palette(SurfaceTarget::Settings);
        let metrics = self.metrics();
        let title = self.online_title.clone();
        let status = self.online_status.clone();
        let close_focus = self.focus.get("hub.online.close", cx);
        let close = Button::new(ElementId::Name("hub:online:close".into()), phrase("关闭", "Close"))
            .variant(ButtonVariant::Ghost)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.online_open = false;
                cx.notify();
            }))
            .into_animated_element(palette, metrics, self.reduced);

        let viewport = (self.vh - 260.0).clamp(160.0, 520.0);
        // The scroll range includes the gaps between songs, never a
        // trailing gap. Use this same pitch for arrows and the thumb.
        let layout = VirtualList::new(self.online_songs.len(), 40., 2.);
        self.online_scroll.set_viewport(viewport);
        self.online_scroll.set_content(layout.total_extent());
        let list_focus = self.focus.get("hub.online.list", cx);
        let items: Vec<ListItem> = self
            .online_songs
            .iter()
            .map(|s| {
                ListItem::new(s.title.clone())
                    .secondary(s.artist.clone())
                    .trailing(clock(s.duration))
            })
            .collect();
        let list = ListControl::<Self>::new(
            ElementId::Name("hub:online:list".into()),
            items,
            self.online_scroll,
            &list_focus,
            |this, delta, _window, cx| {
                let before = this.online_scroll.offset;
                this.online_scroll.scroll_by(delta);
                if this.online_scroll.offset != before {
                    cx.notify();
                }
            },
            |this, row, _window, cx| {
                if let Some(song) = this.online_songs.get(row).cloned() {
                    this.online_sel = Some(row);
                    this.play_browsed_online(song, cx);
                }
            },
            move |this, event, _window, cx| {
                let len = this.online_songs.len();
                if len == 0 {
                    return;
                }
                let cur = this.online_sel.unwrap_or(0);
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    if let Some(song) = this.online_songs.get(cur).cloned() {
                        this.online_sel = Some(cur);
                        this.play_browsed_online(song, cx);
                    }
                    return;
                }
                let next = match event.keystroke.key.as_str() {
                    "up" => Some(cur.saturating_sub(1)),
                    "down" => Some((cur + 1).min(len - 1)),
                    "home" => Some(0),
                    "end" => Some(len - 1),
                    _ => None,
                };
                if let Some(n) = next {
                    this.online_sel = Some(n);
                    this.online_scroll
                        .scroll_to(layout.scroll_to_item(n, viewport));
                    cx.notify();
                }
            },
            |this, ratio, _window, cx| {
                let before = this.online_scroll.offset;
                this.online_scroll
                    .scroll_to(ratio * this.online_scroll.max_offset());
                if this.online_scroll.offset != before {
                    cx.notify();
                }
            },
        )
        .selected(self.online_sel)
        .reduced_motion(self.reduced)
        .size(326.0, viewport)
        .row_height(layout.item_extent, layout.gap)
        .into_element(palette, metrics, cx);
        let count = crate::i18n::tracks(self.online_songs.len());
        let show_status = !status.trim().is_empty() && (self.browsing_fm || status != count);
        let more = if self.browsing_fm { phrase("私人漫游 · 自动续播", "Personal radio · Autoplay").into() }
            else { crate::ui_format!("共 {} · 滚轮/方向键翻阅", "{} · Scroll or use arrow keys", count) };

        div()
            .id("hub:online:panel")
            .track_focus(&self.focus.get("hub.online.panel", cx))
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0b0d1047))
            .child(
                div()
                    .relative()
                    .w(px(360.0))
                    .p(px(16.0))
                    .rounded(px(RadiusScale::SHEET))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(GlassSheet::new("hub:online:material".into(), GlassTier::Popover)
                        .material_config(self.surfaces.sheet(SurfaceTarget::Settings, self.reduced))
                        .backdrop(self.surface_backdrop(false))
                        .background(palette))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .mr(px(8.))
                                    .text_size(px(14.0))
                                    .text_color(rgb(palette.text))
                                    .child(title),
                            )
                            .child(close.flex_none()),
                    )
                    .child(list)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text_muted))
                            .child(div().child(more))
                            .when(show_status, |footer| footer.child(div().child(status))),
                    ),
            )
            .into_any_element()
    }

    /* ══════════ netease login overlay ══════════ */

    pub fn render_login(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let login_mix = self.login_mix.value().clamp(0.0, 1.0);
        if !self.login_open && login_mix <= 0.005 {
            return div().into_any_element();
        }
        let palette = self.surface_palette(SurfaceTarget::Settings);
        let metrics = self.metrics();
        let close_focus = self.focus.get("hub.login.close", cx);
        let refresh_focus = self.focus.get("hub.login.refresh", cx);
        let status = self.login_status.clone();
        let confirmed = self.login_confirmed;
        let qr = self.login_qr.clone();

        let qr_el: AnyElement = if self.sources.active().is_empty() {
            let mut options=div().w_full().flex().flex_col().gap(px(7.0));
            for a in crate::music_sources::CATALOG{
                options=options.child(Button::new(ElementId::Name(format!("login:add:{}",a.id).into()),crate::ui_format!("添加{}", "Add {}",a.display_name()))
                 .variant(ButtonVariant::Secondary).on_click(cx.listener(move |s,_,_,cx|{
                    s.select_source(a.id,cx);
                    s.open_login(cx);
                 })).into_animated_element(palette, metrics, self.reduced));
            }
            options.into_any_element()
        }else if confirmed {
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(200.0))
                .h(px(200.0))
                .rounded(px(RadiusScale::TILE))
                .bg(rgba(0x1a1d220f))
                .text_size(px(15.0))
                .text_color(rgb(palette.text))
                .child(phrase("✓ 已登录", "✓ Signed in"))
                .into_any_element()
        } else {
            match qr {
                Some(img) => div()
                    .w(px(200.0))
                    .h(px(200.0))
                    .rounded(px(RadiusScale::TILE))
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .child(Image::new(img, 200.0, 200.0).with_corner_radius(RadiusScale::TILE).into_element())
                    .into_any_element(),
                None => div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(200.0))
                    .h(px(200.0))
                    .rounded(px(RadiusScale::TILE))
                    .bg(rgba(0x1a1d220f))
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_muted))
                    .child(if self.sources.waiting_for_code{phrase("二维码准备中…", "Preparing QR code…")}else{phrase("请刷新二维码", "Refresh the QR code")})
                    .into_any_element(),
            }
        };

        let close = Button::new(ElementId::Name("hub:login:close".into()), phrase("关闭", "Close"))
            .variant(ButtonVariant::Ghost)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| this.close_login(cx)))
            .into_animated_element(palette, metrics, self.reduced);
        let refresh = Button::new(ElementId::Name("hub:login:refresh".into()), if confirmed{phrase("同步歌单", "Sync playlists")}else{phrase("刷新二维码", "Refresh QR")})
            .variant(ButtonVariant::Secondary)
            .focus(&refresh_focus)
            .disabled(self.sources.sync.running())
            .on_click(cx.listener(|this, _, _, cx| this.refresh_login(cx)))
            .into_animated_element(palette, metrics, self.reduced);

        div()
            .id("hub:login:scrim")
            .when(self.login_open, |scrim| scrim.occlude())
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0b0d1000 + ((0x47 as f32 * login_mix).round() as u32)))
            .when(self.login_open, |scrim| {
                scrim.on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_login(cx);
                }))
            })
            .child(
                div()
                    .id("hub:login:card")
                    .track_focus(&self.focus.get("hub.login.panel", cx))
                    .relative()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .opacity(login_mix)
                    .w(px(if crate::i18n::wide() { 336. } else { 288. }))
                    .p(px(18.0))
                    .rounded(px(RadiusScale::SHEET))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(GlassSheet::new("hub:login:material".into(), GlassTier::Popover)
                        .material_config(self.surfaces.sheet(SurfaceTarget::Settings, self.reduced))
                        .backdrop(self.surface_backdrop(false))
                        .background(palette))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .mr(px(8.))
                                    .text_size(px(15.0))
                                    .text_color(rgb(palette.text))
                                    .child(self.sources.name()),
                            )
                            .child(close.flex_none()),
                    )
                    .child(qr_el)
                    .when_some(self.sources.sync.note(), |card, note| {
                        card.child(div().max_w_full().text_center().text_size(px(11.)).text_color(rgb(palette.text_muted)).child(note.to_owned()))
                    })
                    .child(
                        div()
                            .max_w_full()
                            .text_center()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(status),
                    )
                    .when(!self.sources.active().is_empty(),|card|card.child(div().w_full().flex().flex_wrap().justify_center().gap(px(8.0)).child(refresh.flex_none())
                        .child(Button::new("hub:login:manage".into(),phrase("管理音源", "Manage sources")).variant(ButtonVariant::Ghost)
                          .on_click(cx.listener(|s,_,w,cx|{
                              cx.stop_propagation();
                              s.close_login(cx);
                              s.execute_palette_command(command_palette::CommandId::MusicSources,w,cx);
                          })).into_animated_element(palette, metrics, self.reduced).flex_none())))
                    .when(!self.login_open, closing_sheet),
            )
            .into_any_element()
    }
}

// During the return animation the old children still participate in
// layout and may own a held activation key. Shield both halves of the
// gesture until focus returns to the source, without masking shortcuts.
fn closing_sheet(panel: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    panel
        .capture_key_down(|event, window, cx| {
            if !event.keystroke.modifiers.modified() {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
        .capture_key_up(|event, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
        .child(div().absolute().inset_0().occlude())
}

fn color_alpha(color: u32, alpha: u32) -> gpui::Rgba {
    rgba(((color & 0x00ff_ffff) << 8) | (alpha & 0xff))
}

impl AppState {
    fn toggle_settings_card(&mut self, cx: &mut Context<Self>) {
        if self.hub_page_open && self.page_owner() == Some(3) {
            self.unfocus(cx);
        } else {
            self.open_canvas_page(3, cx);
        }
    }

    fn render_settings_entity(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use forma_ui::ControlFeedback;
        let palette = self.surface_palette(SurfaceTarget::Settings);
        let metrics = self.metrics();
        let rect = self.visual_card_rect(3);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(3);
        let [_, _, page_width, page_height] = self.page_rect();
        let wide_labels = crate::i18n::wide();
        let side_nav = page_width >= if wide_labels {855.} else {780.} && page_height >= 467.;
        let margin = if side_nav { (page_width * 0.045).clamp(30.,64.) } else if page_width < 480. {14.} else {23.};
        let content_width = (page_width - 2. * margin).clamp(1.0, 1090.);
        let rail_w = if wide_labels {162.} else {144.};
        let body_x = if side_nav { rail_w + (content_width * 0.044).clamp(26.,56.) } else {0.};
        let body_width = content_width - body_x;
        let page_inset = (page_width - content_width) * 0.5;
        let inset = lerp((w * 0.06).clamp(8.0, 22.0), page_inset, page);
        let (bar_w, bar_h) = if page > 0.0 {
            let (_, zoom) = self.page_return_pose();
            let [_, _, width, height] = self.hub_layout(self.hub_canvas.viewport).cards[3];
            (width * zoom, height * zoom)
        } else {
            (w, h)
        };
        let bar_title = (bar_w * 0.07).clamp(11.0, 20.0);
        let compact = content_width < 640. || page_height < 380.;
        let title_size = lerp(bar_title, if compact { 18. } else if side_nav { 20. } else { 22. }, page);
        let header_h = (title_size * 1.35).max(36. * page);
        let header_y = lerp(((bar_h - bar_title * 1.35) * 0.5).max(0.0), if compact { 7. } else if side_nav { 24. } else { 14. }, page);
        let reveal = smooth_progress(page, 0.22, 0.92);
        let focus = self.focus.get("hub:settings:header", cx);
        let expanded = reveal > 0.;
        let separate = expanded && side_nav;
        let reset = expanded && self.settings_section == 1 && self.tuning_console("hub", body_width);
        let motion = ReliefMotion::default();
        let caption = div().flex().items_center().min_w_0().gap(px(9.))
            .when(!expanded, |d| d.w_full().justify_between())
            .child(div().flex().items_center().min_w_0().gap(px(8.))
                .child(Icon::builtin(IconKind::Settings, title_size, palette.text)
                    .relief(motion.clone(), palette).into_element())
                .child(div().min_w_0().text_size(px(title_size)).font_weight(FontWeight::SEMIBOLD)
                    .child(motion.lettering(phrase("设置", "Settings"), palette.text, palette))))
            .child(div().flex_none().flex().items_center().text_size(px(12.))
                .when(!expanded, |d| {
                    let theme = if self.theme_light { phrase("暖白", "Warm white") } else { phrase("深色", "Dark") };
                    d.child(motion.lettering(theme, palette.text_muted, palette))
                })
                .when(expanded, |d| d.opacity(reveal).child(Icon::builtin(IconKind::ChevronUp, 14., palette.text_muted)
                    .relief(motion.clone(), palette).into_element())));
        let header_key = div().id("hub:settings:header").relative().flex().items_center()
            .h_full().min_w_0().cursor_pointer().role(gpui::Role::Button)
            .when(!expanded, |d| d.w_full().justify_between())
            .aria_label(if self.hub_page_open && self.page_owner() == Some(3) { phrase("收起设置", "Collapse settings") } else { phrase("展开设置", "Expand settings") })
            .track_focus(&focus.clone().tab_stop(true)).tab_index(0).rounded(px(RadiusScale::CONTROL))
            .focus_visible(move |style| style.border_1().border_color(rgb(palette.focus_ring)))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus.focus(window, cx);
                cx.stop_propagation();
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    window.prevent_default();
                    if event.is_held { return; }
                    this.toggle_settings_card(cx);
                    if this.hub_page_open {this.focus.get("prefs.nav",cx).focus(window,cx);} else {this.hub_focus.focus(window,cx);}
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.toggle_settings_card(cx);
                if !this.hub_page_open { this.hub_focus.focus(window, cx); }
            }))
            .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, motion.clone())
            .child(motion.wrap(caption));
        let header = div().absolute().top(px(header_y)).left(px(inset)).right(px(inset))
            .h(px(header_h)).flex().items_center().justify_between()
            .child(div().h_full().min_w_0().flex().items_center()
                .when(separate, |d| d.flex_none().w(px(body_x)))
                .when(!expanded, |d| d.w_full())
                .child(header_key))
            .when(separate, |d| d.child(
                div().flex_1().min_w_0().truncate().opacity(reveal)
                    .text_size(px(24.)).line_height(px(34.)).font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if palette.is_dark() {palette.text} else {0x393732})).child(self.settings_title())))
            .when(reset, |d| d.child(div().flex_none().pr(px(18.)).opacity(reveal)
                .child(self.eq_reset_button("hub", true, cx))));
        let mut frame = self.canvas_frame(3, rect, cx).child(header);
        if reveal > 0.0 {
            // Always reserve a separate horizontal row when the rail folds.
            // Long localised titles must never compete with the first tab.
            let nav_y = header_y + header_h + if side_nav {20.} else {3.};
            let top = if side_nav {nav_y} else {nav_y + 44.};
            let details_height = (page_height - top).max(1.);
            let nav = if side_nav {self.settings_sidebar(rail_w,cx)} else {self.settings_nav(content_width,cx)};
            frame = frame.child(div().absolute().top(px(nav_y)).left(px(inset))
                .occlude().opacity(reveal).child(nav));
            let details=self.render_settings_body(body_width,details_height,palette,metrics,window,cx);
            frame = frame.child(div().absolute().top(px(top)).bottom_0().left(px(inset + body_x)).right_0()
                .overflow_hidden().opacity(reveal)
                .child(div().w(px(body_width)).h(px(details_height)).child(details))
                .child(forma_ui::scroll_hint(self.settings_scroll(), palette)
                    .bottom(px(16.)).left(px(body_width + 7.))));
        }
        frame.into_any_element()
    }

    pub(crate) fn render_output_settings(
        &mut self, prefix: &'static str, width: f32,
        details: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>,
    ) -> AnyElement {
        use forma_ui::{ControlFeedback, ReliefKind, ReliefMotion};
        use forma_audio::OutputMode;
        use crate::i18n::Language;
        let palette = self.surface_palette(SurfaceTarget::Settings);
        let metrics = self.metrics();
        let compact = width < 440.;
        let edge = if compact {8.} else {16.};
        // The two rows share a pitch and right edge, including when a
        // change of output mode makes the converter row appear again.
        let key_width = match crate::i18n::current() {
            Language::Chinese | Language::Japanese => 105.,
            Language::English => 130.,
            Language::German => 154.,
        };
        let console = self.tuning_console(prefix, width)
            && (crate::i18n::current() != Language::German || width >= 640.);
        let output_keys = |tabs: Tabs<Self>| {
            let tabs = tabs.variant(TabsVariant::Segmented).reduced_motion(self.reduced);
            if console { tabs.key_size(key_width, 42.) } else { tabs.fit_content() }
        };
        let selection = if self.audio_output.requires_exclusive() { 2 }
            else { usize::from(self.audio_output.mode == OutputMode::Exclusive) };
        let modes = output_keys(Tabs::new(ElementId::Name(format!("{prefix}:output:modes").into()), vec![phrase("共享", "Shared").into(), phrase("独占优先", "Prefer exclusive").into(), phrase("严格独占", "Exclusive only").into()],
            selection, &self.focus.get(format!("{prefix}.output.modes"), cx),
            |this: &mut Self, index, _, cx| {
                let mode = if index == 0 { OutputMode::Shared } else { OutputMode::Exclusive };
                if this.audio_output.mode != mode || this.audio_output.strict_exclusive != (index == 2) {
                    this.audio_output.mode = mode;
                    this.audio_output.strict_exclusive = index == 2;
                    this.apply_audio_output(cx);
                }
            })).into_element(palette, metrics, cx);
        let converter = (self.audio_output.mode == OutputMode::Shared).then(|| {
            output_keys(Tabs::new(ElementId::Name(format!("{prefix}:output:converter").into()), vec![phrase("系统转换", "System").into(), "Forma Sinc".into()],
                usize::from(self.audio_output.app_resample), &self.focus.get(format!("{prefix}.output.converter"), cx),
                |this: &mut Self, index, _, cx| {
                    if this.audio_output.app_resample != (index == 1) {
                        this.audio_output.app_resample = index == 1;
                        this.save_settings();
                        this.engine.configure_output(this.audio_output.clone());
                        cx.notify();
                    }
                })).into_element(palette, metrics, cx)
        });
        let report = Button::new("hub:output:report".into(), phrase("导出诊断", "Export report"))
            .variant(ButtonVariant::Recessed).focus(&self.focus.get(format!("{prefix}:output:report"), cx))
            .on_click(cx.listener(|s, _, window, cx| s.export_audio_diagnostics(window, cx)))
            .into_animated_element(palette, metrics, self.reduced);
        let retry = (self.snap.output_error.is_some() && !self.snap.output_reconnecting
            && !self.snap.playing && !self.snap.track.as_os_str().is_empty()).then(|| {
            Button::new("hub:output:retry".into(), phrase("重试播放", "Retry playback"))
                .variant(ButtonVariant::Tinted).focus(&self.focus.get(format!("{prefix}:output:retry"), cx))
                .on_click(cx.listener(|s, _, _, cx| {
                    let live = s.engine.snapshot();
                    if live.output_error.is_some() && !live.playing && !live.output_reconnecting
                        && s.snapshot_matches_track(&live) {
                        s.engine.configure_output(s.audio_output.clone());
                        s.engine.command(forma_audio::Command::Resume);
                        cx.notify();
                    }
                })).into_animated_element(palette, metrics, self.reduced)
        });
        let refresh_focus = self.focus.get(format!("{prefix}:output:refresh"), cx);
        let refresh = Button::new("hub:output:refresh".into(), if self.output_list_loading { phrase("刷新中…", "Refreshing…") } else { phrase("刷新设备", "Refresh devices") })
            .leading_icon(IconSource::builtin(IconKind::Refresh), 14.)
            .variant(ButtonVariant::Primary).focus(&refresh_focus)
            .disabled(self.output_list_loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh_output_devices(cx)))
            .into_animated_element(palette, metrics, self.reduced);
        let default_id = self.output_list.as_ref().and_then(|list| list.default_id.as_deref());
        let devices = std::iter::once((None, phrase("跟随系统默认", "Use system default").to_owned())).chain(
            self.output_list.iter().flat_map(|list| &list.devices)
                .map(|device| (Some(device.id.clone()), device.name.clone())));
        let mut list = div().id(ElementId::Name(format!("{prefix}:output:devices").into()))
            .relative().w_full().flex_none().flex().flex_col().p(px(6.))
            .role(gpui::Role::RadioGroup).aria_label(phrase("输出设备", "Output device"))
            .child(forma_ui::instrument_panel(palette, 18., self.surfaces.get(SurfaceTarget::Settings)));
        let default_name = self.output_list.as_ref().and_then(|list| {
            list.devices.iter().find(|dev| Some(dev.id.as_str()) == default_id).map(|dev| dev.name.clone())
        });
        for (index, (id, name)) in devices.enumerate() {
            // The display order may change on refresh or device hotplug.
            let key = format!("{prefix}:output:device:{id:?}");
            let focus = self.focus.get(&key, cx);
            let selected = self.audio_output.device_id == id;
            let is_default = id.is_some() && id.as_deref() == default_id;
            let system = id.is_none();
            let subtitle = if system {default_name.clone()}
                else if is_default {Some(phrase("系统默认", "System default").to_string())}
                else {None};
            let label = if is_default { crate::ui_format!("{name}，系统默认", "{name}, system default") } else { name.clone() };
            let icon = if system {IconKind::MiniPlayer} else {IconKind::VolumeHigh};
            let ink = if selected {palette.accent} else {palette.text_muted};
            let motion = ReliefMotion::default();
            let content = div()
                .w_full().min_w_0().flex().items_center().gap(px(13.))
                .child(Icon::builtin(icon, 20., ink).relief(motion.clone(), palette).into_element())
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                    .child(div().text_size(px(14.)).line_height(px(19.))
                        .font_weight(if selected {FontWeight::SEMIBOLD} else {FontWeight::NORMAL})
                        .text_color(rgb(if selected {palette.text} else {palette.text_muted}))
                        .child(name))
                    .when_some(subtitle, |d, info| d.child(div().truncate().text_size(px(12.))
                        .line_height(px(16.)).text_color(rgb(palette.text_muted)).child(info))))
                .child(div().flex_none().size(px(18.)).when(selected, |d| d.child(
                    Icon::builtin(IconKind::Check, 18., palette.accent)
                        .relief(motion.clone(), palette).into_element())));
            if index != 0 {
                list = list.child(div().flex_none().h(px(1.)).ml(px(edge + 34.)).mr(px(edge))
                    .bg(color_alpha(palette.text, 19)));
            }
            list = list.child(self.settings_focus_row(prefix,&key,cx).child(
                div()
                    .id(ElementId::Name(key.into()))
                    .relative().w_full().min_h(px(if compact {44.} else {55.}))
                    .flex_none().px(px(edge)).py(px(if compact {5.} else {8.}))
                    .flex().items_center()
                    .role(gpui::Role::RadioButton).aria_label(label)
                    .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                    .relief_feedback(palette, selected, self.reduced, ReliefKind::Inscription, motion.clone())
                    .rounded(px(12.)).border_1().border_color(rgba(0))
                    .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                    .track_focus(&focus.tab_stop(true)).tab_index(0).cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.audio_output.device_id != id || !this.snap.output_open {
                            this.select_output_device(id.clone(), cx);
                        }
                    }))
                    .child(motion.wrap(content))),
            );
        }
        let status = if self.snap.output_reconnecting {
            Some(phrase("正在重新连接音频输出…", "Reconnecting audio output…").to_owned())
        } else if let Some(error) = &self.snap.output_error {
            Some(signal::device_issue(error))
        } else if self.output_list_error.is_some() {
            Some(phrase("设备列表读取失败，请刷新设备重试。", "Couldn’t load devices. Refresh to try again.").to_owned())
        } else if self.snap.output_open && self.snap.mode == OutputMode::Shared && self.snap.route.exclusive_error.is_some() {
            Some(phrase("独占协商失败，已回退共享", "Exclusive mode unavailable. Switched to shared.").to_owned())
        } else {
            None
        };
        let (label, endpoint) = self.output_endpoint();
        let option_row = |title: &'static str, tabs: gpui::Stateful<gpui::Div>, min_w:f32| {
            let stack = width < min_w;
            div().w_full().min_w_0().flex_none().px(px(edge)).flex().gap(px(8.))
                .when(stack,|d|d.flex_col().items_start())
                .when(!stack,|d|d.items_center().justify_between().min_h(px(if console {50.} else {42.})))
                .child(div().flex_none().text_size(px(if console {15.} else {14.}))
                    .font_weight(if console {FontWeight::NORMAL} else {FontWeight::MEDIUM})
                    .text_color(rgb(palette.text)).child(title))
                .child(tabs.aria_label(title).min_w_0().max_w_full())
        };
        div().w_full().flex().flex_col().gap(px(if compact {9.} else {13.}))
            .child(self.settings_focus_row(prefix,"output-header",cx).child(div().w_full().flex().items_center().flex_wrap().gap(px(6.))
                .child(div().flex_1().min_w(px(100.)).pl(px(edge))
                    .text_size(px(12.)).text_color(rgb(palette.text_muted)).child(format!("{label} · {endpoint}")))
                .child(refresh)))
            .when_some(status, |panel, message| panel.child(
                div().flex().items_center().gap(px(8.)).w_full().px(px(edge))
                    .child(div().min_w_0().flex_1().text_size(px(12.)).text_color(rgb(palette.text)).child(message))
                    .children(retry)))
            .child(list)
            .child(self.settings_focus_row(prefix,"output-modes",cx).child(option_row(phrase("输出模式","Output mode"),modes,if crate::i18n::wide(){522.}else{368.})))
            .when_some(converter, |panel, tabs| panel.child(self.settings_focus_row(prefix,"output-sinc",cx).child(option_row(
                phrase("共享重采样","Shared resampling"), tabs, if crate::i18n::wide(){505.}else{325.}))))
            .child(self.settings_focus_row(prefix,"output-actions",cx).child(div().w_full().flex().flex_wrap().items_center().gap(px(5.)).pl(px((edge-8.).max(0.)))
                .child(details).child(report)))
            .into_any_element()
    }
}

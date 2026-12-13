//! Spatial hub: a shared canvas with a spring camera and whole-card expansion.
//!
//! Card click #1 focuses (camera follow, others dim). Click #2 on the focused
//! card opens its room: the whole card glides to the left slot while the panel
//! unfolds to the right in the same space. On return the expanded card lands in
//! place immediately; the other three fly back in from outside the viewport.

use forma_ui::{
    Button, ButtonVariant, Chip, ChipGroup, ChipSelection,
    ControlMetrics, ControlPalette, Dialog, Icon, IconKind, IconSource, Image, ListControl,
    ListItem, PillSwitch, TabLeading, CONTINUOUS_RECT_SMOOTHNESS, GlassSheet,
    GlassTier, MotionValue, RadiusScale, SurfaceMaterial, SurfaceMaterialConfig,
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
use crate::state::{AppState, QueueTrack};
use crate::surface_preferences::SurfaceTarget;
use crate::visual::{clock, db_from_linear, meter_ratio, EqCurve, Goniometer, PlayingBars, Spectrum};

#[cfg(all(windows, test))]
mod native_preview;

pub const SPACE_INSET: f32 = 16.0;

const FILTER_HEIGHT: f32 = 27.;
const FILTER_RADIUS: f32 = FILTER_HEIGHT * 0.5;

pub(crate) fn collection_filter_chip(
    id: String, label: &str, selected: bool, compact_tabs: bool, palette: ControlPalette,
) -> gpui::Stateful<gpui::Div> {
    let elev = palette.elevation();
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
        .bg(rgba(if selected { elev.cap_bg } else { elev.well_bg }))
        .border_1()
        .border_color(rgba(if selected { elev.cap_border } else { elev.hairline }))
        .text_size(px(11.5))
        .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
        .text_color(rgb(if selected { palette.text } else { palette.glass_text_muted() }))
        .hover(move |s| s.bg(rgba(if selected { elev.cap_hover } else { elev.well_hover })))
        .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(label.to_owned())
}

#[test]
fn library_filters_have_semicircular_ends() {
    assert_eq!(FILTER_RADIUS * 2., FILTER_HEIGHT);
}

// Keep the same outer corners until a shrinking card no longer has room.
fn canvas_card_radius(width: f32, height: f32) -> f32 {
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
pub const BAR_GAP: f32 = 8.0;
/// World rectangles for the queue, library, playback, settings, recommendations and search.
pub const ENTITY_COUNT: usize = 6;
const RECOMMENDATIONS: usize = 4;
const SEARCH: usize = 5;
pub(crate) const SEARCH_CARD_FOCUS: &str = "hub.search.card";
pub(crate) const LIBRARY_SEARCH_FOCUS: &str = "hub:library:search";
const OVERVIEW_CENTER: [f32; 2] = [0.0, 0.0];

mod album_transition;
mod command_palette;
mod collection_layout;
use collection_layout::{CollectionLayout, DetailLayout};
pub(crate) mod navigation;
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

const TRACK_ROW_HEIGHT: f32 = 39.0;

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
        let span = self.to_reveal - self.from_reveal;
        let progress = if span.abs() < 1e-4 {
            1.0
        } else {
            (reveal - self.from_reveal) / span
        };
        self.cards[index].sample(progress)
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

fn online_quality_label(quality: netease::Quality) -> &'static str {
    ONLINE_QUALITIES.iter().find(|(choice, _)| *choice == quality).map_or("高", |(_, label)| *label)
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
        ("Hi-Res 母带精选", "高于 CD 规格的无损或 DSD", |t| t.is_hires(), true, true),
        ("超高采样 96kHz+", "96 kHz 及以上高采样母带", |t| t.spec.sample_rate >= 96_000, true, true),
        ("纯无损曲库", "FLAC / WAV / ALAC / DSD", |t| t.lossless, false, true),
        ("DSD 原生精选", "DSF / DFF 1-bit 高频流", |t| t.spec.codec.starts_with("DSD"), true, true),
        ("CUE 整轨分轨", "自动解析 .cue 分轨镜像", |t| t.cue_start.is_some(), false, true),
        ("已校准 ReplayGain", "含音轨/专辑响度与峰值标签", |t| t.rg_track_gain.is_some() || t.rg_album_gain.is_some(), false, false),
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
        0 => ("HR", 0x3f2d6e, 0x1b1430, "将 24-bit、96kHz+ 或 DSD 母带文件放入曲库即可自动收录"),
        1 => ("96K+", 0x1d4e66, 0x102736, "将 96 kHz 及以上高采样音轨放入曲库即可自动收录"),
        2 => ("LOSSLESS", 0x1b4d3e, 0x0f2922, "支持 FLAC / WAV / ALAC / DSF / DFF 等无损格式"),
        3 => ("DSD", 0x5c2b50, 0x2a1426, "将 .dsf 或 .dff 1-bit 母带文件放入曲库即可自动收录"),
        4 => ("CUE", 0x614422, 0x2c1f0f, "将整轨镜像（FLAC/WAV/APE）与同名 .cue 放入同一目录即可自动分轨"),
        _ => ("RG", 0x2c405c, 0x141f2e, "扫描带有 REPLAYGAIN_* 响度标签的音频后自动归集"),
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
    for (i, t) in tracks.iter().enumerate() {
        let group_owner = t.online_album_id.as_deref().or(t.album_artist.as_deref());
        let key = (t.album.as_str(), group_owner);
        let index = *groups.entry(key).or_insert_with(|| {
            let index = out.len();
            out.push(AlbumGroup {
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
    if snap.output_reconnecting {
        return "正在重新连接音频输出…".into();
    }
    if let Some(error) = &snap.output_error {
        return format!("输出中断 · {error}");
    }
    if !snap.output_open {
        return "等待打开输出设备".into();
    }
    if snap.bit_perfect {
        format!(
            "bit-perfect · {} → 环形缓冲 {:.2} s → WASAPI 独占 {} kHz / {} bit",
            snap.spec.codec,
            snap.buffered,
            rate_khz(snap.output_rate),
            snap.output_bits
        )
    } else if snap.mode == forma_audio::OutputMode::Exclusive {
        let why = if snap.volume < 0.999 {
            "数字音量"
        } else if !snap.exact_pcm {
            "源流不具备可确认的整数 PCM 精度"
        } else if snap.output_bits < snap.spec.bit_depth {
            "位深受限"
        } else if snap.resampled || snap.output_rate != snap.spec.sample_rate {
            "采样率转换"
        } else {
            "未直通"
        };
        format!(
            "WASAPI 独占（{}）· {} → {} kHz / {} bit",
            why,
            snap.spec.codec,
            rate_khz(snap.output_rate),
            snap.output_bits
        )
    } else {
        let how = if snap.resampled {
            "应用重采样"
        } else if snap.route.mix_format.is_some_and(|(rate, _)| rate != snap.output_rate) {
            "Windows 重采样"
        } else {
            "系统混音"
        };
        let mix = snap.route.mix_format.map(|(rate, _)| rate_khz(rate));
        format!(
            "WASAPI 共享（{}，非 bit-perfect）· {} → {} kHz",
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
        LibKind::Songs => "歌曲",
        LibKind::Albums => "专辑",
        LibKind::Artists => "歌手",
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
        self.workspace_motion.apply(HubLayout::for_viewport_with(
            viewport, self.workspace_preset, &self.workspace_layout,
        ))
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
        let page_changed = page_target != self.page_mix.target();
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
        for motion in [&mut self.page_mix, &mut self.pl_mix, &mut self.lyrics_mix, &mut self.recommendation_mix] {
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
                            cards: std::array::from_fn(|index| {
                                let to = if index == 2 && self.play_morph.is_some() {
                                    old_cards[index]
                                } else {
                                    match (page_target > 0.0, index == owner) {
                                        (true, true) => self.page_rect(),
                                        (true, false) => old_cards[index],
                                        (false, _) => self.projected_card_at_camera_target(index),
                                    }
                                };
                                forma_ui::AnchoredRectMorph::new(old_cards[index], to)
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
                && ((self.hub_page_open && self.page_owner() == Some(2))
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
        if self.page_owner() == Some(index) { self.page_progress() } else { 0.0 }
    }

    /// Stable content side for cards whose inner layout should not interpolate
    /// between overview and page grids.
    fn card_page_state(&self, index: usize) -> f32 {
        if self.hub_page_open && self.page_owner() == Some(index) {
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
        match self.page_owner() {
            Some(o) if o != i => 1.0 - smooth_progress(self.page_progress(), 0.0, 0.52),
            _ => 1.0,
        }
    }

    pub(crate) fn focus_entity(&mut self, i: usize, cx: &mut Context<Self>) {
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

    fn open_canvas_page(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.hub_page_open && self.page_owner() == Some(index) {
            return;
        }
        if self.page_owner() == Some(2) && index != 2 && self.page_progress() > 0.001 {
            self.play_closing = true;
        }
        if index == 2 {
            self.play_closing = false;
        } else {
            self.play_return = None;
        }
        self.remember_page_origin(index);
        if index == 3 {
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
        if self.page_owner() == Some(2)
            && let Some(mut route) = self.play_return.take()
            && let Some(origin) = route.resume
        {
            if let Some(album) = route.album.as_mut()
                && (album.song != self.stage_song_id() || self.lyrics_view)
            {
                album.artwork = None;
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

    fn player_showing_lyrics(&self) -> bool {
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
                AlbumTransition::new(self.stage_song_id(), art)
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
            1 if self.collection_expanded_scroll_ready() => self.hub_shelf_scroll.clone(),
            1 if self.collection_compact_scroll_ready() => self.hub_compact_shelf_scroll.clone(),
            3 if self.hub_page_open
                && self.page_owner() == Some(3)
                && self.page_mix.is_settled() =>
            {
                self.hub_settings_scroll.clone()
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

    pub fn render_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let exps = self.hub_stack.clone();
        let capture_zoom = cx.listener(|this, event: &ScrollEvent, _, cx| {
            if this.search_open || this.search_mix.value() > 0.0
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
            .w_full()
            .flex_1()
            .min_h(px(160.0))
            .rounded(px(RadiusScale::CHIP))
            .overflow_hidden()
            .track_focus(&self.hub_focus)
            .child(zoom_capture)
            .focus(move |s| s.border_color(rgba(0x1a1d2226)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _window, cx| {
                let key = ev.keystroke.key.as_str();
                if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("k") {
                    cx.stop_propagation();
                    this.open_search(cx);
                    return;
                }
                if ev.keystroke.modifiers.control
                    && ev.keystroke.modifiers.shift
                    && key.eq_ignore_ascii_case("l")
                    && this.desktop_lyrics.is_some()
                {
                    cx.stop_propagation();
                    let next = !this.desktop_lyrics_locked;
                    this.set_desktop_lyrics_locked(next, cx);
                    return;
                }
                if this.search_open && key == "escape" {
                    this.close_search(cx);
                    return;
                }
                this.hub_key(key, cx);
                if matches!(key, "escape" | "backspace") { cx.stop_propagation(); }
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
            .flex_col()
            .gap(px(BAR_GAP))
            .p(px(SPACE_INSET))
            .size_full()
            .on_drop(cx.listener(
                |this, paths: &gpui::ExternalPaths, _window, cx| {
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
            let visible = self.workspace_motion.opacity(index, self.entity_visible(index)) > 0.001
                || self.page_owner() == Some(index);
            if !visible || self.entity_fade(index) <= 0.0 {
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
            cards.push(div().absolute().left(px(x)).top(px(y)).w(px(width)).h(px(height))
                .opacity(self.canvas_card_opacity(index))
                .child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                    forma_ui::paint_surface_shadow(window, bounds, radius, material, palette);
                }).absolute().inset_0()).into_any_element());
            cards.push(match index {
                0 => self.render_queue_entity(cx),
                1 => self.render_collection_entity(cx),
                2 => self.render_play_entity(window, cx),
                3 => self.render_settings_entity(cx),
                RECOMMENDATIONS => self.render_recommendations_entity(cx),
                SEARCH => self.render_search_card(cx),
                _ => unreachable!("known canvas card"),
            });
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
        self.hub_play_handoff.as_ref()?.album.as_ref().filter(|a| a.artwork.is_some())
    }

    pub(crate) fn displayed_art_light(&self) -> [u32; 3] {
        self.palette_motion.values()
    }

    fn canvas_card_opacity(&self, index: usize) -> f32 {
        let visibility = if self.page_owner() == Some(index) { 1.0 } else {
            self.workspace_motion.opacity(index, self.entity_visible(index))
        };
        let opacity = visibility * self.hub_in[index].value().clamp(0.0, 1.0) * self.entity_fade(index);
        if index == SEARCH && !self.search_from_library {
            opacity * search_handoff_opacities(self.search_mix.value()).0
        } else {
            opacity
        }
    }

    fn canvas_frame(
        &self, index: usize, rect: [f32; 4], cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let [x, y, width, height] = rect;
        let reveal = self.card_page_progress(index);
        let palette = self.palette();
        let backdrop = self.surface_backdrop(false).cloned();
        let target = SurfaceTarget::CARDS[index];
        let mut material = SurfaceMaterialConfig::new(self.surfaces.get(target));
        if matches!(target, SurfaceTarget::Settings | SurfaceTarget::Recommendations) {
            material = material.with_optics_intensity(0.45);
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
            .child(GlassSheet::new(ElementId::named_usize("hub:card:material", index), GlassTier::Card)
                .radius(canvas_card_radius(width, height))
                .material_config(material.without_shadow())
                .backdrop(backdrop.as_ref())
                .background(palette))
            .when(matches!(material.material, SurfaceMaterial::DichroicOpal | SurfaceMaterial::PrismLiquid), |card| {
                card.on_mouse_move(cx.listener(|_, _: &MouseMoveEvent, _, cx| cx.notify()))
            })
    }

    pub(crate) fn active_play_cover(&self) -> Option<std::sync::Arc<gpui::RenderImage>> {
        if self.pending_online.is_some()
            || self.now_online.is_some()
            || self.online_queue.get(self.online_queue_pos).is_some()
        {
            self.online_covers.get("now").cloned()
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
        let (label, glyph) = if to_lyrics { ("歌词", IconKind::Lyrics) } else { ("封面", IconKind::Disc) };
        let id = if expanded { "hub:player:face" } else { "hub:player:lyrics" };
        let button = Button::new(id.into(), label).pill()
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
            .into_element(
                if expanded && self.lyrics_view { self.stage_backdrop_mode.lyric_palette(self.palette()) }
                else { self.palette() },
                self.metrics(),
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
                let background_opacity = if self.stage_backdrop_mode.is_kinetic() {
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
        Self::cover_finish(cover, size, cover_corner_radius(size), rgba(palette.elevation().well_bg).into(), palette)
            .into_any_element()
    }

    pub(crate) fn cover_finish(
        cover: Option<std::sync::Arc<gpui::RenderImage>>,
        side: f32,
        radius: f32,
        placeholder: gpui::Background,
        palette: ControlPalette,
    ) -> gpui::Div {
        let missing = cover.as_ref().is_none_or(|image| image.frame_count() == 0);
        div().relative().size(px(side)).flex_none().child(
            gpui::canvas(|_, _, _| (), move |bounds, (), window, _| {
                if let Some(cover) = cover.filter(|image| image.frame_count() > 0) {
                    let image_bounds = gpui::ObjectFit::Cover.get_bounds(bounds, cover.size(0));
                    let _ = paint_squircle_image(window, bounds, image_bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, cover);
                } else {
                    forma_ui::paint_squircle_fill(window, bounds, radius, CONTINUOUS_RECT_SMOOTHNESS, placeholder);
                }
            }).absolute().inset_0(),
        ).when(missing, |cover| {
            cover.child(div().absolute().inset_0().flex().items_center().justify_center()
                .child(Icon::new(IconSource::builtin(IconKind::Disc), (side * 0.44).min(148.0), palette.text_muted)
                    .alpha(0.52).into_element()))
        })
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

    fn render_collection_content(
        &mut self,
        w: f32,
        h: f32,
        page: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let detail = if self.hub_album.is_some() { self.pl_mix.value().clamp(0.0, 1.0) } else { 0.0 };
        let expanded_bar = page > 0.5;
        let [_, _, page_w, page_h] = self.page_rect();
        let layout = CollectionLayout::new(w, h, page_h, page, detail);
        let expanded = CollectionLayout::new(page_w, page_h, page_h, 1.0, 0.0);
        let opened = CollectionLayout::new(page_w, page_h, page_h, 1.0, 1.0);
        let drawer_layout = DetailLayout::new(opened.shelf_width, opened.shelf_height);
        let grid = expanded.page_grid();
        let show_controls = expanded_bar && layout.controls > 0.01;

        struct ShelfTile {
            title: String,
            sub: String,
            meta: String,
            badge: Option<&'static str>,
            indices: Vec<usize>,
            disc_count: usize,
            is_folder: bool,
            is_favorites: bool,
            local_playlist_id: Option<String>,
            smart_idx: Option<usize>,
            empty_hint: &'static str,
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

        let active_view = if expanded_bar {
            self.collection_view
        } else {
            CollectionView::Albums
        };
        let has_filters = expanded_bar
            && (self.quality_filter != QualityFilter::All
                || self.codec_filter.is_some()
                || self.rate_filter.is_some());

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
                        "未命名专辑".to_owned()
                    } else {
                        album.title.clone()
                    };
                    let mut meta_parts = Vec::new();
                    if let Some(year) = album.published.and_then(release_year) {
                        meta_parts.push(year.to_string());
                    }
                    if album.disc_count > 1 {
                        meta_parts.push(format!("{} 碟", album.disc_count));
                    }
                    meta_parts.push(format!("{} 首", indices.len()));
                    let badge = if album.hires {
                        Some("Hi-Res")
                    } else if album.lossless {
                        Some("无损")
                    } else {
                        None
                    };
                    Some(ShelfTile {
                        title,
                        sub: album.artist.clone(),
                        meta: meta_parts.join(" · "),
                        badge,
                        indices,
                        disc_count: album.disc_count,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: "当前专辑暂无匹配曲目",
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
                        title: if artist.name.trim().is_empty() { "未知歌手".to_owned() } else { artist.name.clone() },
                        sub: format!("{} 张专辑", artist.albums.len()),
                        meta: format!("{} 首", indices.len()),
                        badge: if hires { Some("Hi-Res") } else if lossless { Some("无损") } else { None },
                        indices,
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: "当前艺术家暂无匹配曲目",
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
                        Some("无损")
                    } else {
                        None
                    };
                    Some(ShelfTile {
                        title: folder.name.clone(),
                        sub: folder.path.display().to_string(),
                        meta: format!("{} · {} 首", folder.codec, indices.len()),
                        badge,
                        indices,
                        disc_count: 1,
                        is_folder: true,
                        is_favorites: false,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: "当前文件夹暂无匹配曲目",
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
                        title: "我喜欢的音乐".to_owned(),
                        sub: "本地喜爱收藏".to_owned(),
                        meta: format!("{} 首", fav_indices.len()),
                        badge: if hires {
                            Some("Hi-Res")
                        } else if lossless {
                            Some("无损")
                        } else {
                            None
                        },
                        indices: fav_indices,
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: true,
                        local_playlist_id: None,
                        smart_idx: None,
                        empty_hint: "在曲目行或底部播放栏点击心形图标即可收藏到这里",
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
                        sub: "本地自建歌单".to_owned(),
                        meta: format!("{} 首", indices.len()),
                        badge: if hires {
                            Some("Hi-Res")
                        } else if lossless {
                            Some("无损")
                        } else {
                            None
                        },
                        indices,
                        disc_count: 1,
                        is_folder: false,
                        is_favorites: false,
                        local_playlist_id: Some(pl.id.clone()),
                        smart_idx: None,
                        empty_hint: "在任意本地曲目行点击歌单图标即可添加曲目到此歌单",
                    });
                }
                tiles
            }
            CollectionView::SmartPlaylists => smart_playlists(&self.tracks)
                .into_iter()
                .enumerate()
                .filter_map(|(idx, (name, desc, raw_indices, hires, lossless))| {
                    let indices: Vec<usize> = if has_filters {
                        raw_indices.into_iter().filter(|&ti| matches_track(ti)).collect()
                    } else {
                        raw_indices
                    };
                    if indices.is_empty() && has_filters {
                        return None;
                    }
                    let empty_hint = smart_playlist_style(idx).3;
                    Some(ShelfTile {
                        title: name.to_owned(),
                        sub: desc.to_owned(),
                        meta: format!("{} 首", indices.len()),
                        badge: if !indices.is_empty() && hires {
                            Some("Hi-Res")
                        } else if !indices.is_empty() && lossless {
                            Some("无损")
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
                    })
                })
                .collect(),
        };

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
        for (i, item) in items.iter().enumerate() {
            let shelf_y = tile_y(i);
            if shelf_y > visible_bottom {
                break;
            }
            if shelf_y + row_pitch < visible_top {
                continue;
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
            let cover = self.album_cover_of(&item.indices);
            let selected = self.hub_album == Some(i) && !self.hub_detail_closing;
            let title = item.title.as_str();
            let artwork_el: AnyElement = if item.is_favorites && cover.is_none() {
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
                                    .child(if item.indices.is_empty() { "待收录" } else { "智能规则" }),
                            )
                        })
                        .into_any_element()
                }
            } else {
                Self::collection_artwork(cover, size, palette)
            };
            let badge_el = item.badge.filter(|_| page > 0.55 && !grid.list && size >= 96.0).map(|tag| {
                let bg = if tag == "Hi-Res" { palette.accent } else { palette.card };
                let fg = if tag == "Hi-Res" { 0xffffff } else { palette.text };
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
                .child(div().w_full().truncate().text_size(px(if list { 14.0 } else { (size * 0.11).clamp(10.0, 14.0) }))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if selected { palette.accent } else { palette.text })).child(title.to_owned()))
                .child(div().w_full().truncate().text_size(px(11.0))
                    .opacity(if list { 1.0 } else { ((size - 68.0) / 24.0).clamp(0.0, 1.0) })
                    .text_color(rgb(palette.text_muted)).child(item.sub.clone()))
                .child(div().w_full().overflow_hidden().truncate()
                    .h(px(meta_h * page)).opacity(page)
                    .text_size(px(10.5)).text_color(rgb(palette.text_muted))
                    .child(item.meta.clone()));
            shelf = shelf.child(
                div().id(ElementId::Name(format!("hub:album:{i}").into()))
                    .absolute().left(px(left)).top(px(top)).w(px(tile_width)).min_w_0().flex_none().flex()
                    .when(list, |d| d.items_center().gap(px(12.0)))
                    .when(!list, |d| d.flex_col().gap(px(4.0)))
                    .opacity(tile_opacity)
                    .rounded(px(RadiusScale::TILE))
                    .when(shelf_interactive, |tile| tile.role(gpui::Role::Button)
                        .aria_label(title.to_owned()).tab_index(0).cursor_pointer()
                        .hover(move |s| s.bg(rgba(palette.elevation().well_hover))))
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
                shelf = shelf.child(
                    Button::new("hub:library:reset-filters".into(), "没有匹配曲目，点击重置筛选")
                        .leading_icon(IconSource::builtin(IconKind::Filter), 13.5)
                        .variant(ButtonVariant::Secondary)
                        .pill()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.reset_collection_filters(cx);
                        }))
                        .into_element(palette, self.metrics()),
                );
            } else {
                let focus = self.focus.get("hub:library:folder", cx);
                shelf = shelf.child(
                    Button::new("hub:library:folder".into(), "选择音乐文件夹")
                        .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.5)
                        .variant(ButtonVariant::Primary)
                        .pill()
                        .focus(&focus)
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.pick_library_folder(window, cx);
                        }))
                        .into_element(palette, self.metrics()),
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
                            .child("暂无符合条件的曲目"),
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
                                row,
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
                    action("hub:detail:play-all", "播放全部", IconKind::Play, 13.0, 0.0)
                        .variant(ButtonVariant::Primary)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_local_collection(&play_idx, false, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                    action("hub:detail:shuffle", "随机", IconKind::Shuffle, 13.5, 370.0)
                        .variant(ButtonVariant::Secondary)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_local_collection(&shuf_idx, true, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                    action("hub:detail:queue-all", "全部排队", IconKind::Queue, 13.5, 475.0)
                        .variant(ButtonVariant::Ghost)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.queue_local_collection(&queue_idx, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                ]
            };
            if active_view == CollectionView::Albums && !item.indices.is_empty() {
                let tag_idx = item.indices.clone();
                let rg_idx = item.indices.clone();
                let del_idx = item.indices.clone();
                let del_title = item.title.clone();
                extra_actions.push(
                    action("hub:detail:edit-tags", "编辑专辑标签", IconKind::Tag, 13.0, 650.0)
                        .variant(ButtonVariant::Secondary)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_tag_editor_for_album(tag_idx.clone(), cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:scan-rg", "扫描响度", IconKind::WaveScan, 13.0, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .pill()
                        .disabled(self.library_mgr.loudness_job.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.start_loudness_scan(rg_idx.clone(), cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:delete-album", "删除专辑", IconKind::Trash, 13.0, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.request_delete_tracks(
                                del_idx.clone(),
                                format!("删除专辑「{del_title}」"),
                                cx,
                            );
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                );
            } else if let Some(pl_id) = item.local_playlist_id.clone() {
                let rename_id = pl_id.clone();
                let rename_title = item.title.clone();
                let export_id = pl_id.clone();
                let delete_id = pl_id;
                extra_actions.push(
                    action("hub:detail:pl-rename", "重命名", IconKind::Tag, 12.5, 650.0)
                        .variant(ButtonVariant::Secondary)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_rename_playlist_dialog(rename_id.clone(), &rename_title, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:pl-export", "导出 M3U8", IconKind::External, 12.5, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .pill()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.export_m3u8_dialog(export_id.clone(), window, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                );
                extra_actions.push(
                    action("hub:detail:pl-delete", "删除歌单", IconKind::Trash, 12.5, 650.0)
                        .variant(ButtonVariant::Ghost)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.delete_local_playlist(&delete_id, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                );
            }
            let subtitle = format!("{} · {}", item.sub, item.meta);
            let drawer = self.canvas_detail(
                &item.title, &subtitle, rows, extra_actions,
                drawer_layout.stacked.then_some(drawer_layout.cover), cx,
            );
            if let Some(origin) = selected_rect {
                let [x,y,w,h] = forma_ui::AnchoredRectMorph::new(origin, [0.0,0.0,available,shelf_height]).sample(detail);
                let cover = self.album_cover_of(&item.indices);
                let side = lerp(origin[2], drawer_layout.cover, detail);
                let inset = drawer_layout.inset * detail;
                let left = if drawer_layout.stacked { 0.0 } else { side + inset * 2.0 };
                body = body.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
                    .overflow_hidden()
                    .child(continuous_background(
                        lerp(cover_corner_radius(origin[2]), RadiusScale::SHEET, detail),
                        color_alpha(palette.card, (255.0 * detail) as u32),
                    ))
                    .child(div().absolute().left(px(inset)).top(px(inset))
                        .child(if let Some(transfer) = self.shared_album_art() {
                            transfer.album_slot(side).into_any_element()
                        } else {
                            Self::collection_artwork(cover, side, palette)
                        }))
                    .child(div().absolute().left(px(left)).top_0()
                        .w(px((available - left).max(1.0))).h(px(shelf_height))
                        .opacity(smooth_progress(detail, 0.26, 0.9)).child(drawer)));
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
        let compact_tabs = expanded.shelf_width < 660.0 || (local_actions && expanded.shelf_width < 805.0);
        let tab_width = if compact_tabs { 358.0 } else { 464.0 };
        let view_tabs = show_controls.then(|| {
            let focus = self.focus.get("hub:collection:views", cx);
            Tabs::<Self>::new(
                ElementId::Name("hub:collection:views".into()),
                vec![
                    "专辑".into(),
                    "歌手".into(),
                    "文件夹".into(),
                    "本地歌单".into(),
                    "智能歌单".into(),
                ],
                view_active,
                &focus,
                |this, index, _, cx| {
                    let next = [
                        CollectionView::Albums,
                        CollectionView::Artists,
                        CollectionView::Folders,
                        CollectionView::LocalPlaylists,
                        CollectionView::SmartPlaylists,
                    ][index];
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
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Disc))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Artist))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Folder))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Playlist))),
                Some(TabLeading::Icon(IconSource::builtin(IconKind::Sparkles))),
            ] })
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx)
            .w(px(tab_width)).flex_none()
        });
        let filter_row = show_controls.then(|| {
            let elev = palette.elevation();
            let chip_view = |id: String, label: &str, selected: bool, focus: gpui::FocusHandle| {
                collection_filter_chip(id, label, selected, compact_tabs, palette).track_focus(&focus)
            };
            let v_sep = || div().h(px(14.0)).w(px(1.0)).mx(px(2.0)).bg(rgba(elev.hairline));

            let mut chips = div().id("hub:library:filters")
                .w_full().flex().items_center().gap(px(4.0)).overflow_x_scroll();
            for (q, label) in [
                (QualityFilter::All, "全部"),
                (QualityFilter::HiRes, "Hi-Res"),
                (QualityFilter::Lossless, "无损"),
                (QualityFilter::Lossy, "有损"),
            ] {
                let selected = self.quality_filter == q;
                let id = format!("hub:filter:q:{label}");
                let focus = self.focus.get(&id, cx);
                chips = chips.child(
                    chip_view(id, label, selected, focus).on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.quality_filter = if this.quality_filter == q {
                                QualityFilter::All
                            } else {
                                q
                            };
                            this.hub_album = None;
                            this.hub_detail_closing = false;
                            this.hub_shelf_scroll = gpui::ScrollHandle::new();
                            this.trigger_collection_reveal();
                            cx.notify();
                        },
                    )),
                );
            }
            chips = chips.child(v_sep());
            let rate_selected = self.rate_filter.is_some();
            let rate_focus = self.focus.get("hub:filter:rate96", cx);
            chips = chips.child(
                chip_view("hub:filter:rate96".into(), "96kHz+", rate_selected, rate_focus).on_click(cx.listener(
                    |this, _, _, cx| {
                        cx.stop_propagation();
                        this.rate_filter = if this.rate_filter.is_some() { None } else { Some(96_000) };
                        this.hub_album = None;
                        this.hub_detail_closing = false;
                        this.hub_shelf_scroll = gpui::ScrollHandle::new();
                        this.trigger_collection_reveal();
                        cx.notify();
                    },
                )),
            );
            let codecs: BTreeSet<String> = self
                .tracks
                .iter()
                .map(|t| t.spec.codec.to_ascii_uppercase())
                .filter(|c| !c.is_empty())
                .collect();
            let codec_list: Vec<String> = codecs.into_iter().take(4).collect();
            if !codec_list.is_empty() {
                chips = chips.child(v_sep());
                for codec in codec_list {
                    let selected = self.codec_filter.as_deref() == Some(codec.as_str());
                    let id = format!("hub:filter:codec:{codec}");
                    let focus = self.focus.get(&id, cx);
                    let codec_val = codec.clone();
                    chips = chips.child(
                        chip_view(id, &codec, selected, focus).on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.codec_filter = if this.codec_filter.as_deref() == Some(codec_val.as_str()) {
                                    None
                                } else {
                                    Some(codec_val.clone())
                                };
                                this.hub_album = None;
                                this.hub_detail_closing = false;
                                this.hub_shelf_scroll = gpui::ScrollHandle::new();
                                this.trigger_collection_reveal();
                                cx.notify();
                            },
                        )),
                    );
                }
            }
            // Keep reset reachable beside the scrollable filters, including
            // when the playlist actions consume the entire row above.
            div().w_full().flex().items_center().gap(px(6.)).child(chips.min_w_0())
                .when(has_filters, |row| {
                    row.child(Button::new("hub:filter:clear".into(), "清除筛选")
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.reset_collection_filters(cx);
                        }))
                        .into_element(palette, metrics)
                        .flex_none().h(px(FILTER_HEIGHT)).rounded(px(FILTER_RADIUS))
                        .py_0().px(px(9.)).text_size(px(11.5)))
                })
        });

        let heading_desc = match active_view {
            CollectionView::Albums => format!("{} 张本地专辑", items.len()),
            CollectionView::Artists => format!("{} 位艺术家", items.len()),
            CollectionView::Folders => format!("{} 个文件夹", items.len()),
            CollectionView::LocalPlaylists => format!("{} 个本地歌单", items.len()),
            CollectionView::SmartPlaylists => format!("{} 个智能规则歌单", items.len()),
        };

        let tools_btn_label = if let Some(job) = &self.library_mgr.loudness_job {
            format!("分析中 {}/{}", job.done, job.total)
        } else {
            "曲库管理".to_string()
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
                                .text_color(rgb(palette.text)).child("音乐收藏"))
                            .child(div().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(heading_desc))
                    } else {
                        self.canvas_heading(IconKind::Disc, "音乐收藏", heading_desc, w, page)
                    })
                    .when(page > 0.5, |header| header.child(
                        div()
                            .opacity(smooth_progress(page, 0.5, 0.92))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("hub:library:tools".into(), tools_btn_label)
                                    .leading_icon(IconSource::builtin(tools_btn_icon), 13.5)
                                    .variant(if self.library_mgr.loudness_job.is_some() {
                                        ButtonVariant::Tinted
                                    } else {
                                        ButtonVariant::Secondary
                                    })
                                    .pill()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_library_tools(tools_target_tab, cx);
                                    }))
                                    .into_element(palette, metrics),
                            )
                            .child(self.library_search_trigger(cx)),
                    )),
            ))
            .when(show_controls, |card| {
                let total_filtered_tracks: usize = items.iter().map(|it| it.indices.len()).sum();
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
                                                Button::new("hub:pl:new".into(), if compact_tabs { "新建" } else { "新建歌单" })
                                                    .leading_icon(IconSource::builtin(IconKind::Plus), 12.0)
                                                    .variant(ButtonVariant::Primary)
                                                    .pill()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.open_create_playlist_dialog(None, cx);
                                                    }))
                                                    .into_element(palette, metrics),
                                            )
                                            .child(
                                                Button::new("hub:pl:import".into(), if compact_tabs { "导入" } else { "导入 M3U8" })
                                                    .leading_icon(IconSource::builtin(IconKind::Download), 12.5)
                                                    .variant(ButtonVariant::Secondary)
                                                    .pill()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        cx.stop_propagation();
                                                        this.import_m3u8_dialog(window, cx);
                                                    }))
                                                    .into_element(palette, metrics),
                                            )
                                        })
                                        .when(expanded.shelf_width > tab_width + if local_actions { 408.0 } else { 184.0 }, |row| {
                                            row.child(div().text_size(px(11.0)).text_color(rgb(palette.text_muted))
                                                .child(format!("共 {} 项 · {} 首", items.len(), total_filtered_tracks)))
                                        }),
                                ),
                        )
                        .children(filter_row),
                )
            })
            .child(body)
            .into_any_element()
    }

    fn canvas_heading(&self, icon: IconKind, label: &str, description: String, width: f32, open: f32) -> gpui::Div {
        let palette = self.palette();
        let heading_font = lerp((width * 0.07).clamp(12.0, 22.0), 30.0, open);
        div().flex().flex_col().gap(px(4.0)).flex_none()
            .child(div().flex().items_center().gap(px(8.0))
                .child(Icon::new(IconSource::builtin(icon), heading_font * 0.87, palette.text).into_element())
                .child(div().text_size(px(heading_font)).line_height(px(heading_font * 1.18))
                    .font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child(label.to_owned())))
            .when(width >= 145.0 && !description.is_empty(), |header| header.child(
                div().text_size(px(11.0)).line_height(px(14.0)).text_color(rgb(palette.text_muted)).child(description),
            ))
    }

    pub(crate) fn canvas_track_row(
        &self, index: usize, title: &str, subtitle: &str, action: QAction, cx: &mut Context<Self>,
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
        div().id(ElementId::Name(format!("hub:canvas:track:{index}").into()))
            .flex().items_center().w_full().h(px(TRACK_ROW_HEIGHT)).gap(px(10.0)).px(px(8.0))
            .rounded(px(RadiusScale::CONTROL)).cursor_pointer().hover(move |s| s.bg(rgb(palette.card_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                match &action {
                    QAction::Local(index) => this.play_index(*index, cx),
                    QAction::Online(song) => this.play_online(song.clone(), cx),
                    QAction::QueuedOnline(song) => this.play_queued_online(song, cx),
                    QAction::Manual { id, .. } => this.play_manual_entry(*id, cx),
                }
            }))
            .child(div().w(px(24.0)).text_size(px(11.0)).text_color(rgb(palette.text_muted))
                .child(format!("{:02}", index + 1)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.0))
                .text_color(rgb(palette.text)).child(title.to_owned()))
            .child(div().max_w(px(124.0)).truncate().text_size(px(11.0))
                .text_color(rgb(palette.text_muted)).child(subtitle.to_owned()))
            .when_some(queued_track, |row, track| {
                let online_song = match &track {
                    QueueTrack::Online(song) => Some(song.clone()),
                    QueueTrack::Local(_, _) => None,
                };
                row.when_some(online_song, |row, song| row.child(
                    Button::new(ElementId::Name(format!("hub:canvas:download:{index}").into()), "下载")
                        .leading_icon(IconSource::builtin(IconKind::Download), 12.5)
                        .variant(ButtonVariant::Ghost).pill()
                        .disabled(self.album_downloading)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.download_online_track(song.clone(), cx);
                        })).into_element(palette, self.metrics()).px(px(8.0)).py(px(3.0)).flex_none()
                ))
                .child(
                    Button::new(ElementId::Name(format!("hub:canvas:enqueue:{index}").into()), "排队")
                        .leading_icon(IconSource::builtin(IconKind::Plus), 11.5)
                        .variant(ButtonVariant::Recessed).pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.queue_track(track.clone(), cx);
                        })).into_element(palette, self.metrics()).px(px(8.0)).py(px(3.0)).flex_none()
                )
            })
            .into_any_element()
    }

    pub(crate) fn canvas_local_track_row(
        &self,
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
        let sub_txt = if tight { format!("{sub_txt} · {spec_txt}") } else { sub_txt };
        let hires = track.is_hires();
        let dur_txt = clock(track.duration);
        let q_track = QueueTrack::Local(track.path.clone(), track.cue_start);
        let playlist_reorder = playlist_ctx.map(|(id, len)| (id.to_string(), len));

        div()
            .id(ElementId::Name(format!("hub:album:row:{row}").into()))
            .flex()
            .items_center()
            .w_full()
            .h(px(46.0))
            .gap(px(if tight { 3.0 } else { 8.0 }))
            .px(px(8.0))
            .rounded(px(RadiusScale::CONTROL))
            .cursor_pointer()
            .when(is_playing, |r| r.bg(color_alpha(palette.accent, 0x1a)))
            .hover(move |s| s.bg(rgb(palette.card_hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                if this.hub_play_handoff.is_none() {
                    // The album's focusable children leave the tree during the handoff.
                    this.hub_focus.focus(window, cx);
                    this.play_index(track_index, cx);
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
                        PlayingBars::new(13.0)
                            .color((palette.accent << 8) | 0xf0)
                            .levels(self.playing_bar_levels(), self.snap.playing)
                            .into_any_element()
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
                    ElementId::Name(format!("hub:album:fav:{row}").into()),
                    if is_fav { "取消喜欢" } else { "喜欢" },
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
                .pill()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_local_favorite(track_index, cx);
                }))
                .into_element(palette, metrics)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .child(
                Button::new(
                    ElementId::Name(format!("hub:album:pl:{row}").into()),
                    "添加到歌单",
                )
                .with_icon(IconSource::builtin(IconKind::Playlist), 13.0)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .pill()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_playlist_picker(track_index, cx);
                }))
                .into_element(palette, metrics)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .child(
                Button::new(
                    ElementId::Name(format!("hub:album:tag:{row}").into()),
                    "编辑标签与封面",
                )
                .with_icon(IconSource::builtin(IconKind::Tag), 13.0)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .pill()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_tag_editor_for_track(track_index, cx);
                }))
                .into_element(palette, metrics)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .child(
                Button::new(
                    ElementId::Name(format!("hub:album:del:{row}").into()),
                    "删除曲目（移入回收站）",
                )
                .with_icon(IconSource::builtin(IconKind::Trash), 13.0)
                .variant(ButtonVariant::Ghost)
                .square(true)
                .pill()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.request_delete_tracks(vec![track_index], "删除本地曲目", cx);
                }))
                .into_element(palette, metrics)
                .when(tight, |btn| btn.size(px(30.0)))
                .flex_none(),
            )
            .when_some(playlist_reorder, |el, (pl_id, total_len)| {
                let up_id = pl_id.clone();
                let down_id = pl_id.clone();
                let rem_id = pl_id;
                el.child(
                    Button::new(ElementId::Name(format!("hub:pl:up:{row}").into()), "上移")
                        .with_icon(IconSource::builtin(IconKind::ChevronUp), 12.0)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .pill()
                        .disabled(row == 0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if row > 0 {
                                this.move_playlist_track(&up_id, row, row - 1, cx);
                            }
                        }))
                        .into_element(palette, metrics)
                        .when(tight, |btn| btn.size(px(30.0)))
                        .flex_none(),
                )
                .child(
                    Button::new(ElementId::Name(format!("hub:pl:down:{row}").into()), "下移")
                        .with_icon(IconSource::builtin(IconKind::ChevronDown), 12.0)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .pill()
                        .disabled(row + 1 >= total_len)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if row + 1 < total_len {
                                this.move_playlist_track(&down_id, row, row + 1, cx);
                            }
                        }))
                        .into_element(palette, metrics)
                        .when(tight, |btn| btn.size(px(30.0)))
                        .flex_none(),
                )
                .child(
                    Button::new(ElementId::Name(format!("hub:pl:rm:{row}").into()), "移出歌单")
                        .with_icon(IconSource::builtin(IconKind::Close), 11.5)
                        .variant(ButtonVariant::Ghost)
                        .square(true)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_track_from_playlist_at(&rem_id, row, cx);
                        }))
                        .into_element(palette, metrics)
                        .when(tight, |btn| btn.size(px(30.0)))
                        .flex_none(),
                )
            })
            .child(
                Button::new(ElementId::Name(format!("hub:album:enqueue:{row}").into()), "排队")
                    .leading_icon(IconSource::builtin(IconKind::Plus), 11.5)
                    .variant(ButtonVariant::Recessed)
                    .pill()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_track(q_track.clone(), cx);
                    }))
                    .into_element(palette, metrics)
                    .px(px(8.0))
                    .py(px(3.0))
                    .flex_none(),
            )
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
        let back_btn = Button::new("hub:detail:back".into(), if stacked { "返回曲库" } else { "收起" })
            .leading_icon(IconSource::builtin(IconKind::ChevronLeft), 13.0)
            .variant(ButtonVariant::Ghost)
            .pill()
            .focus(&focus)
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.hub_focus.focus(window, cx);
                this.close_collection_detail(cx);
            }))
            .into_element(palette, self.metrics());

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
            .gap(px(if stacked { 6.0 } else { 10.0 }))
            .when_some(header_cover, |head, side| head.h(px(side)).pl(px(side + 12.0)))
            .child(div().flex().items_center().justify_between().gap(px(8.0))
                .child(div().min_w_0().flex_1().flex().flex_col().gap(px(2.0))
                    .child(div().text_size(px(if stacked { 17.0 } else { 20.0 }))
                        .line_height(px(if stacked { 22.0 } else { 26.0 }))
                        .truncate().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text)).child(title.to_owned()))
                    .child(div().text_size(px(11.0)).line_height(px(15.0)).truncate()
                        .text_color(rgb(palette.text_muted)).child(subtitle.to_owned())))
                .child(back_btn))
            .when(has_actions, |panel| panel.child(actions_bar));
        div().size_full().flex().flex_col().gap(px(if stacked { 8.0 } else { 10.0 }))
            .p(px(if stacked { 10.0 } else { 14.0 }))
            .child(header)
            .child(rows)
            .into_any_element()
    }

    fn render_recommendations_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let [x, y, w, h] = self.visual_card_rect(RECOMMENDATIONS);
        let progress = self.card_page_progress(RECOMMENDATIONS);
        let detail = if self.hub_playlist.is_some() { self.pl_mix.value().clamp(0.0, 1.0) } else { 0.0 };
        let pad = (w * 0.055).min(h * 0.11).clamp(8.0, 22.0);
        let available = (w - 2.0 * pad).max(1.0);
        let side = (available * 0.60).min(730.0);
        let preview_density = smooth_progress(h, 98.0, 152.0);
        let artwork = lerp((w * 0.16).clamp(22.0, lerp(23.0, 52.0, preview_density)), 54.0, progress);
        let row_gap = lerp(3.0, 6.0, preview_density);
        let show_counts = h >= 111.0;
        let list_interactive = self.hub_play_handoff.is_none() && !self.hub_returning;
        let mut lists = div().flex().flex_col().gap(px(row_gap));
        if let Some(home) = self.online_home.as_ref().filter(|home| !home.lists.is_empty()) {
            for (i, list) in home.lists.iter().enumerate() {
                let title = list.name.clone();
                let artist = list.count.map(|count| format!("{count} 首")).unwrap_or_default();
                let cover = self.online_covers.get(&list.cover_key).cloned();
                lists = lists.child(
                    div().id(ElementId::Name(format!("hub:recommendation:{i}").into()))
                        .flex().items_center().gap(px(9.0)).min_w_0().cursor_pointer()
                        .rounded(px(RadiusScale::CONTROL))
                        .when(self.hub_playlist == Some(i) && !self.hub_detail_closing, |row| row.bg(rgb(palette.card)))
                        .when(list_interactive, |row| row.hover(move |style| style.bg(rgb(palette.card_hover))))
                        .when(list_interactive, |row| {
                            row.on_click(cx.listener(move |this, _, window, cx| {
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
                .child("暂无推荐内容"));
        } else {
            let focus = self.focus.get("hub:recommendation:login", cx);
            lists = lists
                .child(div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                    .child("登录后查看每日推荐与雷达歌单"))
                .child(div().flex().child(
                    Button::new("hub:recommendation:login".into(), "连接网易云")
                        .variant(ButtonVariant::Secondary).focus(&focus)
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_login(cx);
                        }))
                        .into_element(palette, self.metrics()),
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
            let rows = if self.online_songs.is_empty() {
                div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                    .child(self.online_status.clone()).into_any_element()
            } else {
                uniform_list("hub:playlist:tracks", self.online_songs.len(),
                    cx.processor(|this, visible: Range<usize>, _, cx| {
                        visible.filter_map(|row| {
                            let song = this.online_songs.get(row)?;
                            Some(this.canvas_track_row(row, &song.title, &song.artist, QAction::Online(song.clone()), cx))
                        }).collect()
                    }))
                    .track_scroll(&self.recommendation_tracks_scroll)
                    .with_sizing_behavior(ListSizingBehavior::Auto)
                    .flex_1().min_h_0().w_full().into_any_element()
            };
            let title = self.online_title.clone();
            let outgoing = self.recommendation_leave.as_ref().map(|(title, tracks)| {
                let mut preview = div().flex().flex_col().gap(px(14.0))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(20.0)).child(title.clone()));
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
                vec![
                    Button::new("hub:playlist:play-all".into(), "播放全部")
                        .leading_icon(IconSource::builtin(IconKind::Play), 13.0)
                        .variant(ButtonVariant::Primary)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_online_collection(&songs_play, false, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                    Button::new("hub:playlist:shuffle".into(), "随机")
                        .leading_icon(IconSource::builtin(IconKind::Shuffle), 13.5)
                        .variant(ButtonVariant::Secondary)
                        .pill()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.play_online_collection(&songs_shuf, true, cx);
                        }))
                        .into_element(palette, metrics)
                        .into_any_element(),
                ]
            };
            let drawer = self.canvas_detail(&title, &format!("{} 首", self.online_songs.len()), rows, online_actions, None, cx);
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
            .child(self.canvas_heading(IconKind::Playlist, "每日推荐", if show_counts { "网易云音乐".into() } else { String::new() }, w, progress))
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
        self.online_title = list.name.clone();
        self.recommendation_tracks_scroll = gpui::UniformListScrollHandle::new();
        self.online_songs = match list.kind {
            netease::ListKind::Daily => home.daily.clone(),
            netease::ListKind::Radar => home.fm.clone(),
            netease::ListKind::Playlist => {
                if let Some(worker) = &self.netease {
                    let _ = worker.tx.send(netease::Req::OpenCollection(list.index));
                }
                self.online_status = "正在加载歌单…".into();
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
        let palette = self.palette();
        let t = self.card_page_progress(0);
        let [x, y, w, h] = self.visual_card_rect(0);
        let (base_title, _, base_meta, base_row, mid_t, near_t) = self.zoom_metrics();
        let t_title = lerp(base_title, 28.0, t);
        let t_meta = lerp(base_meta, 12.0, t);
        let t_row = lerp(base_row, 14.0, t);
        let expanded = t > 0.55;
        let pad = (w * 0.064).min(h * 0.12).clamp(8.0, 24.0);
        let gap = (h * 0.045).clamp(4.0, 8.0);
        let row_height = (t_row * 2.3).max(24.0);
        let visible_rows = ((h - 2.0 * pad - t_title * 1.35 - gap + 2.0) / (row_height + 2.0))
            .floor().clamp(1.0, 5.0) as usize;
        #[derive(Clone, Copy)]
        enum QueueSource {
            OnlineQueue(usize),
            OnlineDaily(usize),
            Local(usize, usize),
        }
        let source = if !self.online_queue.is_empty() {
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
        let item_at = move |this: &Self, row: usize| -> Option<(String, String, QAction)> {
            if let Some(entry) = this.manual_queue.get(row) {
                let (title, artist) = match &entry.track {
                    QueueTrack::Local(path, cue_start) => this.find_local_track(path, *cue_start)
                        .and_then(|idx| this.tracks.get(idx))
                        .map(|track| (track.title.clone(), track.artist.clone()))
                        .unwrap_or_else(|| ("曲目不可用".into(), String::new())),
                    QueueTrack::Online(song) => (song.title.clone(), song.artist.clone()),
                };
                return Some((title, artist, QAction::Manual {
                    id: entry.id,
                    can_raise: row > 0,
                    can_lower: row + 1 < this.manual_queue.len(),
                }));
            }
            let index = row.checked_sub(this.manual_queue.len())?;
            match source {
                QueueSource::OnlineQueue(_) => {
                    let song = this.online_queue.get(this.online_queue_pos + 1 + index)?;
                    Some((song.title.clone(), song.artist.clone(), QAction::QueuedOnline(song.clone())))
                }
                QueueSource::OnlineDaily(_) => {
                    let song = this.online_home.as_ref()?.daily.get(index)?;
                    Some((song.title.clone(), song.artist.clone(), QAction::Online(song.clone())))
                }
                QueueSource::Local(start, _) => {
                    let index = start + index;
                    let track = this.tracks.get(index)?;
                    Some((track.title.clone(), track.artist.clone(), QAction::Local(index)))
                }
            }
        };
        let build_row = move |i: usize,
                              title: String,
                              artist: String,
                              action: QAction,
                              row_op: f32,
                              cx: &mut Context<Self>| {
            let row_id = if let QAction::Manual { id, .. } = &action {
                format!("hub:queue:manual:{id}")
            } else {
                format!("hub:queue:{i}")
            };
            let actions = match &action {
                QAction::Manual { id, can_raise, can_lower } if expanded => {
                    let id = *id;
                    let buttons = [
                        ("上移", Some(-1), *can_raise),
                        ("下移", Some(1), *can_lower),
                        ("移除", None, true),
                    ].into_iter().map(|(label, adjustment, enabled)| {
                        Button::new(ElementId::Name(format!("hub:queue:manual:{id}:{label}").into()), label)
                            .variant(ButtonVariant::Ghost).disabled(!enabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.edit_queue(id, adjustment, cx);
                            })).into_element(palette, metrics).px(px(5.0)).py(px(3.0))
                    });
                    Some(div().id("hub:queue:edit").flex().items_center().gap(px(2.0)).flex_none()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .children(buttons))
                }
                _ => None,
            };
            div()
                .id(ElementId::Name(row_id.into()))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .h(px(row_height))
                .px(px(6.0))
                .rounded(px(RadiusScale::CONTROL))
                .opacity(row_op)
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(palette.card_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    match &action {
                        QAction::Online(song) => this.play_online(song.clone(), cx),
                        QAction::QueuedOnline(song) => this.play_queued_online(song, cx),
                        QAction::Local(index) => this.play_index(*index, cx),
                        QAction::Manual { id, .. } => this.play_manual_entry(*id, cx),
                    }
                }))
                .when(expanded, |row| row.child(
                    div().w(px(32.0)).text_size(px(12.0)).text_color(rgb(palette.text_muted))
                        .child(format!("{:02}", i + 1)),
                ))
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
                .when_some(actions, |row, actions| row.child(actions))
                .into_any_element()
        };

        let body = if expanded {
            uniform_list(
                "hub:queue:list",
                queue_len,
                cx.processor(move |this, visible: Range<usize>, _, cx| {
                    visible
                        .filter_map(|i| {
                            let (title, artist, action) = item_at(this, i)?;
                            Some(build_row(i, title, artist, action, 1.0, cx))
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.hub_queue_scroll)
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .flex_1()
            .min_h_0()
            .w_full()
            .max_w(px(840.0))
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
                if let Some((title, artist, action)) = item_at(self, i) {
                    list = list.child(build_row(i, title, artist, action, row_op, cx));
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
                        .items_baseline()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex().items_center().gap(px(8.0))
                                .child(Icon::new(IconSource::builtin(IconKind::Queue), t_title * 0.86, palette.text).into_element())
                                .child(div().text_size(px(t_title)).text_color(rgb(palette.text)).child("聆听序列")),
                        )
                        .child(
                            div()
                                .text_size(px(t_meta))
                                .text_color(rgb(palette.text_muted))
                                .opacity(mid_t)
                                .child(if manual_len > 0 {
                                    format!("已排队 {manual_len} 首")
                                } else if !self.online_queue.is_empty() {
                                    "接下来".into()
                                } else {
                                    "播放列表".into()
                                }),
                        ),
                )
                .when(has_rows, |column| column.child(body))
                .when(!has_rows, |column| column.child(
                    div().text_size(px(12.0)).text_color(rgb(palette.text_muted)).child("暂无曲目"),
                )),
        )
        .into_any_element()
    }

    fn render_card_body(&mut self, i: usize, w: f32, _h: f32, s: f32) -> AnyElement {
        let palette = self.palette();
        let pad = (20.0 * s).round();
        let mut col = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px((6.0 * s).max(2.0)))
            .p(px(pad))
            .w_full();

        let kicker = match i {
            0 => "空间 01 · 首页",
            1 => "空间 02 · 曲库",
            2 => "空间 03 · 播放",
            _ => "空间 04 · 设置",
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
                            .unwrap_or_else(|| "还没有播放记录".into()),
                        self.current_track()
                            .map(|t| format!("{} · {}", t.artist, t.album))
                            .unwrap_or_else(|| "从曲库选一首开始".into()),
                    )
                };
                let meta = format!(
                    "上次听到 {} / {}",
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
                    self.online_covers.get("now").cloned()
                } else {
                    self.selected.and_then(|t| self.cover_of(t))
                };
                if let Some(img) = thumb_img {
                    foot = foot.child(Self::collection_artwork(Some(img), thumb, palette));
                }
                let dur = self.transport_duration();
                let ratio = if dur > 0.0 { (self.snap.position / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let bar_w = (w - pad as f32 * 2.0 - thumb - 10.0 * s).max(20.0);
                foot = foot.child(
                    div()
                        .flex_1()
                        .h(px((4.0 * s).max(2.0)))
                        .rounded(px(2.0))
                        .bg(rgba(0x1a1d2214))
                        .child(
                            div()
                                .h_full()
                                .w(px(bar_w * ratio))
                                .rounded(px(2.0))
                                .bg(rgb(palette.text)),
                        ),
                );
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
                            .child("曲库"),
                    )
                    .child(
                        div()
                            .text_size(px((13.0 * s).max(9.0)))
                            .text_color(rgb(palette.text_muted))
                            .truncate()
                            .child(format!(
                                "{} 首 · {} 专辑 · {} 歌手",
                                self.tracks.len(),
                                albums,
                                artists
                            )),
                    )
                    .child(
                        div()
                            .text_size(px((11.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child(format!("最高 {} kHz / {} bit", rate_khz(khz), bits)),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.0 * s))
                            .text_size(px((10.0 * s).max(8.0)))
                            .text_color(rgb(palette.text_muted))
                            .child("FLAC / ALAC · 本地无损"),
                    );
            }
            2 => {
                let (title, sub) = if let Some(now) = &self.now_online {
                    (now.title.clone(), now.artist.clone())
                } else {
                    (
                        self.current_track()
                            .map(|t| t.title.clone())
                            .unwrap_or_else(|| "未选择曲目".into()),
                        self.current_track()
                            .map(|t| format!("{} · {}", t.artist, t.album))
                            .unwrap_or_else(|| "曲库里点一首开始".into()),
                    )
                };
                let meta = if self.selected.is_some() {
                    format!(
                        "{} · {}",
                        self.snap.spec.codec,
                        source_resolution(&self.snap.spec),
                    )
                } else {
                    "WASAPI · 等待播放".into()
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
                    self.online_covers.get("now").cloned()
                } else {
                    self.selected.and_then(|t| self.cover_of(t))
                };
                if let Some(img) = thumb_img {
                    foot = foot.child(Self::collection_artwork(Some(img), thumb, palette));
                }
                let dur = self.transport_duration();
                let ratio = if dur > 0.0 { (self.snap.position / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let bar_w = (w - pad as f32 * 2.0 - thumb - 10.0 * s).max(20.0);
                foot = foot.child(
                    div()
                        .flex_1()
                        .h(px((4.0 * s).max(2.0)))
                        .rounded(px(2.0))
                        .bg(rgba(0x1a1d2214))
                        .child(
                            div()
                                .h_full()
                                .w(px(bar_w * ratio))
                                .rounded(px(2.0))
                                .bg(rgb(palette.text)),
                        ),
                );
                col = col.child(foot);
            }
            _ => {
                let mode = match self.snap.mode {
                    forma_audio::OutputMode::Exclusive => "WASAPI 独占",
                    forma_audio::OutputMode::Shared => "WASAPI 共享",
                };
                let thumb = (40.0 * s).round();
                col = col
                    .child(
                        div()
                            .text_size(px((21.0 * s).max(12.0)))
                            .text_color(rgb(palette.text))
                            .child("设置"),
                    )
                    .child(
                        div()
                            .text_size(px((13.0 * s).max(9.0)))
                            .text_color(rgb(palette.text_muted))
                            .child("输出 · 外观 · 账号"),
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
                .material(SurfaceMaterial::CeramicMatte)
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
                .material(SurfaceMaterial::CeramicMatte)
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
                            "未命名专辑".to_string()
                        } else {
                            a.title.clone()
                        };
                        let artist = if a.artist.trim().is_empty() {
                            "未知艺术家"
                        } else {
                            a.artist.as_str()
                        };
                        return (title, format!("专辑 · {} · {} 首", artist, a.indices.len()));
                    }
                }
                LibKind::Artists => {
                    if let Some(a) = self.artist_shelf.get(idx) {
                        return (a.name.clone(), format!("歌手 · {} 专辑 · {} 首", a.albums.len(), a.indices.len()));
                    }
                }
                LibKind::Songs => {}
            }
            ("详情".into(), String::new())
        } else {
            match e.room {
                Room::Home => ("首页".into(), "网易云在线".into()),
                Room::Library => ("曲库".into(), String::new()),
                Room::Play => (
                    "正在播放".into(),
                    self.current_track()
                        .map(|t| format!("{} · {}", t.artist, t.album))
                        .or_else(|| self.now_online.as_ref().map(|n| n.artist.clone()))
                        .unwrap_or_default(),
                ),
                Room::Settings => ("设置".into(), "输出 · 外观 · 账号".into()),
            }
        }
    }

    fn render_panel_header(&mut self, e: &Expansion, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let (title, meta) = self.room_title(e);
        let back = div()
            .id(ElementId::Name("hub:back".into()))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(rgba(0x303b40b0))
            .child(Icon::new(IconSource::builtin(IconKind::ChevronLeft), 13.0, palette.text_muted).into_element())
            .child("返回")
            .on_click(cx.listener(|this, _, _, cx| this.hub_close_top(cx)));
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
                            .child(format!("正在播放 · {}", now.title)),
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
                            .child(row("曲目", format!("{} 首", a.indices.len())))
                            .child(row("时长", clock(total_duration(&self.tracks, Some(&a.indices)))))
                            .child(row(
                                "最高规格",
                                format!("{} kHz / {} bit", rate_khz(khz), bits),
                            ));
                    }
                }
                LibKind::Artists => {
                    if let Some(a) = self.artist_shelf.get(idx) {
                        extra = extra
                            .child(row("专辑", format!("{} 张", a.albums.len())))
                            .child(row("曲目", format!("{} 首", a.indices.len())))
                            .child(row("总时长", clock(total_duration(&self.tracks, Some(&a.indices)))));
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
                                        .child("云"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(palette.text))
                                        .child(if self.login_confirmed {
                                            "网易云音乐 · 已登录"
                                        } else {
                                            "网易云音乐 · 未登录"
                                        }),
                                ),
                        )
                        .child(row("无损", format!("{} / {} 首", self.tracks.iter().filter(|t| t.lossless).count(), self.tracks.len())))
                        .child(row("最高规格", format!("{} kHz / {} bit", rate_khz(khz), bits)))
                        .child(row("每日推荐", "登录后自动同步".into()));
                }
                Room::Library => {
                    extra = extra
                        .child(row("曲目", format!("{} 首", self.tracks.len())))
                        .child(row("专辑", format!("{} 张", self.album_shelf.len())))
                        .child(row("歌手", format!("{} 位", self.artist_shelf.len())))
                        .child(row("总时长", clock(total_duration(&self.tracks, None))));
                }
                Room::Play => {
                    extra = extra
                        .child(row("缓冲", format!("{:.2} s", self.snap.buffered)))
                        .child(row("欠载", format!("{} 次", self.snap.underruns)))
                        .child(row("音量", format!("{:.0}%", self.snap.volume * 100.0)))
                        .child(row(
                            "状态",
                            if self.snap.playing { "播放中" } else { "暂停" }.into(),
                        ));
                }
                Room::Settings => {
                    for (mat, role) in [
                        ("流明 Lumen", "根卡片"),
                        ("轨道 Orbit", "左身份卡"),
                        ("澄澈 Clear", "面板 / 头部"),
                        ("星云 Nebula", "菜单 / 弹层"),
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
                (a.name.clone(), format!("{} 专辑", a.albums.len()), cover)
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
        let img: AnyElement = match cover {
            Some(img) => Self::collection_artwork(Some(img), size, *palette),
            None => artwork_placeholder(size, rgba(0x1a1d2210))
                .text_size(px(24.0))
                .text_color(rgb(palette.text_muted))
                .child(title.chars().next().unwrap_or('♪').to_string())
                .into_any_element(),
        };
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
                "网易云".to_string()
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
                        .child("每日推荐 / 私人雷达 / 歌单"),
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
                        .child("在线推荐"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                        .child("登录网易云后同步每日推荐与歌单"),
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
                    let img: AnyElement = match cover {
                        Some(img) => Self::collection_artwork(Some(img), tw, palette),
                        None => artwork_placeholder(tw, rgb(palette.card))
                            .text_size(px((tw * 0.30).max(14.0)))
                            .text_color(rgb(palette.text))
                            .child(l.name.chars().next().unwrap_or('云').to_string())
                            .into_any_element(),
                    };
                    let kind = l.kind;
                    let idx = l.index;
                    let daily = home.daily.clone();
                    let fm = home.fm.clone();
                    let name = l.name.clone();
                    let count_label = l
                        .count
                        .map(|c| format!("{c} 首"))
                        .unwrap_or_else(|| "歌单".into());
                    row = row.child(
                        div()
                            .id(ElementId::Name(format!("hub:online:{i}").into()))
                            .w(px(tw))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .on_click(cx.listener(move |this, _, _, cx| match kind {
                                netease::ListKind::Daily => {
                                    this.online_title = "每日推荐".into();
                                    this.online_songs = daily.clone();
                                    this.online_open = true;
                                    this.online_status = "点击歌曲开始播放".into();
                                    cx.notify();
                                }
                                netease::ListKind::Radar => {
                                    this.online_title = "私人雷达".into();
                                    this.online_songs = fm.clone();
                                    this.online_open = true;
                                    this.online_status = "点击歌曲开始播放".into();
                                    cx.notify();
                                }
                                netease::ListKind::Playlist => {
                                    if let Some(w) = &this.netease {
                                        let _ = w.tx.send(netease::Req::OpenCollection(idx));
                                    }
                                    this.online_status = "正在打开歌单…".into();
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
                ("每日推荐", "登录后同步", 0),
                ("私人雷达", "登录后同步", 1),
                ("深夜 City Pop", "示例歌单", 2),
                ("黄昏后摇", "示例歌单", 3),
            ];
            let rec_w = ((inner_w - 3.0 * 12.0) / 4.0).max(44.0);
            let mut rec_row = div().flex().flex_row().gap(px(12.0));
            for (ri, (title, sub, track)) in recs.iter().enumerate() {
                let track = *track;
                let cover = self.cover_of(track);
                let img: AnyElement = match cover {
                    Some(img) => Self::collection_artwork(Some(img), rec_w, palette),
                    None => artwork_placeholder(rec_w, rgb(palette.card))
                        .text_size(px((rec_w * 0.30).max(12.0)))
                        .text_color(rgb(palette.text))
                        .child(title.chars().next().unwrap_or('云').to_string())
                        .into_any_element(),
                };
                rec_row = rec_row.child(
                    div()
                        .id(ElementId::Name(format!("hub:rec:{ri}").into()))
                        .w(px(rec_w))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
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
            list_header = "每日推荐".into();
            let n = (((h - 232.0) / 30.0).floor() as usize).clamp(1, 10);
            for (i, s) in home.daily.iter().take(n).enumerate() {
                let s2 = s.clone();
                rows = rows.child(
                    div()
                        .id(ElementId::Name(format!("hub:daily:{i}").into()))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .h(px(28.0))
                        .px(px(6.0))
                        .rounded(px(RadiusScale::CONTROL))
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
            list_header = "最近添加".into();
            let n = (((h - 232.0) / 30.0).floor() as usize).clamp(1, 10);
            for i in 0..self.tracks.len().min(n) {
                let t = &self.tracks[i];
                rows = rows.child(
                    div()
                        .id(ElementId::Name(format!("hub:recent:{i}").into()))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .h(px(28.0))
                        .px(px(6.0))
                        .rounded(px(RadiusScale::CONTROL))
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
                "网易云音乐 · 已登录".to_string()
            } else {
                format!("网易云音乐 · {}", home.nickname)
            }
        } else if self.login_confirmed {
            "网易云音乐 · 已登录".to_string()
        } else {
            "网易云音乐 · 未登录".to_string()
        };
        let account_action = if self.login_confirmed {
            "账号"
        } else {
            "扫码登录"
        };
        let footer = if let Some(home) = &online {
            format!(
                "{} 首每日推荐 · {} 个歌单 · {}",
                home.daily.len(),
                home.lists.len(),
                self.online_status
            )
        } else {
            format!(
                "本机曲库 {} 首 · 最高 {} kHz / {} bit",
                self.tracks.len(),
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
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(30.0))
                    .px(px(8.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .on_click(cx.listener(|this, _, _, cx| this.open_login(cx)))
                    .child(
                        div()
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(10.0))
                            .bg(rgb(palette.card))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.0))
                            .text_color(rgb(palette.text))
                            .child("云"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text))
                            .child(account_label),
                    )
                    .child(
                        div()
                            .flex().items_center().gap(px(5.0))
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(account_action)
                            .child(Icon::new(IconSource::builtin(IconKind::ChevronRight), 11.0, palette.text_muted).into_element()),
                    ),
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
            vec!["歌曲".into(), "专辑".into(), "歌手".into()],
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
            let (title, sub, cover, glyph) = match self.hub_lib_kind {
                LibKind::Songs => {
                    let t = &self.tracks[i];
                    (
                        t.title.clone(),
                        format!("{} · {}", t.artist, clock(t.duration)),
                        self.cover_of(i),
                        false,
                    )
                }
                LibKind::Albums => {
                    let a = &albums[i];
                    (
                        a.title.clone(),
                        format!("{} · {} 首", a.artist, a.indices.len()),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        false,
                    )
                }
                LibKind::Artists => {
                    let a = &artists[i];
                    (
                        a.name.clone(),
                        format!("{} 专辑 · {} 首", a.albums.len(), a.indices.len()),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        true,
                    )
                }
            };
            let cover_w = (tw - 16.0).min(th - 52.0).clamp(56.0, 130.0);
            let img: AnyElement = match cover {
                Some(img) => Self::collection_artwork(Some(img), cover_w, palette),
                None => artwork_placeholder(cover_w, rgba(0x1a1d2210))
                    .text_size(px((cover_w * 0.38).max(12.0)))
                    .text_color(rgb(palette.text_muted))
                    .child(if glyph {
                        title.chars().next().unwrap_or('♪').to_string()
                    } else {
                        "♪".into()
                    })
                    .into_any_element(),
            };
            let kind = self.hub_lib_kind;
            let mut tile = div()
                .id(ElementId::Name(format!("hub:tile:{i}").into()))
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
        let labels = ["歌曲", "专辑", "歌手"];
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
            let (title, sub, cover, glyph) = match self.hub_lib_kind {
                LibKind::Songs => {
                    let t = &self.tracks[i];
                    (
                        t.title.clone(),
                        format!("{} · {}", t.artist, clock(t.duration)),
                        self.cover_of(i),
                        false,
                    )
                }
                LibKind::Albums => {
                    let a = &albums[i];
                    (
                        a.title.clone(),
                        format!("{} · {} 首", a.artist, a.indices.len()),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        false,
                    )
                }
                LibKind::Artists => {
                    let a = &artists[i];
                    (
                        a.name.clone(),
                        format!("{} 专辑 · {} 首", a.albums.len(), a.indices.len()),
                        a.indices.first().and_then(|&t| self.cover_of(t)),
                        true,
                    )
                }
            };
            let cover_w = (tw - 16.0).min(th - 52.0).clamp(56.0, 130.0);
            let img: AnyElement = match cover {
                Some(img) => Self::collection_artwork(Some(img), cover_w, palette),
                None => artwork_placeholder(cover_w, rgba(0x1a1d2210))
                    .text_size(px((cover_w * 0.38).max(12.0)))
                    .text_color(rgb(palette.text_muted))
                    .child(if glyph {
                        title.chars().next().unwrap_or('♪').to_string()
                    } else {
                        "♪".into()
                    })
                    .into_any_element(),
            };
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
                            "未命名专辑".to_string()
                        } else {
                            a.title.clone()
                        },
                        a.artist.clone(),
                    )
                })
                .unwrap_or_default(),
            LibKind::Artists => self.artist_shelf
                .get(idx)
                .map(|a| (a.name.clone(), format!("{} 张专辑", a.albums.len())))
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

        let cover_el: AnyElement = match cover {
            Some(img) => Self::collection_artwork(Some(img), cover_size, palette),
            None => {
                let pal = self.displayed_art_light();
                artwork_placeholder(cover_size, linear_gradient(
                    140.0,
                    linear_color_stop(color_alpha(pal[0], 0x22), 0.0),
                    linear_color_stop(color_alpha(pal[2], 0x0c), 1.0),
                ))
                    .into_any_element()
            }
        };

        let playall_focus = self.focus.get("hub.entity.playall", cx);
        let first_track = indices.first().copied();
        let play_all = Button::new(ElementId::Name("hub:entity:playall".into()), "播放全部")
            .variant(ButtonVariant::Primary)
            .focus(&playall_focus)
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(first) = first_track {
                    this.play_index(first, cx);
                }
            }))
            .into_element(palette, metrics);

        let mut rows = div().flex().flex_col().gap(px(1.0));
        for (n, &ti) in indices.iter().enumerate() {
            let t = &self.tracks[ti];
            rows = rows.child(
                div()
                    .id(ElementId::Name(format!("hub:entity:row:{n}").into()))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(38.0))
                    .px(px(6.0))
                    .rounded(px(RadiusScale::CONTROL))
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
                            .child(format!("曲目 · {} 首", indices.len())),
                    )
                    .child(rows),
            )
            .into_any_element()
    }

    fn empty_lyrics(&self, palette: ControlPalette, cx: &mut Context<Self>) -> AnyElement {
        let sources = &self.lyric_sources;
        let (message, detail, action) = if self.lyrics_pending || self.pending_online.is_some() {
            ("正在获取歌词…", None, None)
        } else if self.current_track().is_none() && self.now_online.is_none() {
            let search = Button::new("hub:lyrics:search".into(), "搜索歌曲")
                .leading_icon(IconSource::builtin(IconKind::Search), 14.)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_search(cx);
                }));
            ("选一首歌，查看同步歌词", None, Some(search))
        } else {
            let import = (sources.ready && sources.key.is_some()).then(|| {
                Button::new("hub:lyrics:pick".into(), "导入歌词")
                    .leading_icon(IconSource::builtin(IconKind::Folder), 14.)
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.pick_lyric_file(window, cx);
                    }))
            });
            ("这首歌暂无歌词", sources.status.clone(), import)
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
                col.child(button.pill().variant(ButtonVariant::Recessed).into_element(palette, self.metrics()))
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
        let palette = self.palette();
        let type_w = w;
        let audio_format = self.snapshot_matches_track(&self.snap).then(|| {
            format!("{}  ·  {}", self.snap.spec.codec, source_resolution(&self.snap.spec))
        });
        let output_status = if self.snap.output_reconnecting {
            Some("正在重新连接音频输出…".to_owned())
        } else {
            self.snap
                .output_error
                .as_ref()
                .map(|error| format!("音频输出中断 · {error}"))
        };
        let (track_title, artist) = if let Some(pending) = &self.pending_online {
            let status = if self.now_online.is_some() { "正在缓冲音频" } else { "正在获取音频" };
            (pending.title.clone(), format!("{} · {status}", pending.artist))
        } else if let Some(now) = &self.now_online {
            let artist = if self.online_buffering {
                format!("{} · 正在缓冲音频", now.artist)
            } else if self.now_quality.is_empty() {
                now.artist.clone()
            } else {
                format!("{} · 在线·{}", now.artist, self.now_quality)
            };
            (now.title.clone(), artist)
        } else if let Some(song) = self.online_queue.get(self.online_queue_pos) {
            (song.title.clone(), song.artist.clone())
        } else {
            (
                self.current_track()
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| "未选择曲目".into()),
                self.current_track()
                    .map(|t| match (t.artist.trim(), t.album.trim()) {
                        ("", album) => album.to_owned(),
                        (artist, "") => artist.to_owned(),
                        (artist, album) => format!("{artist} · {album}"),
                    })
                    .unwrap_or_else(|| "从曲库选一首开始".into()),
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
        let hide_side_cover = (self.lyric_style.hides_side_cover() && (!self.reduced || self.lyric_style.is_kinetic()))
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
        let placeholder = linear_gradient(
            140.0,
            linear_color_stop(color_alpha(pal[0], 0x26), 0.0),
            linear_color_stop(color_alpha(pal[2], 0x0d), 1.0),
        );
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
            self.moving_artwork(cover_size, display_cover, placeholder.into(), glow_shadow)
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
                    safe_edges: (52., vertical_pad),
                    corner_radius: canvas_card_radius(w, h),
                    song_id: self.stage_song_id(),
                    album: self.stage_backdrop.album_colors(self.lyric_style),
                    font: self.lyric_fonts.get(self.lyric_style),
                    ink_ready: rain_mode && self.stage_backdrop.ink_ready(&stage.lyrics, self.lyric_time()),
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
                                meta.child(
                                    div()
                                        .id("hub:player:lyric-preview")
                                        .role(gpui::Role::Button)
                                        .aria_label("打开歌词页")
                                        .aria_keyshortcuts("L")
                                        .tab_index(0)
                                        .cursor_pointer()
                                        .rounded(px(RadiusScale::CONTROL))
                                        .hover(move |s| s.bg(rgb(palette.text).opacity(0.045)))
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
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .truncate()
                                                .text_size(px((type_w * 0.026).clamp(12.0, 15.5)))
                                                .line_height(px(20.0)).flex_none()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(palette.text).opacity(0.88))
                                                .child(line_text),
                                        )
                                        .when_some(trans, |col, tr| {
                                            col.child(
                                                div()
                                                    .w_full()
                                                    .truncate()
                                                    .text_size(px(11.0))
                                                    .line_height(px(15.0)).flex_none()
                                                    .text_color(rgb(palette.text_muted).opacity(0.82))
                                                    .child(tr),
                                            )
                                        }),
                                )
                            })
                            .when_some(self.online_play_error.clone().or(output_status), |meta, error| {
                                meta.child(div().text_size(px(12.0)).text_color(rgb(palette.error)).child(error))
                            })
                            .when_some(audio_format.filter(|_| format_reveal > 0.01), |meta, spec| {
                                let dot_color = if !self.snap.output_open {
                                    palette.text_muted
                                } else if self.snap.bit_perfect || self.snap.dsd_dop {
                                    0x9c6ade
                                } else if !self.snap.resampled && self.snap.exact_pcm {
                                    0x2fb36d
                                } else {
                                    0xe59f24
                                };
                                let mut badge_txt = spec;
                                if self.snap.dsd_dop {
                                    badge_txt.push_str(" · DoP");
                                } else if self.snap.dsp_active {
                                    badge_txt.push_str(" · DSP");
                                } else if self.snap.bit_perfect {
                                    badge_txt.push_str(" · Bit-Perfect");
                                }
                                let badge_focus = self.focus.get("hub.play.signal", cx);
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
                                                .max_w_full()
                                                .role(gpui::Role::Button)
                                                .aria_label("信号链路与输出详情")
                                                .tab_index(0)
                                                .track_focus(&badge_focus)
                                                .cursor_pointer()
                                                .px(px(9.0))
                                                .py(px(3.0))
                                                .rounded(px(99.0))
                                                .bg(rgba(palette.elevation().well_bg))
                                                .border_1()
                                                .border_color(rgba(palette.elevation().cap_border))
                                                .hover(move |s| s.bg(rgba(palette.elevation().well_hover)))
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
                                                .gap(px(5.0))
                                                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(dot_color)))
                                                .child(
                                                    div()
                                                        .font_family("Consolas")
                                                        .text_size(px(11.0))
                                                        .text_color(rgb(palette.text_muted))
                                                        .truncate().child(badge_txt),
                                                ),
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
            let back = Button::new("hub:player:back".into(), "返回")
                .with_icon(IconSource::builtin(IconKind::ChevronLeft), 16.)
                .square(true)
                .pill()
                .variant(ButtonVariant::Recessed)
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.hub_focus.focus(window, cx);
                    this.navigate_back(cx);
                }))
                .into_element(if self.lyrics_view { lyric_palette } else { palette }, self.metrics())
                .aria_keyshortcuts("Escape");
            root = root.child(div().absolute().top(px(10.)).left(px(10.)).opacity(tools).child(back));
            root = root.child(div().absolute().top(px(10.0)).right(px(10.0))
                .opacity(tools).flex().items_center().gap(px(6.0))
                .when(self.lyrics_view, |tools| {
                    tools.child(self.scene_button("hub:player:scenes", w < 730., cx))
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
        let offset = preferences.offset_ms;
        let source_label = if !sources.ready {
            "正在读取歌词设置…".into()
        } else {
            preferences.selected().map_or_else(|| "自动匹配".into(), |saved| saved.label.clone())
        };
        let timing = match offset.cmp(&0) {
            std::cmp::Ordering::Less => format!("歌词提前 {} ms", -offset),
            std::cmp::Ordering::Equal => "歌词偏移 0 ms".into(),
            std::cmp::Ordering::Greater => format!("歌词延后 {offset} ms"),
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
        let versions = button("hub:lyrics:versions", if sources.menu_open { "收起版本" } else { "歌词版本" }, sources.menu_open, sources.ready);
        let import = button("hub:lyrics:import", "导入歌词…", false, sources.ready);
        let search = button("hub:lyrics:search", if sources.searching { "正在搜索…" } else { "搜索网易云版本" }, false, sources.ready && !sources.searching);
        let offset_buttons = [
            (button("hub:lyrics:earlier", "提前 100 ms", false, sources.ready && offset > -OFFSET_LIMIT_MS), Some(-100)),
            (button("hub:lyrics:later", "延后 100 ms", false, sources.ready && offset < OFFSET_LIMIT_MS), Some(100)),
            (button("hub:lyrics:reset", "归零", false, sources.ready && offset != 0), None),
        ];
        let choices = if sources.menu_open {
            [
                ("hub:lyrics:auto", "自动匹配", LyricSourceChoice::Automatic, true),
                ("hub:lyrics:imported", "已导入", LyricSourceChoice::Imported, preferences.imported.is_some()),
                ("hub:lyrics:online", "已选在线", LyricSourceChoice::Online, preferences.online.is_some()),
            ].into_iter().filter_map(|(id, label, choice, available)| {
                available.then(|| (button(id, label, choice == preferences.choice, true), choice))
            }).collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let apply = sources.preview.as_ref().filter(|_| sources.menu_open)
            .map(|_| button("hub:lyrics:apply", "使用此版本", true, true));
        let mut controls = div().flex().flex_col().gap(px(6.0))
            .pt(px(8.0)).border_t_1().border_color(color_alpha(palette.text, 0x1a))
            .child(caption(source_label))
            .child(div().flex().flex_wrap().gap(px(4.0))
                .child(versions.on_click(cx.listener(|this, _, _, cx| {
                    this.lyric_sources.menu_open = !this.lyric_sources.menu_open;
                    cx.notify();
                })).into_element(palette, metrics))
                .child(import.on_click(cx.listener(|this, _, window, cx| {
                    this.pick_lyric_file(window, cx);
                })).into_element(palette, metrics)))
            .child(caption(timing))
            .child(div().flex().flex_wrap().gap(px(4.0)).children(offset_buttons.map(|(button, delta)| {
                button.on_click(cx.listener(move |this, _, _, cx| this.change_lyric_offset(delta, cx)))
                    .into_element(palette, metrics)
            })));
        if let Some(status) = &sources.status {
            controls = controls.child(div().text_size(px(12.0))
                .text_color(rgb(palette.text_muted)).child(status.clone()));
        }
        if sources.menu_open {
            controls = controls.child(div().flex().flex_wrap().gap(px(4.0))
                .children(choices.into_iter().map(|(button, choice)| {
                    button.on_click(cx.listener(move |this, _, _, cx| this.use_lyric_source(choice, cx)))
                        .into_element(palette, metrics)
                }))
                .child(search.on_click(cx.listener(|this, _, _, cx| this.search_lyric_versions(cx)))
                    .into_element(palette, metrics)));
            if sources.preview_loading {
                controls = controls.child(caption("正在读取预览…".into()));
            }
            if let (Some(preview), Some(apply)) = (&sources.preview, apply) {
                controls = controls.child(div().flex().flex_col().gap(px(4.0)).p(px(8.0))
                    .rounded(px(RadiusScale::TILE)).bg(color_alpha(palette.text, 0x0c))
                    .child(caption(preview.label.clone()))
                    .children(preview.lyrics.lines.iter().filter(|line| !line.text.trim().is_empty()).take(4)
                        .map(|line| div().line_clamp(2).text_size(px(13.0)).text_color(rgb(palette.text)).child(line.text.clone())))
                    .child(apply.on_click(cx.listener(|this, _, _, cx| this.apply_lyric_preview(cx)))
                        .into_element(palette, metrics)));
            }
            for (index, song) in sources.candidates.iter().enumerate() {
                let id = format!("hub:lyrics:preview:{index}");
                let focus = self.focus.get(&id, cx);
                let mut details = song.artist.clone();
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
                    .child(Button::new(id.into(), "预览").variant(ButtonVariant::Ghost).focus(&focus)
                        .on_click(cx.listener(move |this, _, _, cx| this.preview_lyric_version(candidate.clone(), cx)))
                        .into_element(palette, metrics)));
            }
        }
        controls
    }

    /// Bottom control block shared by the cover and lyrics views.

    fn render_settings_room(&mut self, w: f32, h: f32, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let mode = if self.snap.bit_perfect {
            "WASAPI 独占（bit-perfect）"
        } else {
            match self.snap.mode {
                forma_audio::OutputMode::Exclusive => "WASAPI 独占（非 bit-perfect）",
                forma_audio::OutputMode::Shared => "WASAPI 共享（非 bit-perfect）",
            }
        };
        let row = |k: &str, v: String| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .h(px(30.0))
                .child(
                    div()
                        .w(px(88.0))
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                        .child(k.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(12.5))
                        .text_color(rgb(palette.text))
                        .child(v),
                )
                .into_any_element()
        };
        let section = |title: &str, rows: Vec<AnyElement>| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(palette.text))
                        .child(title.to_string()),
                )
                .children(rows)
                .into_any_element()
        };
        let path = if self.snap.mode == forma_audio::OutputMode::Exclusive {
            "直通"
        } else if self.snap.resampled {
            "应用重采样"
        } else {
            "系统混音"
        };
        let mut rows = vec![
            row("模式", mode.into()),
            row(
                "当前源流",
                format!(
                    "{} / {} ch",
                    source_resolution(&self.snap.spec),
                    self.snap.spec.channels
                ),
            ),
            row(
                "输出流",
                format!(
                    "{} kHz / {} bit · {}",
                    rate_khz(self.snap.output_rate),
                    self.snap.output_bits,
                    path
                ),
            ),
            row("缓冲", format!("{:.2} s", self.snap.buffered)),
            row("欠载", format!("{} 次", self.snap.underruns)),
        ];
        let out_focus = self.focus.get("hub.settings.out", cx);
        let open_dialog = Button::new(ElementId::Name("hub:settings:out".into()), "输出详情…")
            .variant(ButtonVariant::Secondary)
            .focus(&out_focus)
            .on_click(cx.listener(|this, _, window, cx| {
                let trigger = this.focus.get("hub.settings.out", cx);
                this.overlay.update(cx, |o, cx| o.open(&trigger, cx));
                let _ = window;
                cx.notify();
            }))
            .into_element(palette, metrics);
        rows.push(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .mt(px(6.0))
                .child(open_dialog)
                .into_any_element(),
        );

        let theme_label = if self.theme_light { "深色" } else { "浅色" };
        let theme_focus = self.focus.get("hub.settings.theme", cx);
        let theme_btn = Button::new(ElementId::Name("hub:settings:theme".into()), theme_label)
            .variant(ButtonVariant::Ghost)
            .focus(&theme_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.theme_light = !this.theme_light;
                cx.notify();
            }))
            .into_element(palette, metrics);
        let flow_focus = self.focus.get("hub.settings.flow", cx);
        let flow_btn = Button::new(
            ElementId::Name("hub:settings:flow".into()),
            if self.reduced { "减少动效 · 开" } else { "减少动效 · 关" },
        )
        .variant(ButtonVariant::Ghost)
        .focus(&flow_focus)
        .on_click(cx.listener(|this, _, _, cx| {
            this.reduced = !this.reduced;
            cx.notify();
        }))
        .into_element(palette, metrics);
        let look = vec![
            row("主题", if self.theme_light { "暖白" } else { "深色" }.into()),
            row(
                "透明度",
                if self.theme_light {
                    "空间透出极光层"
                } else {
                    "不透明画布"
                }
                .into(),
            ),
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .mt(px(4.0))
                .child(theme_btn)
                .child(flow_btn)
                .into_any_element(),
        ];

        let login_focus = self.focus.get("hub.settings.login", cx);
        let login_btn = Button::new(
            ElementId::Name("hub:settings:login".into()),
            if self.login_confirmed {
                "网易云已登录"
            } else {
                "扫码登录网易云"
            },
        )
        .variant(ButtonVariant::Secondary)
        .focus(&login_focus)
        .on_click(cx.listener(|this, _, _, cx| this.open_login(cx)))
        .into_element(palette, metrics);
        let mut account = vec![row(
            "网易云",
            if self.login_confirmed {
                "已登录 · 会话由系统钥匙串保存"
            } else {
                "未登录 · folia-omni 扫码登录"
            }
            .into(),
        )];
        if h >= 420.0 {
            account.push(row("每日推荐", "登录后自动同步".into()));
            account.push(row("本地解密", "ncm 下载完成后离线解密入库".into()));
        }
        account.push(
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .mt(px(4.0))
                .child(login_btn)
                .into_any_element(),
        );

        let pick_focus = self.focus.get("hub.settings.pick", cx);
        let rescan_focus = self.focus.get("hub.settings.rescan", cx);
        let pick = Button::new(ElementId::Name("hub:settings:pick".into()), "选择文件夹")
            .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.0)
            .variant(ButtonVariant::Secondary)
            .focus(&pick_focus)
            .on_click(cx.listener(|this, _, window, cx| this.pick_library_folder(window, cx)))
            .into_element(palette, metrics);
        let rescan = Button::new(ElementId::Name("hub:settings:rescan".into()), "重新扫描")
            .leading_icon(IconSource::builtin(IconKind::Refresh), 13.5)
            .variant(ButtonVariant::Ghost)
            .focus(&rescan_focus)
            .on_click(cx.listener(|this, _, _, cx| this.rescan_library(cx)))
            .into_element(palette, metrics);
        let manage_focus = self.focus.get("hub.settings.manage", cx);
        let manage = Button::new(ElementId::Name("hub:settings:manage".into()), "多目录与体检")
            .leading_icon(IconSource::builtin(IconKind::Sliders), 13.5)
            .variant(ButtonVariant::Tinted)
            .focus(&manage_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_library_tools(crate::library_mgr::LibraryToolsTab::Folders, cx);
            }))
            .into_element(palette, metrics);
        let dir_label = if self.library_dirs.len() > 1 {
            format!(
                "{}（共 {} 个目录）",
                self.library_dir.display(),
                self.library_dirs.len()
            )
        } else {
            self.library_dir.display().to_string()
        };
        let scan_state = if self.scan_rx.is_some() {
            "扫描中…".to_string()
        } else {
            format!("{} 首", self.tracks.len())
        };
        let library_rows = vec![
            row("目录", dir_label),
            row(
                "支持",
                "FLAC · WAV · MP3 · M4A/AAC · OGG/Opus · ALAC · ncm（自动解密）".into(),
            ),
            row("状态", scan_state),
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(8.0))
                .mt(px(4.0))
                .child(pick)
                .child(rescan)
                .child(manage)
                .into_any_element(),
        ];
        let mut col = div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .p(px(16.0))
            .w_full()
            .child(section("曲库", library_rows))
            .child(div().h(px(1.0)).w(px((w - 32.0).max(120.0))).bg(rgba(0x1a1d220f)))
            .child(section("输出", rows))
            .child(div().h(px(1.0)).w(px((w - 32.0).max(120.0))).bg(rgba(0x1a1d220f)));
        if h >= 380.0 {
            col = col
                .child(section("外观", look))
                .child(div().h(px(1.0)).w(px((w - 32.0).max(120.0))).bg(rgba(0x1a1d220f)));
        }
        col.child(section("账号", account)).into_any_element()
    }

    /* ══════════ Hi-Fi signal path & meters ══════════ */

    pub(crate) fn render_signal_path(&self, header_action: Option<AnyElement>) -> AnyElement {
        let palette = self.palette();
        let (status_label, status_color) = if !self.snap.output_open {
            ("待机", palette.text_muted)
        } else if self.snap.dsd_dop {
            ("DoP v1.1 · 硬件直通", 0x9c6ade)
        } else if self.snap.bit_perfect {
            ("Bit-Perfect · 硬件直通", 0x9c6ade)
        } else if !self.snap.resampled && self.snap.exact_pcm && self.snap.spec.bit_depth > 0 {
            ("无损路径", 0x2fb36d)
        } else {
            ("重采样 / 混音", 0xe59f24)
        };

        let has_track = !self.snap.track.as_os_str().is_empty();
        let codec_upper = self.snap.spec.codec.to_ascii_uppercase();
        let source_desc = if !has_track {
            "未选择曲目".to_owned()
        } else {
            let quality = if self.snap.exact_pcm && (self.snap.spec.sample_rate > 48_000 || self.snap.spec.bit_depth > 16) {
                "Hi-Res"
            } else if self.snap.exact_pcm {
                "无损"
            } else {
                "有损"
            };
            format!("{codec_upper} · {} · {}ch · {quality}", source_resolution(&self.snap.spec), self.snap.spec.channels)
        };
        let decode_desc = if !has_track && !self.snap.output_open {
            "等待音频流".to_owned()
        } else if self.snap.dsd_dop {
            format!("DSD 1-bit 原生流 · DoP v1.1 · 缓冲 {:.2}s", self.snap.buffered)
        } else if codec_upper.starts_with("DSD") {
            format!("DSD 1-bit · 64-tap FIR → PCM · 缓冲 {:.2}s", self.snap.buffered)
        } else {
            format!("Symphonia 32-bit Float · 缓冲 {:.2}s", self.snap.buffered)
        };
        let proc_desc = {
            let vol = if self.snap.dsd_dop {
                "DoP 直通 100%".to_owned()
            } else if (self.snap.volume - 1.0).abs() < 1e-3 {
                "音量 100% 直通".to_owned()
            } else {
                format!("软件音量 {:.0}%", self.snap.volume * 100.0)
            };
            let rs = if self.snap.dsd_dop || !self.snap.resampled {
                "零重采样".to_owned()
            } else {
                format!("Rubato Sinc → {} kHz", rate_khz(self.snap.output_rate))
            };
            if self.snap.dsp_active && !self.snap.dsd_dop {
                format!("{} · {vol} · {rs}", self.snap.dsp_summary)
            } else {
                format!("{vol} · {rs}")
            }
        };
        let out_desc = if !self.snap.output_open {
            self.snap.output_error.as_deref().unwrap_or("等待打开音频设备").to_owned()
        } else {
            let mode = match self.snap.mode {
                forma_audio::OutputMode::Exclusive => "WASAPI 独占",
                forma_audio::OutputMode::Shared => "WASAPI 共享",
            };
            let endpoint = self.snap.route.endpoint.as_deref().unwrap_or("默认端点");
            format!("{mode} · {}k / {}bit · {endpoint}", rate_khz(self.snap.output_rate), self.snap.output_bits)
        };

        let source_dot = if has_track { 0x2fb36d } else { palette.text_muted };
        let decode_dot = if self.snap.dsd_dop {
            0x9c6ade
        } else if self.snap.output_open {
            0x2fb36d
        } else {
            palette.text_muted
        };
        let proc_dot = if !self.snap.output_open {
            palette.text_muted
        } else if self.snap.dsd_dop || (self.snap.bit_perfect && !self.snap.dsp_active) {
            0x9c6ade
        } else if self.snap.dsp_active || self.snap.resampled || self.snap.volume < 0.999 {
            0xe59f24
        } else {
            0x2fb36d
        };
        let out_dot = if self.snap.output_open { status_color } else { palette.text_muted };

        let stages: [(&str, String, u32, bool); 4] = [
            ("音源", source_desc, source_dot, false),
            ("解码", decode_desc, decode_dot, true),
            ("处理", proc_desc, proc_dot, true),
            ("输出", out_desc, out_dot, true),
        ];

        let mut chain_col = div().relative().flex().flex_col().gap(px(5.0));
        if self.snap.output_open || has_track {
            chain_col = chain_col.child(
                div()
                    .absolute()
                    .left(px(3.0))
                    .top(px(8.0))
                    .bottom(px(8.0))
                    .w(px(1.5))
                    .bg(rgba(palette.elevation().hairline)),
            );
        }
        for (label, detail, dot_color, _) in stages {
            chain_col = chain_col.child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .flex_none()
                            .child(div().w(px(7.5)).h(px(7.5)).rounded_full().bg(rgb(dot_color)))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text))
                                    .child(label),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family("Consolas")
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text_muted))
                            .child(detail),
                    ),
            );
        }

        div()
            .w_full()
            .rounded(px(RadiusScale::TILE))
            .p(px(12.0))
            .bg(rgba(palette.glass().plate_sub_tint))
            .border_1()
            .border_color(rgba(palette.elevation().cap_border))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child("信号链路"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(px(99.0))
                                    .bg(color_alpha(status_color, 0x26))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(status_color))
                                    .child(status_label),
                            )
                            .children(header_action),
                    ),
            )
            .child(chain_col)
            .into_any_element()
    }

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
                        .bg(rgba((palette.border << 8) | 0x4c))
                        .overflow_hidden()
                        .child(div().h_full().w(px(track_w * ratio)).rounded(px(3.5)).bg(rgb(fill_color)))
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

        let metric_chip = |label: &'static str, val: String| {
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(RadiusScale::CHIP))
                .px(px(8.0))
                .py(px(4.5))
                .bg(rgba(palette.elevation().well_bg))
                .border_1()
                .border_color(rgba(palette.elevation().hairline))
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
            .rounded(px(RadiusScale::TILE))
            .p(px(12.0))
            .bg(rgba(palette.glass().plate_sub_tint))
            .border_1()
            .border_color(rgba(palette.elevation().cap_border))
            .flex()
            .flex_col()
            .gap(px(7.0))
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
                            .child("频谱与相位仪表"),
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
                    .rounded(px(RadiusScale::CHIP))
                    .py(px(4.0))
                    .bg(rgba(palette.elevation().well_bg))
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
                            .rounded(px(10.0))
                            .p(px(3.0))
                            .bg(rgba(palette.elevation().well_bg))
                            .border_1()
                            .border_color(rgba(palette.elevation().hairline))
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
                                    .child(div().text_size(px(10.5)).text_color(rgb(palette.text_muted)).child("相位相关度"))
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
                                            .bg(rgba((palette.border << 8) | 0x4c))
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top_0()
                                                    .bottom_0()
                                                    .left(px(fill_left))
                                                    .w(px(fill_w))
                                                    .rounded(px(3.0))
                                                    .bg(rgb(corr_color)),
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
                                    .child(metric_chip("响度", lufs_txt))
                                    .child(metric_chip("动态", dr_txt)),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(crate) fn render_dsp_controls(
        &mut self,
        id_prefix: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let inner_w = (width - 24.0).max(200.0);

        let peq_toggle = PillSwitch::new(
            ElementId::Name(format!("{id_prefix}:dsp:peq:toggle").into()),
            self.dsp.peq_enabled,
            &self.focus.get(&format!("{id_prefix}.dsp.peq.toggle"), cx),
        )
        .label("启用 10 段参数均衡")
        .reduced_motion(self.reduced)
        .on_toggle(|this: &mut Self, enabled, _, cx| {
            let mut next = this.dsp.clone();
            next.peq_enabled = enabled;
            this.set_dsp(next, cx);
        })
        .into_element(palette, metrics, cx);

        let preset_chips = [
            ("直通", forma_audio::DspConfig::preset_flat as fn() -> forma_audio::DspConfig),
            ("Harman", forma_audio::DspConfig::preset_harman),
            ("暖声", forma_audio::DspConfig::preset_warm),
            ("人声", forma_audio::DspConfig::preset_vocal),
        ]
        .into_iter()
        .map(|(label, make)| {
            let active = self.dsp.peq_enabled && self.dsp.peq_preset_name == label
                || (!self.dsp.peq_enabled && label == "直通" && self.dsp.peq_preset_name == "直通");
            Chip::new(
                label,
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
        let preset_group = ChipGroup::new(
            ElementId::Name(format!("{id_prefix}:dsp:presets").into()),
            "EQ 预设",
            preset_chips,
        )
        .selection(ChipSelection::Single)
        .into_element(palette, metrics);

        let import_btn = Button::new(ElementId::Name(format!("{id_prefix}:dsp:autoeq:import").into()), "导入 AutoEQ")
            .leading_icon(IconSource::builtin(IconKind::Download), 13.0)
            .variant(ButtonVariant::Secondary)
            .pill()
            .focus(&self.focus.get(&format!("{id_prefix}.dsp.import"), cx))
            .on_click(cx.listener(|this, _, window, cx| this.import_autoeq_file(window, cx)))
            .into_element(palette, metrics);

        let all_flat = self.dsp.preamp_db.abs() < 0.05
            && self.dsp.bands.iter().all(|b| b.gain_db.abs() < 0.05);
        let reset_btn = Button::new(ElementId::Name(format!("{id_prefix}:dsp:eq:reset").into()), "归零")
            .leading_icon(IconSource::builtin(IconKind::Refresh), 12.5)
            .variant(ButtonVariant::Ghost)
            .pill()
            .disabled(all_flat)
            .focus(&self.focus.get(&format!("{id_prefix}.dsp.reset"), cx))
            .on_click(cx.listener(|this, _, _, cx| this.reset_eq_bands(cx)))
            .into_element(palette, metrics);

        // Live EQ acoustic response curve (driven by fluid visual DSP springs)
        let visual_dsp = self.visual_dsp_config();
        let curve_samples = 72usize;
        let curve_freqs: Vec<f32> = (0..curve_samples)
            .map(|i| 20.0 * 1000.0_f32.powf(i as f32 / (curve_samples - 1) as f32))
            .collect();
        let eval_rate = self.snap.output_rate.max(44_100) as f32;
        let curve_db = visual_dsp.bands_response_db(eval_rate, &curve_freqs);
        let log_span = (20_000.0_f32 / 20.0).log2();
        let band_nodes: Vec<(f32, f32)> = visual_dsp
            .bands
            .iter()
            .map(|b| {
                let x = ((b.freq.clamp(20.0, 20_000.0) / 20.0).log2() / log_span).clamp(0.0, 1.0);
                (x, b.gain_db + visual_dsp.preamp_db)
            })
            .collect();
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
        let eq_curve = EqCurve::new(inner_w - 8.0, 68.0)
            .colors(
                curve_color,
                curve_fill,
                (palette.border << 8) | 0x36,
                (palette.border << 8) | 0x6a,
            )
            .data(curve_db, band_nodes, self.dsp.peq_enabled);

        // 10 interactive vertical faders (positions spring-morphed on preset transitions)
        let fader_h = 78.0_f32;
        let rail_pad = 7.0_f32;
        let active_peq = self.dsp.peq_enabled;
        let active_drag_band = self.eq_band_drag.get();
        let mut fader_rack = div().w_full().flex().items_center().justify_between().gap(px(2.0));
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
            let norm = ((gain + 12.0) / 24.0).clamp(0.0, 1.0);
            let thumb_y = rail_pad + (fader_h - 2.0 * rail_pad) * (1.0 - norm);
            let zero_y = fader_h * 0.5;
            let (fill_top, fill_h) = if thumb_y <= zero_y {
                (thumb_y, (zero_y - thumb_y).max(0.0))
            } else {
                (zero_y, (thumb_y - zero_y).max(0.0))
            };
            let fill_color = if active_peq { palette.accent } else { palette.text_muted };
            let is_dragging = active_drag_band == Some(idx);

            let hit_bounds: Rc<Cell<(f32, f32)>> = Rc::new(Cell::new((0.0, fader_h)));
            let hit_paint = hit_bounds.clone();
            let hit_down = hit_bounds.clone();
            let hit_move = hit_bounds.clone();
            let y_to_gain = move |pointer_y: gpui::Pixels, bounds: (f32, f32)| -> f32 {
                let travel = (bounds.1 - 2.0 * rail_pad).max(1.0);
                let local_y = (f32::from(pointer_y) - bounds.0 - rail_pad).clamp(0.0, travel);
                let ratio = 1.0 - local_y / travel;
                ratio * 24.0 - 12.0
            };

            let fader_track = div()
                .id(ElementId::Name(format!("{id_prefix}:dsp:fader:{idx}").into()))
                .relative()
                .w_full()
                .h(px(fader_h))
                .cursor_pointer()
                .rounded(px(6.0))
                .hover(move |s| s.bg(rgba(palette.elevation().well_hover)))
                .when(is_dragging, |el| el.bg(rgba(palette.elevation().well_hover)))
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, _, _| {
                            hit_paint.set((f32::from(bounds.origin.y), f32::from(bounds.size.height)));
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                // Center 0 dB tick mark
                .child(
                    div()
                        .absolute()
                        .left(px(5.0))
                        .right(px(5.0))
                        .top(px(zero_y - 0.5))
                        .h(px(1.0))
                        .bg(rgba((palette.border << 8) | 0x60)),
                )
                // Vertical rail
                .child(
                    div()
                        .absolute()
                        .left_1_2()
                        .ml(px(-2.0))
                        .top(px(rail_pad))
                        .bottom(px(rail_pad))
                        .w(px(4.0))
                        .rounded(px(2.0))
                        .bg(rgba((palette.border << 8) | 0x55)),
                )
                // Active bipolar gain fill
                .when(fill_h > 0.5, |fader| {
                    fader.child(
                        div()
                            .absolute()
                            .left_1_2()
                            .ml(px(-2.0))
                            .top(px(fill_top))
                            .w(px(4.0))
                            .h(px(fill_h))
                            .rounded(px(2.0))
                            .bg(rgb(fill_color)),
                    )
                })
                // Fader cap
                .child(
                    div()
                        .absolute()
                        .left_1_2()
                        .ml(px(-5.5))
                        .top(px(thumb_y - 5.5))
                        .w(px(11.0))
                        .h(px(11.0))
                        .rounded_full()
                        .bg(rgb(0xffffff))
                        .border_2()
                        .border_color(rgb(fill_color)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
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

            fader_rack = fader_rack.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(9.5))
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
                            .text_size(px(9.0))
                            .text_color(rgb(palette.text_muted))
                            .child(freq_lbl),
                    ),
            );
        }

        let extra_bands_note = if self.dsp.bands.len() > 10 {
            format!(" · AutoEQ 共 {} 段", self.dsp.bands.len())
        } else {
            String::new()
        };

        let preamp_focus = self.focus.get(&format!("{id_prefix}.dsp.preamp"), cx);
        let preamp_slider = TactileSlider::new(
            ElementId::Name(format!("{id_prefix}:dsp:preamp").into()),
            visual_dsp.preamp_db.clamp(-12.0, 6.0),
            -12.0,
            6.0,
            &preamp_focus,
            self.preamp_drag.clone(),
            |this: &mut Self, db, _, cx| this.set_eq_preamp(db, cx),
        )
        .label("前置增益")
        .fill(true)
        .step(0.5)
        .reduced_motion(self.reduced)
        .trailing_value(format!("{:+.1} dB", self.dsp.preamp_db))
        .into_element(palette, metrics, cx);

        let auto_preamp_btn = Button::new(
            ElementId::Name(format!("{id_prefix}:dsp:preamp:auto").into()),
            "自动防削波",
        )
        .variant(ButtonVariant::Tinted)
        .pill()
        .focus(&self.focus.get(&format!("{id_prefix}.dsp.preamp.auto"), cx))
        .on_click(cx.listener(|this, _, _, cx| this.apply_auto_preamp(cx)))
        .into_element(palette, metrics);

        let eq_card = div()
            .w_full()
            .rounded(px(RadiusScale::TILE))
            .p(px(12.0))
            .bg(rgba(palette.glass().plate_sub_tint))
            .border_1()
            .border_color(rgba(palette.elevation().cap_border))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(palette.text))
                                    .child("10 段参数均衡"),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(1.5))
                                    .rounded(px(99.0))
                                    .bg(rgba(palette.elevation().well_bg))
                                    .text_size(px(10.0))
                                    .text_color(rgb(palette.text_muted))
                                    .truncate()
                                    .child(self.dsp.peq_preset_name.clone()),
                            ),
                    )
                    .child(peq_toggle),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(preset_group)
                    .child(div().flex().items_center().gap(px(2.0)).child(import_btn).child(reset_btn)),
            )
            .when_some(self.autoeq_error.clone(), |panel, err| {
                panel.child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(color_alpha(0xe24a4a, 0x20))
                        .text_size(px(10.5))
                        .text_color(rgb(0xe24a4a))
                        .child(err),
                )
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .rounded(px(RadiusScale::CHIP))
                    .p(px(4.0))
                    .bg(rgba(palette.elevation().well_bg))
                    .border_1()
                    .border_color(rgba(palette.elevation().hairline))
                    .child(eq_curve)
                    .child(
                        div()
                            .absolute()
                            .left(px(6.0))
                            .top(px(4.0))
                            .bottom(px(4.0))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .font_family("Consolas")
                            .text_size(px(8.5))
                            .text_color(rgb(palette.text_muted))
                            .opacity(0.65)
                            .child("+12")
                            .child("0")
                            .child("-12"),
                    ),
            )
            .child(fader_rack)
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(rgb(palette.text_muted))
                    .child(format!("拖动或滚轮微调 · 右键单段归零{extra_bands_note}")),
            )
            .child(div().h(px(1.0)).w_full().bg(rgba(palette.elevation().hairline)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_none().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child("前置"))
                    .child(div().flex_1().min_w_0().child(preamp_slider))
                    .child(auto_preamp_btn),
            );

        // Card 2: Crossfeed, ReplayGain, and DSD
        let cf_chips = forma_audio::CrossfeedMode::ALL
            .into_iter()
            .map(|mode| {
                Chip::new(
                    mode.label_zh(),
                    self.dsp.crossfeed == mode,
                    cx.listener(move |this, _, _, cx| {
                        let mut next = this.dsp.clone();
                        next.crossfeed = mode;
                        this.set_dsp(next, cx);
                    }),
                )
            })
            .collect();
        let cf_group = ChipGroup::new(
            ElementId::Name(format!("{id_prefix}:dsp:cf").into()),
            "BS2B 耳机交叉馈送",
            cf_chips,
        )
        .selection(ChipSelection::Single)
        .into_element(palette, metrics);

        let cur_rg_badge = self
            .current_track()
            .and_then(|t| {
                t.rg_track_gain
                    .map(|g| format!("音轨 {g:+.1} dB"))
                    .or_else(|| t.rg_album_gain.map(|g| format!("专辑 {g:+.1} dB")))
            })
            .unwrap_or_else(|| "当前曲目无 RG 标签".to_owned());

        let rg_chips = forma_audio::ReplayGainMode::ALL
            .into_iter()
            .map(|mode| {
                Chip::new(
                    mode.label_zh(),
                    self.dsp.replay_gain == mode,
                    cx.listener(move |this, _, _, cx| {
                        let mut next = this.dsp.clone();
                        next.replay_gain = mode;
                        this.set_dsp(next, cx);
                    }),
                )
            })
            .collect();
        let rg_group = ChipGroup::new(
            ElementId::Name(format!("{id_prefix}:dsp:rg").into()),
            "ReplayGain 响度均衡",
            rg_chips,
        )
        .selection(ChipSelection::Single)
        .into_element(palette, metrics);

        let rg_clip_switch = PillSwitch::new(
            ElementId::Name(format!("{id_prefix}:dsp:rg:clip").into()),
            self.dsp.rg_prevent_clipping,
            &self.focus.get(&format!("{id_prefix}.dsp.rg.clip"), cx),
        )
        .label("防削波保护")
        .reduced_motion(self.reduced)
        .on_toggle(|this: &mut Self, prevent, _, cx| {
            let mut next = this.dsp.clone();
            next.rg_prevent_clipping = prevent;
            this.set_dsp(next, cx);
        })
        .into_element(palette, metrics, cx);

        let dsd_tabs = Tabs::new(
            ElementId::Name(format!("{id_prefix}:dsp:dsd:tabs").into()),
            vec!["DoP 直通优先".into(), "PCM 降采样".into()],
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
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx);

        let dsd_badge = if self.snap.dsd_dop {
            ("DoP 直通中", 0x9c6ade)
        } else {
            ("自动协商", palette.text_muted)
        };

        let proc_card = div()
            .w_full()
            .rounded(px(RadiusScale::TILE))
            .p(px(12.0))
            .bg(rgba(palette.glass().plate_sub_tint))
            .border_1()
            .border_color(rgba(palette.elevation().cap_border))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child("BS2B 耳机交叉馈送"))
                            .child(div().text_size(px(10.0)).text_color(rgb(palette.text_muted)).child("缓解耳机头中效应")),
                    )
                    .child(cf_group),
            )
            .child(div().h(px(1.0)).w_full().bg(rgba(palette.elevation().hairline)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child("ReplayGain 响度均衡"))
                            .child(div().font_family("Consolas").text_size(px(10.0)).text_color(rgb(palette.text_muted)).child(cur_rg_badge)),
                    )
                    .child(rg_group)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pt(px(2.0))
                            .child(div().text_size(px(11.0)).text_color(rgb(palette.text)).child("防削波限幅保护"))
                            .child(rg_clip_switch),
                    ),
            )
            .child(div().h(px(1.0)).w_full().bg(rgba(palette.elevation().hairline)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child("DSD 硬解 / DoP"))
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(99.0))
                                    .bg(color_alpha(dsd_badge.1, 0x22))
                                    .text_size(px(10.0))
                                    .text_color(rgb(dsd_badge.1))
                                    .child(dsd_badge.0),
                            ),
                    )
                    .child(dsd_tabs),
            );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(eq_card)
            .child(proc_card)
            .into_any_element()
    }

    /* ══════════ output dialog ══════════ */

    pub fn render_output_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.overlay.read(cx).is_visible();
        if !visible {
            return div().into_any_element();
        }
        let palette = self.palette();
        let metrics = self.metrics();
        let progress = self.overlay.read(cx).progress();
        let focus = self.focus.get("hub.dlg", cx);
        let close_focus = self.focus.get("hub.dlg.close", cx);
        let request = if self.audio_output.mode == forma_audio::OutputMode::Exclusive { "独占优先" } else { "共享模式" };
        let device = self.snap.route.endpoint.as_deref().unwrap_or("等待打开");
        let mix_txt = self
            .snap
            .route
            .mix_format
            .map(|(rate, bits)| format!("{} kHz / {} bit", rate_khz(rate), bits))
            .unwrap_or_else(|| "待探测".to_owned());
        let excl_txt = if let Some(reason) = &self.snap.route.exclusive_error {
            if self.snap.output_open {
                format!("已回退共享 · {reason}")
            } else {
                format!("独占失败 · {reason}")
            }
        } else if self.snap.dsd_dop {
            "DoP v1.1 独占激活".to_owned()
        } else if self.snap.mode == forma_audio::OutputMode::Exclusive && self.snap.output_open {
            "WASAPI 独占激活".to_owned()
        } else {
            "标准共享混音".to_owned()
        };

        let stat_cell = |label: &'static str, value: String| {
            div()
                .flex_1()
                .min_w_0()
                .rounded(px(RadiusScale::CHIP))
                .px(px(10.0))
                .py(px(6.0))
                .bg(rgba(palette.elevation().well_bg))
                .border_1()
                .border_color(rgba(palette.elevation().hairline))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(10.0)).text_color(rgb(palette.text_muted)).child(label))
                .child(
                    div()
                        .truncate()
                        .font_family("Consolas")
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text))
                        .child(value),
                )
        };
        let diag_grid = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(6.0))
                    .child(stat_cell("音频端点", device.to_owned()))
                    .child(stat_cell("请求 / 状态", format!("{request} · {excl_txt}"))),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(6.0))
                    .child(stat_cell("系统混音格式", mix_txt))
                    .child(stat_cell(
                        "环形缓冲 / 欠载",
                        format!("{:.2}s · {} 次", self.snap.buffered, self.snap.underruns),
                    )),
            );

        let close = Button::new(ElementId::Name("hub:dlg.close".into()), "完成")
            .variant(ButtonVariant::Elevated).pill()
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            }))
            .into_element(palette, metrics);
        let meter_w = (464.0 - metrics.card_padding * 2.0 - 2.0).max(320.0);
        let details_content = div()
            .w_full()
            .flex().flex_col().gap(px(8.0))
            .child(diag_grid)
            .child(self.render_signal_path(None))
            .child(self.render_hifi_meters(meter_w));
        Dialog::<Self>::new(ElementId::Name("hub:dlg".into()), "信号链路与输出详情", &focus)
            .width(464.0)
            .content(details_content)
            .action(close)
            .transition(progress)
            .glass(GlassSheet::new("hub.output.glass".into(), GlassTier::Popover)
                .material(SurfaceMaterial::DewFrost)
                .backdrop(self.surface_backdrop(false)))
            .on_close(|this, _window, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            })
            .into_element(palette, metrics, cx)
            .into_any_element()
    }
}

impl AppState {
    /* ══════════ search overlay ══════════ */

    fn render_search_card(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rect = self.visual_card_rect(SEARCH);
        let palette = self.palette();
        let title_size = (rect[3] * 0.34).clamp(10.0, 18.0);
        let focus = self.focus.get(SEARCH_CARD_FOCUS, cx);
        self.canvas_frame(SEARCH, rect, cx)
            .track_focus(&focus).tab_index(0)
            .cursor_pointer()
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
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    this.open_search_from(false, cx);
                }
            }))
            .child(div().relative().size_full().flex().items_center().justify_between()
                .px(px((rect[3] * 0.28).clamp(6.0, 16.0))).gap(px(6.0))
                .child(div().min_w_0().flex().items_center().gap(px(8.0))
                    .child(Icon::new(IconSource::builtin(IconKind::Search), title_size, palette.text).into_element())
                    .child(div().truncate().text_size(px(title_size))
                        .font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child("搜索")))
                .when(rect[2] > 130.0, |row| row.child(div().flex_none()
                    .rounded(px(RadiusScale::CHIP)).px(px(6.0)).py(px(2.0))
                    .bg(color_alpha(palette.surface, 145))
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

    fn library_search_trigger(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let id = LIBRARY_SEARCH_FOCUS;
        let focus = self.focus.get(id, cx);
        let anchor = self.library_search_anchor.clone();
        let content_top = self.content_top;
        let (trigger_opacity, _, _) = search_handoff_opacities(self.search_mix.value());
        let opacity = if self.search_from_library { trigger_opacity } else { 1.0 };
        Button::new(id.into(), "搜索曲库")
            .leading_icon(IconSource::builtin(IconKind::Search), 13.5)
            .variant(ButtonVariant::Recessed)
            .pill()
            .focus(&focus)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_search_from(true, cx);
            }))
            .into_element(self.palette(), self.metrics()).relative().opacity(opacity)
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
        let palette = self.palette();
        let metrics = self.metrics();
        let width = (self.vw - 48.0).clamp(270.0, 640.0);
        let query_empty = self.result_query.trim().is_empty();
        let compact = self.vh < 432.0;
        let height = (self.vh - if compact { 24.0 } else { 96.0 }).clamp(220.0, 564.0);
        let padding = if compact { 14.0 } else { 18.0 };
        let gap = if compact { 7.0 } else { 10.0 };
        let destination = [(self.vw - width) * 0.5, (self.vh - height) * 0.5, width, height];
        let SearchCardPose { rect: [x, y, w, h], radius, opacity } = self.search_card_pose(destination, reveal);
        let result_reveal = self.result_mix.value();
        let local_reveal = self.local_result_mix.value();
        let online_reveal = self.online_result_mix.value();
        self.search_input.update(cx, |input, cx| {
            input.set_palette(palette, cx);
            let controls = if compact { 36.0 + gap } else { 0.0 };
            input.set_width(width - 2.0 * padding - controls - 4.0, cx);
        });
        let close_focus = self.focus.get("hub.search.close", cx);
        let close = Button::new("hub:search:close".into(), "关闭")
            .variant(ButtonVariant::Recessed).pill().focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| this.close_search(cx)));
        let search_header = if compact {
            div().w_full().flex_none().flex().items_center().gap(px(gap))
                .child(self.search_input.clone())
                .child(close.with_icon(IconSource::builtin(IconKind::Close), 14.)
                    .square(true).into_element(palette, metrics))
        } else {
            div().w_full().flex_none().flex().flex_col().gap(px(gap))
                .child(div().flex().items_center().justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(19.0))
                        .text_color(rgb(palette.text)).child("搜索"))
                    .child(close.into_element(palette, metrics)))
                .child(self.search_input.clone())
        };
        let scopes = [SearchScope::All, SearchScope::Local, SearchScope::Online];
        let scope = scopes.iter().position(|scope| *scope == self.search_scope).unwrap_or(0);
        let filters = Tabs::new("hub:search:scope".into(), ["全部", "本地曲库", "网易云"].map(str::to_owned).to_vec(),
            scope, &self.focus.get("hub.search.scope", cx), move |this: &mut Self, index, window, cx| {
                let scope = scopes[index];
                if this.search_scope != scope {
                    this.search_scope = scope;
                    this.search_changed(cx);
                }
                this.search_input.read(cx).focus_handle(cx).focus(window, cx);
            }).variant(TabsVariant::Segmented).reduced_motion(self.reduced).into_element(palette, metrics, cx);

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
        let command_section = self.render_command_palette_section(&self.result_query, cx);
        let generation = self.search_generation;
        let row = |local: bool, index: usize, title: String, detail: String, duration: f64| {
            let selection = if local { SearchSelection::Local(index) } else { SearchSelection::Online(index) };
            let section = if local { "local" } else { "online" };
            div().id(ElementId::Name(format!("hub:search:result:{section}:{index}").into()))
                .w_full().h(px(RESULT_ROW_HEIGHT)).flex_none().px(px(9.0)).gap(px(10.0))
                .flex().items_center().rounded(px(RadiusScale::CONTROL)).cursor_pointer()
                .when(Some(selection) == self.search_selected, |row| row.bg(rgb(palette.surface_hover)))
                .hover(move |row| row.bg(rgb(palette.surface_pressed)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.search_generation == generation {
                        this.choose_search_result(selection, cx);
                    }
                }))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                    .child(div().truncate().text_size(px(13.0)).text_color(rgb(palette.text)).child(title))
                    .child(div().truncate().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(detail)))
                .child(div().flex_none().text_color(rgb(palette.text_muted)).text_size(px(11.0))
                    .child(if duration > 0.0 { clock(duration) } else { String::new() }))
                .child(Button::new(ElementId::Name(format!("hub:search:enqueue:{section}:{index}").into()), "排队")
                    .leading_icon(IconSource::builtin(IconKind::Plus), 11.5)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if this.search_generation == generation {
                            this.queue_search_result(selection, cx);
                        }
                    })).into_element(palette, metrics).px(px(8.0)).py(px(3.0)).flex_none())
        };
        if let Some(commands) = command_section {
            list = list.child(commands);
        }
        let command_only = self.result_query.trim().starts_with('>')
            || self.result_query.trim().starts_with('＞');
        if query_empty {
            list = list.child(header("按歌曲、歌手、专辑搜索，或输入 > 执行全局指令".into()));
        } else if !command_only {
            if !self.search_local.is_empty() {
                list = list.child(reveal_item(header(format!("本地曲库 · {}", self.search_local.len()))
                    .into_any_element(), RESULT_HEADER_HEIGHT, local_reveal));
                for (index, &track) in self.search_local.iter().enumerate() {
                    if let Some(track) = self.tracks.get(track) {
                        list = list.child(reveal_item(row(true, index, track.title.clone(),
                            format!("{} · {}", track.artist, track.album), track.duration)
                            .into_any_element(), RESULT_ROW_HEIGHT, local_reveal));
                    }
                }
            }
            if !self.search_online.is_empty() {
                list = list.child(reveal_item(header(format!("网易云 · {}", self.search_online.len()))
                    .into_any_element(), RESULT_HEADER_HEIGHT, online_reveal));
                for (index, song) in self.search_online.iter().enumerate() {
                    let dl_song = song.clone();
                    let item = row(false, index, song.title.clone(),
                        format!("{} · {}", song.artist, song.album), song.duration)
                        .child(
                            Button::new(ElementId::Name(format!("search:download-track:{index}").into()), "下载单曲")
                                .leading_icon(IconSource::builtin(IconKind::Download), 12.5)
                                .variant(ButtonVariant::Tinted).pill().disabled(self.album_downloading)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.search_generation == generation {
                                        this.download_online_track(dl_song.clone(), cx);
                                    }
                                })).into_element(palette, metrics))
                        .when_some(song.album_id.clone(), |row, id| row.child(
                            Button::new(ElementId::Name(format!("search:download-album:{index}").into()), "下载专辑")
                                .leading_icon(IconSource::builtin(IconKind::Disc), 12.5)
                                .variant(ButtonVariant::Secondary).pill().disabled(self.album_downloading)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.search_generation == generation {
                                        this.download_online_album(id.clone(), cx);
                                    }
                                })).into_element(palette, metrics)));
                    list = list.child(reveal_item(item.into_any_element(), RESULT_ROW_HEIGHT, online_reveal));
                }
            }
            if self.local_search_pending() && self.search_scope != SearchScope::Online {
                list = list.child(header("正在搜索本地曲库…".into()));
            }
            if self.search_loading {
                list = list.child(header("正在搜索网易云…".into()));
            } else if let Some(error) = &self.search_error {
                let retry_focus = self.focus.get("hub.search.retry", cx);
                list = list.child(div().flex().child(Button::new("hub:search:retry".into(), error.clone())
                    .variant(ButtonVariant::Ghost).focus(&retry_focus)
                    .on_click(cx.listener(|this, _, _, cx| this.search_changed(cx)))
                    .into_element(palette, metrics)));
            } else if !self.local_search_pending() && self.search_local.is_empty() && self.search_online.is_empty() {
                list = list.child(header("没有匹配的歌曲。试试其他关键词。".into()));
            }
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
        div().id("hub:search:overlay").absolute().inset_0()
            .bg(color_alpha(0x0b0d10, (80.0 * reveal) as u32))
            .when(self.search_open, |overlay| {
                overlay.occlude().on_click(cx.listener(|this, _, _, cx| this.close_search(cx)))
            })
            .child(div().id("hub:search:panel").absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).overflow_hidden().rounded(px(radius))
                .opacity(panel_opacity).flex().flex_col().gap(px(10.0))
                .child(GlassSheet::new("hub.search.glass".into(), GlassTier::Popover)
                    .material(self.surfaces.get(SurfaceTarget::Search))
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
                                    .child(if self.search_from_library { "搜索曲库" } else { "搜索" }),
                            ),
                    )
                })
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    let input = this.search_input.read(cx);
                    if input.is_composing(cx) { return; }
                    let focus = input.focus_handle(cx);
                    let editing = focus.is_focused(window);
                    match event.keystroke.key.as_str() {
                        key if event.keystroke.modifiers.control && key.eq_ignore_ascii_case("k") => {
                            if this.search_open {
                                focus.focus(window, cx);
                            } else {
                                this.open_search(cx);
                            }
                        }
                        "up" if editing => this.step_search_result(-1, cx),
                        "down" if editing => this.step_search_result(1, cx),
                        "enter" if editing && event.keystroke.modifiers.shift => this.queue_selected_search_result(cx),
                        "enter" if editing => this.play_selected_search_result(cx),
                        "escape" => this.close_search(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().w(px(width)).h(px(height)).flex_none().p(px(padding)).flex().flex_col().gap(px(gap)).opacity(content_opacity)
                .child(search_header)
                .child(filters)
                .when(!self.album_download_status.is_empty(), |panel| panel.child(header(self.album_download_status.clone())))
                .child(list)
                .when(!query_empty && !compact, |panel| panel.child(
                    div().flex().justify_between().gap(px(8.0)).text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
                        .child("↑ ↓ 选择  ·  Enter 播放  ·  Shift+Enter 排队  ·  Esc 关闭")
                        .when(!self.manual_queue.is_empty(), |footer| {
                            footer.child(format!("已排队 {} 首", self.manual_queue.len()))
                        }),
                ))))
            .into_any_element()
    }

}

impl AppState {
    /* ══════════ netease online list overlay ══════════ */

    pub fn render_online_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.online_open {
            return div().into_any_element();
        }
        let palette = self.palette();
        let metrics = self.metrics();
        let title = self.online_title.clone();
        let _songs = self.online_songs.clone();
        let status = self.online_status.clone();
        let close_focus = self.focus.get("hub.online.close", cx);
        let close = Button::new(ElementId::Name("hub:online:close".into()), "关闭")
            .variant(ButtonVariant::Ghost)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.online_open = false;
                cx.notify();
            }))
            .into_element(palette, metrics);

        let viewport = (self.vh - 260.0).clamp(160.0, 520.0);
        self.online_scroll.set_viewport(viewport);
        self.online_scroll
            .set_content(self.online_songs.len() as f32 * 40.0);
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
            |this, delta, _window, _cx| {
                this.online_scroll.scroll_by(delta);
            },
            |this, row, _window, cx| {
                if let Some(song) = this.online_songs.get(row).cloned() {
                    this.online_sel = Some(row);
                    this.play_online(song, cx);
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
                        this.play_online(song, cx);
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
                    let list = VirtualList::new(len, 40.0, 2.0);
                    this.online_scroll
                        .scroll_to(list.scroll_to_item(n, viewport));
                    cx.notify();
                }
            },
            |this, ratio, _window, _cx| {
                this.online_scroll
                    .scroll_to(ratio * this.online_scroll.max_offset());
            },
        )
        .selected(self.online_sel)
        .size(326.0, viewport)
        .row_height(40.0, 2.0)
        .into_element(palette, metrics, cx);
        let more = format!("共 {} 首 · 滚轮/方向键翻阅", self.online_songs.len());

        div()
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
                        .material(SurfaceMaterial::CeramicMatte)
                        .background(palette))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(rgb(palette.text))
                                    .child(title),
                            )
                            .child(div().flex_1())
                            .child(close),
                    )
                    .child(list)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(10.5))
                            .text_color(rgb(palette.text_muted))
                            .child(more)
                            .child(div().flex_1())
                            .child(status),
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
        let palette = self.palette();
        let metrics = self.metrics();
        let close_focus = self.focus.get("hub.login.close", cx);
        let refresh_focus = self.focus.get("hub.login.refresh", cx);
        let status = self.login_status.clone();
        let confirmed = self.login_confirmed;
        let qr = self.login_qr.clone();

        let qr_el: AnyElement = if confirmed {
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
                .child("✓ 已登录")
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
                    .child("二维码准备中…")
                    .into_any_element(),
            }
        };

        let close = Button::new(ElementId::Name("hub:login:close".into()), "关闭")
            .variant(ButtonVariant::Ghost)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| this.close_login(cx)))
            .into_element(palette, metrics);
        let refresh = Button::new(ElementId::Name("hub:login:refresh".into()), "刷新二维码")
            .variant(ButtonVariant::Secondary)
            .focus(&refresh_focus)
            .on_click(cx.listener(|this, _, _, cx| this.refresh_login(cx)))
            .into_element(palette, metrics);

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
                    .relative()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .opacity(login_mix)
                    .w(px(288.0))
                    .p(px(18.0))
                    .rounded(px(RadiusScale::SHEET))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(GlassSheet::new("hub:login:material".into(), GlassTier::Popover)
                        .material(SurfaceMaterial::CeramicMatte)
                        .background(palette))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .text_color(rgb(palette.text))
                                    .child("网易云音乐"),
                            )
                            .child(div().flex_1())
                            .child(close),
                    )
                    .child(qr_el)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(status),
                    )
                    .child(div().flex().flex_row().gap(px(8.0)).child(refresh)),
            )
            .into_any_element()
    }
}

/// Stable per-song seed for angles and positions of the lyric washes.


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

    fn render_settings_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let rect = self.visual_card_rect(3);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(3);
        let [_, _, page_width, page_height] = self.page_rect();
        let content_width = (page_width - 40.0).clamp(1.0, 1060.0);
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
        let title_size = lerp(bar_title, 26.0, page);
        let header_h = title_size * 1.35;
        let header_y = lerp(((bar_h - bar_title * 1.35) * 0.5).max(0.0), 16.0, page);
        let reveal = smooth_progress(page, 0.22, 0.92);
        let focus = self.focus.get("hub:settings:header", cx);
        let header = div().id("hub:settings:header").absolute().top(px(header_y))
            .left(px(inset)).right(px(inset)).h(px(header_h)).flex().items_center()
            .justify_between().cursor_pointer().role(gpui::Role::Button)
            .aria_label(if self.hub_page_open && self.page_owner() == Some(3) { "收起设置" } else { "展开设置" })
            .track_focus(&focus).tab_index(0).rounded(px(RadiusScale::CONTROL))
            .focus_visible(move |style| style.border_1().border_color(rgb(palette.focus_ring)))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                focus.focus(window, cx);
                cx.stop_propagation();
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    this.toggle_settings_card(cx);
                }
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_settings_card(cx);
            }))
            .child(div().flex().items_center().gap(px(8.0))
                .child(Icon::new(IconSource::builtin(IconKind::Settings), title_size, palette.text).into_element())
                .child(div().text_size(px(title_size)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(palette.text)).child("设置")))
            .child(div().relative().w(px(52.0)).h_full().text_size(px(11.0))
                .text_color(rgb(palette.text_muted))
                .child(div().absolute().inset_0().flex().items_center().justify_end().opacity(1.0 - reveal)
                    .child(if self.theme_light { "暖白" } else { "深色" }))
                .child(div().absolute().inset_0().flex().items_center().justify_end().opacity(reveal).child("收起")));
        let mut frame = self.canvas_frame(3, rect, cx);
        if reveal > 0.0 {
            let top = header_y + header_h + 12.0;
            let details_height = (page_height - (16.0 + 26.0 * 1.35 + 12.0)).max(1.0);
            let details = self.render_settings_body(content_width, palette, metrics, cx);
            frame = frame.child(div().absolute().top(px(top)).bottom_0().left(px(inset)).right_0()
                .overflow_hidden().opacity(reveal)
                .child(div().w(px(content_width)).h(px(details_height)).child(details)));
        }
        frame.child(header).into_any_element()
    }

    pub(crate) fn render_output_settings(
        &mut self, details: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>,
    ) -> AnyElement {
        use forma_audio::OutputMode;
        let palette = self.palette();
        let metrics = self.metrics();
        let modes = Tabs::new("hub:output:modes".into(), vec!["WASAPI 共享".into(), "独占优先".into()],
            usize::from(self.audio_output.mode == OutputMode::Exclusive), &self.focus.get("hub.output.modes", cx),
            |this: &mut Self, index, _, cx| {
                let mode = [OutputMode::Shared, OutputMode::Exclusive][index];
                if this.audio_output.mode != mode || !this.snap.output_open {
                    this.audio_output.mode = mode;
                    this.apply_audio_output(cx);
                }
            }).variant(TabsVariant::Segmented).reduced_motion(self.reduced).into_element(palette, metrics, cx);
        let refresh_focus = self.focus.get("hub:output:refresh", cx);
        let refresh = Button::new("hub:output:refresh".into(), "刷新设备")
            .variant(ButtonVariant::Recessed).pill().focus(&refresh_focus)
            .disabled(self.output_list_loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh_output_devices(cx)))
            .into_element(palette, metrics);
        let devices = std::iter::once((None, "跟随系统默认".to_owned())).chain(
            self.output_devices.iter().map(|device| (Some(device.id.clone()), device.name.clone())));
        let mut list = div().flex().flex_col().gap(px(3.0));
        for (index, (id, name)) in devices.enumerate() {
            let key = format!("hub:output:device:{index}");
            let focus = self.focus.get(&key, cx);
            let selected = self.audio_output.device_id == id;
            list = list.child(
                div()
                    .id(ElementId::Name(key.into()))
                    .role(gpui::Role::RadioButton)
                    .aria_label(name.clone())
                    .track_focus(&focus)
                    .tab_index(0)
                    .cursor_pointer()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(RadiusScale::CONTROL))
                    .bg(rgba(if selected {
                        palette.elevation().cap_bg
                    } else {
                        palette.elevation().well_bg
                    }))
                    .border_1()
                    .border_color(rgba(if selected {
                        palette.elevation().cap_border
                    } else {
                        0
                    }))
                    .hover(move |s| s.bg(rgba(palette.elevation().well_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.audio_output.device_id != id || !this.snap.output_open {
                            this.audio_output.device_id = id.clone();
                            this.apply_audio_output(cx);
                        }
                    }))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(rgb(if selected { palette.accent } else { palette.text_muted }))
                                    .opacity(if selected { 1.0 } else { 0.35 }),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.0))
                                    .font_weight(if selected { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                                    .text_color(rgb(palette.text))
                                    .child(name),
                            ),
                    )
                    .when(selected, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(99.0))
                                .bg(color_alpha(palette.accent, 0x22))
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(palette.accent))
                                .child("当前"),
                        )
                    }),
            );
        }
        let status = self.output_list_error.clone().or_else(|| {
            if self.snap.output_reconnecting {
                Some("正在重新连接音频输出…".into())
            } else {
                self.snap.output_error.as_ref().map(|e| format!("输出失败 · {e}"))
            }
        }).or_else(|| {
            self.audio_output.device_id.as_ref().filter(|id|
                !self.output_list_loading && !self.output_devices.iter().any(|device| &device.id == *id))
                .map(|_| "已选设备未连接".to_owned())
        }).or_else(|| self.snap.route.exclusive_error.as_ref().map(|_| "独占协商失败，已回退共享".to_owned()));
        let endpoint = self.snap.route.endpoint.as_deref().unwrap_or("待播放时打开");
        div().flex().flex_col().gap(px(8.0))
            .child(div().flex().flex_wrap().items_center().gap(px(6.0))
                .child(div().w(px(204.0)).child(modes)).child(refresh).child(details))
            .child(list)
            .child(div().text_size(px(11.0)).text_color(rgb(palette.text_muted))
                .child(format!("当前设备 · {endpoint}")))
            .when_some(status, |panel, message| panel.child(
                div().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(message)))
            .into_any_element()
    }

    fn render_settings_body(
        &mut self,
        width: f32,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = |k: &str, v: String| {
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(68.0))
                        .flex_none()
                        .text_size(px(10.5))
                        .text_color(rgb(palette.text_muted))
                        .child(k.to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text))
                        .child(v),
                )
                .into_any_element()
        };
        let section = |title: &str, rows: Vec<AnyElement>| -> AnyElement {
            let mut col = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(14.0))
                .rounded(px(RadiusScale::TILE))
                .bg(color_alpha(palette.surface, 100))
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text))
                        .child(title.to_string()),
                );
            for r in rows {
                col = col.child(r);
            }
            col.into_any_element()
        };

        let pick_focus = self.focus.get("hub.tool.pick", cx);
        let rescan_focus = self.focus.get("hub.tool.rescan", cx);
        let out_focus = self.focus.get("hub.tool.out", cx);
        let theme_focus = self.focus.get("hub.tool.theme", cx);
        let flow_focus = self.focus.get("hub.tool.flow", cx);
        let login_focus = self.focus.get("hub.tool.login", cx);

        let pick = Button::new(ElementId::Name("hub:tool:pick".into()), "选择文件夹")
            .leading_icon(IconSource::builtin(IconKind::FolderPlus), 14.0)
            .variant(ButtonVariant::Secondary)
            .focus(&pick_focus)
            .on_click(cx.listener(|this, _, window, cx| this.pick_library_folder(window, cx)))
            .into_element(palette, metrics);
        let rescan = Button::new(ElementId::Name("hub:tool:rescan".into()), "重新扫描")
            .leading_icon(IconSource::builtin(IconKind::Refresh), 13.5)
            .variant(ButtonVariant::Ghost)
            .focus(&rescan_focus)
            .on_click(cx.listener(|this, _, _, cx| this.rescan_library(cx)))
            .into_element(palette, metrics);
        let out = Button::new(ElementId::Name("hub:tool:out".into()), "输出详情")
            .leading_icon(IconSource::builtin(IconKind::Sliders), 13.5)
            .variant(ButtonVariant::Ghost)
            .focus(&out_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                let trigger = this.focus.get("hub.tool.out", cx);
                this.dialog_focus_pending = true;
                this.overlay.update(cx, |o, cx| o.open(&trigger, cx));
                cx.notify();
            }))
            .into_element(palette, metrics);
        let theme = Button::new(
            ElementId::Name("hub:tool:theme".into()),
            if self.theme_light { "深色" } else { "浅色" },
        )
        .variant(ButtonVariant::Ghost)
        .focus(&theme_focus)
        .on_click(cx.listener(|this, _, _, cx| {
            this.theme_light = !this.theme_light;
            this.save_settings();
            cx.notify();
        }))
        .into_element(palette, metrics);
        let flow = Button::new(
            ElementId::Name("hub:tool:flow".into()),
            if self.reduced { "减少动效 · 开" } else { "减少动效 · 关" },
        )
        .variant(ButtonVariant::Ghost)
        .focus(&flow_focus)
        .on_click(cx.listener(|this, _, _, cx| {
            this.reduced = !this.reduced;
            this.save_settings();
            cx.notify();
        }))
        .into_element(palette, metrics);
        let login = Button::new(
            ElementId::Name("hub:tool:login".into()),
            if self.login_confirmed {
                "网易云已登录"
            } else {
                "扫码登录网易云"
            },
        )
        .variant(ButtonVariant::Ghost)
        .focus(&login_focus)
        .on_click(cx.listener(|this, _, _, cx| this.open_login(cx)))
        .into_element(palette, metrics);

        let manage_focus = self.focus.get("hub.tool.manage", cx);
        let manage = Button::new(ElementId::Name("hub:tool:manage".into()), "曲库管理与体检")
            .leading_icon(IconSource::builtin(IconKind::Sliders), 13.5)
            .variant(ButtonVariant::Tinted)
            .focus(&manage_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_library_tools(crate::library_mgr::LibraryToolsTab::Folders, cx);
            }))
            .into_element(palette, metrics);
        let dir_label = if self.library_dirs.len() > 1 {
            format!(
                "{}（共 {} 个目录）",
                self.library_dir.display(),
                self.library_dirs.len()
            )
        } else {
            self.library_dir.display().to_string()
        };
        let hires_count = self.tracks.iter().filter(|t| t.is_hires()).count();
        let dsd_count = self.tracks.iter().filter(|t| t.spec.codec.starts_with("DSD")).count();
        let library = section(
            "曲库",
            vec![
                row("目录", dir_label),
                row(
                    "统计",
                    format!(
                        "{} 首曲目 · {} 张专辑 · Hi-Res {} · DSD {}",
                        self.tracks.len(),
                        self.album_shelf.len(),
                        hires_count,
                        dsd_count
                    ),
                ),
                row("格式", "FLAC · WAV · DSF/DFF · CUE · ALAC · MP3 · Opus · ncm".into()),
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(pick)
                    .child(rescan)
                    .child(manage)
                    .into_any_element(),
            ],
        );
        let output = section("音频输出", vec![self.render_output_settings(out, cx)]);
        let col_w = if width >= 792.0 {
            (width - 14.0) * 0.5 - 28.0
        } else {
            width - 28.0
        };
        let dsp_section = section("64-bit DSP 调音", vec![self.render_dsp_controls("hub", col_w, cx)]);
        let target = self.settings_surface;
        let mut surface_choices = div().flex().flex_wrap().gap(px(4.0));
        for (index, surface) in SurfaceTarget::ALL.into_iter().enumerate() {
            let id = format!("hub:material:surface:{index}");
            let focus = self.focus.get(&id, cx);
            surface_choices = surface_choices.child(
                Button::new(ElementId::Name(id.into()), surface.label())
                    .variant(if target == surface { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                    .focus(&focus)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_surface = surface;
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        }
        let mut material_choices = div().flex().flex_wrap().gap(px(4.0));
        for material in SurfaceMaterial::ALL {
            let id = format!("hub:material:{}", material.id());
            let focus = self.focus.get(&id, cx);
            material_choices = material_choices.child(
                Button::new(ElementId::Name(id.into()), material.name_zh())
                    .variant(if self.surfaces.get(target) == material { ButtonVariant::Primary } else { ButtonVariant::Ghost })
                    .focus(&focus)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.surfaces.set(target, material);
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        }
        let background_name = self.backdrop_error.clone().or_else(|| {
            self.backdrop_path.as_deref().map(|path| {
                let mut name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                #[cfg(target_os = "windows")]
                if crate::video_backdrop::is_video(path) {
                    if let Some(image) = &self.backdrop_image {
                        let size = image.size(0);
                        name.push_str(&format!(" · {}×{}", size.width.0, size.height.0));
                    } else {
                        name.push_str(" · 视频");
                    }
                    return name;
                }
                if self.backdrop_image.as_ref().is_some_and(|image| image.frame_count() > 1) {
                    name.push_str(" · 动图");
                }
                name
            })
        }).unwrap_or_else(|| "默认".into());
        #[cfg(target_os = "windows")]
        let show_video_quality = self.backdrop_path.as_deref().is_some_and(crate::video_backdrop::is_video);
        #[cfg(not(target_os = "windows"))]
        let show_video_quality = false;
        let video_quality_label = if self.video_backdrop_save_resources {
            "视频 · 省资源"
        } else {
            "视频 · 屏幕像素"
        };
        let background_actions = div().flex().flex_wrap().gap(px(6.0))
            .child(Button::new("hub:background:choose".into(), if cfg!(windows) { "选择图片或 MP4" } else { "选择图片或动图" })
                .variant(ButtonVariant::Secondary)
                .on_click(cx.listener(|this, _, window, cx| this.pick_backdrop(window, cx)))
                .into_element(palette, metrics))
            .when(cfg!(windows), |actions| actions.child(
                Button::new("hub:background:desktop".into(), if self.desktop_backdrop { "关闭透出桌面" } else { "透出桌面" })
                    .variant(if self.desktop_backdrop { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_desktop_backdrop(cx)))
                    .into_element(palette, metrics)))
            .child(
                Button::new(
                    "hub:desktop-lyrics:toggle".into(),
                    if self.desktop_lyrics.is_some() { "关闭桌面歌词" } else { "桌面歌词" },
                )
                .variant(if self.desktop_lyrics.is_some() { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                .on_click(cx.listener(|this, _, window, cx| this.toggle_desktop_lyrics(window, cx)))
                .into_element(palette, metrics),
            )
            .when(self.desktop_lyrics.is_some(), |actions| {
                actions.child(
                    Button::new(
                        "hub:desktop-lyrics:lock".into(),
                        if self.desktop_lyrics_locked { "解除歌词穿透" } else { "锁定歌词穿透" },
                    )
                    .variant(if self.desktop_lyrics_locked { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                    .on_click(cx.listener(|this, _, _, cx| {
                        let next = !this.desktop_lyrics_locked;
                        this.set_desktop_lyrics_locked(next, cx);
                    }))
                    .into_element(palette, metrics),
                )
            })
            .when(show_video_quality, |actions| actions.child(
                Button::new("hub:background:video-quality".into(), video_quality_label)
                    .variant(ButtonVariant::Secondary)
                    .focus(&self.focus.get("hub:background:video-quality", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.video_backdrop_save_resources = !this.video_backdrop_save_resources;
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_element(palette, metrics)))
            .child(Button::new("hub:background:reset".into(), "恢复默认")
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|this, _, _, cx| this.clear_backdrop(cx)))
                .into_element(palette, metrics));
        let mut stage_backdrop_choices = div().flex().flex_wrap().gap(px(6.0));
        for style in crate::lyrics_page::LyricStyle::CURATED {
            stage_backdrop_choices = stage_backdrop_choices.child(
                Button::new(
                    ElementId::Name(format!("hub:stage-scene:{}", style.id()).into()),
                    style.scene_label_zh(),
                )
                .variant(if self.lyric_style == style {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_stage_scene(style, cx);
                }))
                .into_element(palette, metrics),
            );
        }
        let look = section(
            "外观",
            vec![
                row(
                    "主题",
                    if self.theme_light { "暖白" } else { "深色" }.to_string(),
                ),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(theme)
                    .child(flow)
                    .into_any_element(),
                row("沉浸场景与歌词", self.lyric_style.scene_label_zh().to_owned()),
                stage_backdrop_choices.into_any_element(),
                row("全景壁纸", background_name),
                background_actions.into_any_element(),
                row("卡片与播放栏材质", String::new()),
                surface_choices.into_any_element(),
                row(target.label(), self.surfaces.get(target).name_zh().to_owned()),
                material_choices.into_any_element(),
            ],
        );
        let account = section(
            "账号",
            vec![
                row(
                    "网易云",
                    if self.login_confirmed { "已登录" } else { "未登录" }.to_string(),
                ),
                div().flex().child(login).into_any_element(),
            ],
        );

        let groups = if width >= 792.0 {
            div().flex().items_start().gap(px(14.0))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(14.0)).child(output).child(library).child(account))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(14.0)).child(dsp_section).child(look))
        } else {
            div().flex().flex_col().gap(px(12.0)).child(output).child(dsp_section).child(library).child(look).child(account)
        };
        div()
            .id("hub:settings:scroll")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.hub_settings_scroll)
            .child(groups.pb(px(16.0)))
            .into_any_element()
    }

}



//! v8 spatial hub: one space, four cards, spring camera, whole-card expansion.
//!
//! Card click #1 focuses (camera follow, others dim). Click #2 on the focused
//! card opens its room: the whole card glides to the left slot while the panel
//! unfolds to the right in the same space. On return the expanded card lands in
//! place immediately; the other three fly back in from outside the viewport.

use forma_ui::{
    AetherPreset, AetherQuality, Button, ButtonVariant, ControlMetrics, ControlPalette, Dialog,
    ElasticBar, ElasticBarItem, IconButton, IconKind, Image, ListControl, ListItem, MaterialSpec,
    MediaScrubber, MotionPreset, MotionValue, Slider, VirtualList,
};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, AnyElement, ClickEvent,
    Context, ElementId, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ScrollDelta, ScrollEvent, Window,
};

use crate::lyrics_page::LyricStyle;
use crate::netease;
use crate::state::AppState;
use crate::visual::clock;

pub const SPACE_INSET: f32 = 20.0;
pub const BAR_H: f32 = 56.0;
pub const BAR_GAP: f32 = 8.0;
/// World rectangles for the queue, local library, playback, settings and recommendations.
pub const ENTITY_COUNT: usize = 5;
const RECOMMENDATIONS: usize = 4;
const ENTITY_RECTS: [[f32; 4]; ENTITY_COUNT] = [
    [296.0, 32.0, 342.0, 142.0],
    [-638.0, -264.0, 366.0, 528.0],
    [-248.0, -264.0, 520.0, 528.0],
    [296.0, 194.0, 342.0, 70.0],
    [296.0, -264.0, 342.0, 276.0],
];
const CAMPAN_X: f32 = 900.0;
const CAMPAN_Y: f32 = 400.0;
pub const ZMIN: f32 = 0.28;
const OVERVIEW_CENTER_X: f32 = 0.0;
const ZMAX: f32 = 2.6;
const COMPACT_TRANSPORT_H: f32 = 64.0;
const EXPANDED_TRANSPORT_H: f32 = 168.0;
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
enum QAction {
    Online(netease::OnlineSong),
    Local(usize),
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

const CARD_RADIUS: f32 = 12.0;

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
        self.cards[index].sample((reveal - self.from_reveal) / (self.to_reveal - self.from_reveal))
    }
}

pub(crate) struct PlayHandoff {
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
    let mut order = [0, 1, 3, RECOMMENDATIONS, 2];
    if let Some(offset) = order.iter().position(|&index| Some(index) == front) {
        order[offset..].rotate_left(1);
    }
    order
}

#[cfg(test)]
#[test]
fn expanding_card_is_drawn_after_its_siblings() {
    assert_eq!(canvas_draw_order(Some(1)), [0, 3, RECOMMENDATIONS, 2, 1]);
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

#[test]
fn release_year_reads_unix_millis() {
    assert_eq!(release_year(0), None);
    assert_eq!(release_year(-1), None);
    // 2024-03-15T00:00:00Z
    assert_eq!(release_year(1_710_460_800_000), Some(2024));
    // 2019-12-31T23:59:59Z
    assert_eq!(release_year(1_577_836_799_000), Some(2019));
}

const ONLINE_QUALITIES: [(netease::Quality, &str); 5] = [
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

fn transport_reveal(page: f32) -> (f32, f32) {
    let t = ((page - 0.15) / 0.85).clamp(0.0, 1.0);
    let mix = t * t * (3.0 - 2.0 * t);
    (1.0 - mix, mix)
}

fn rect_lerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
        lerp(a[3], b[3], t),
    ]
}

fn preset_params(preset: AetherPreset) -> forma_ui::AetherParams {
    MaterialSpec::preset(preset, AetherQuality::Standard).params
}

fn tint_rgba(tint: [f32; 3], alpha: u32) -> gpui::Rgba {
    let r = (tint[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (tint[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (tint[2].clamp(0.0, 1.0) * 255.0) as u32;
    rgba((r << 24) | (g << 16) | (b << 8) | alpha)
}

/// Fill driven by the Aether preset transmission (not a generic white).
fn preset_fill(preset: AetherPreset, scale: f32) -> gpui::Rgba {
    let p = preset_params(preset);
    let a = ((0.16 + 0.62 * p.transmission) * scale).clamp(0.0, 1.0);
    tint_rgba(p.tint, (a * 255.0) as u32)
}

/// Near-opaque panel fill: same tint, explicit alpha.
fn preset_solid(preset: AetherPreset, alpha: u32) -> gpui::Rgba {
    tint_rgba(preset_params(preset).tint, alpha)
}

fn preset_border(preset: AetherPreset) -> gpui::Rgba {
    let p = preset_params(preset);
    let a = (0.30 + 0.45 * p.diffusion).clamp(0.0, 1.0);
    tint_rgba(p.tint, (a * 255.0) as u32)
}

impl AppState {
    fn glass(&self, preset: AetherPreset, scale: f32) -> gpui::Rgba {
        if self.theme_light {
            preset_fill(preset, scale)
        } else {
            rgba(0x232933e6)
        }
    }

    fn glass_solid(&self, preset: AetherPreset, alpha: u32) -> gpui::Rgba {
        if self.theme_light {
            preset_solid(preset, alpha)
        } else {
            rgba(0x1c2129f5)
        }
    }

    fn glass_border(&self, preset: AetherPreset) -> gpui::Rgba {
        if self.theme_light {
            preset_border(preset)
        } else {
            rgba(0xffffff1f)
        }
    }
}

pub struct AlbumGroup {
    online_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub published: Option<i64>,
    pub indices: Vec<usize>,
}

pub struct ArtistGroup {
    pub name: String,
    pub albums: Vec<String>,
    pub indices: Vec<usize>,
}

/// Album publish time is stored in Unix milliseconds; show only the calendar
/// year (UTC) in the shelf caption.
fn release_year(ms: i64) -> Option<i32> {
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
    for (i, t) in tracks.iter().enumerate() {
        if let Some(a) = out.iter_mut().find(|a| a.title == t.album && a.online_id == t.online_album_id) {
            a.indices.push(i);
            if a.published.is_none() {
                a.published = t.published;
            }
        } else {
            out.push(AlbumGroup {
                online_id: t.online_album_id.clone(),
                title: t.album.clone(),
                artist: t.album_artist.clone().unwrap_or_else(|| t.artist.clone()),
                published: t.published,
                indices: vec![i],
            });
        }
    }
    out
}

pub fn artist_groups(tracks: &[forma_library::Track]) -> Vec<ArtistGroup> {
    let mut out: Vec<ArtistGroup> = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        if let Some(a) = out.iter_mut().find(|a| a.name == t.artist) {
            if !a.albums.contains(&t.album) {
                a.albums.push(t.album.clone());
            }
            a.indices.push(i);
        } else {
            out.push(ArtistGroup {
                name: t.artist.clone(),
                albums: vec![t.album.clone()],
                indices: vec![i],
            });
        }
    }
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

fn rate_khz(rate: u32) -> f64 {
    f64::from(rate) / 1000.0
}

fn chain_text(snap: &forma_audio::Snapshot) -> String {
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
        } else if snap.output_bits < snap.spec.bit_depth {
            "位深受限"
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
        let how = if snap.resampled { "应用重采样" } else { "系统混音" };
        format!(
            "WASAPI 共享（{}，非 bit-perfect）· {} → {} kHz",
            how,
            rate_khz(snap.spec.sample_rate),
            rate_khz(snap.output_rate)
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

    fn entity_screen_rect(&self, i: usize, k: f32) -> [f32; 4] {
        let cam = self.hub_canvas.camera();
        let r = ENTITY_RECTS[i];
        let p = cam.world_to_screen([r[0], r[1]]);
        [p[0], p[1], r[2] * cam.zoom * k, r[3] * cam.zoom * k]
    }

    fn hit_entity(&self, local: [f32; 2]) -> Option<usize> {
        canvas_draw_order(self.canvas_front_card()).into_iter().rev().find(|&i| {
            let [x, y, w, h] = self.visual_card_rect(i);
            let [local_x, local_y] = [local[0] - x, local[1] - y];
            let radius = CARD_RADIUS.min(w * 0.5).min(h * 0.5);
            self.entity_fade(i) > 0.05
                && (0.0..=w).contains(&local_x)
                && (0.0..=h).contains(&local_y)
                && (local_x - local_x.clamp(radius, w - radius)).powi(2)
                    + (local_y - local_y.clamp(radius, h - radius)).powi(2) <= radius.powi(2)
        })
    }

    /* ══════════ tick ══════════ */

    pub fn hub_tick(&mut self, dt: f32, cx: &mut Context<Self>) -> bool {
        let (sw, sh) = self.space_size();
        let old_viewport = self.hub_canvas.viewport;
        let is_overview = self.hub_card_focus.is_none()
            && self.hub_page_target.is_none()
            && (self.hub_canvas.zoom.target - Self::fit_zoom_for(old_viewport)).abs() < 0.01
            && (self.hub_canvas.center[0].target - OVERVIEW_CENTER_X).abs() < 0.1
            && self.hub_canvas.center[1].target.abs() < 0.1;
        self.hub_canvas.viewport = [sw, sh];
        if (!self.hub_fitted || (is_overview && old_viewport != [sw, sh]))
            && sw > 320.0 && sh > 240.0
        {
            let z = self.fit_zoom();
            self.hub_canvas.focus([OVERVIEW_CENTER_X, 0.0], z);
            self.hub_canvas.settle_to_target();
            self.hub_fitted = true;
        }
        self.clamp_camera();
        // Capture the canvas before the camera advances. The surrounding
        // cards use the same screen-space progress as the expanding card.
        let page_target = if self.hub_page_open { 1.0 } else { 0.0 };
        let page_changed = page_target != self.page_mix.target();
        let viewport_changed = old_viewport != [sw, sh];
        if viewport_changed && self.hub_returning && self.page_origin_camera.is_none() {
            self.hub_canvas.focus([OVERVIEW_CENTER_X, 0.0], self.fit_zoom());
        }
        let rebase = viewport_changed && self.hub_card_path.is_some();
        let old_cards = (self.hub_play_handoff.is_none() && (page_changed || rebase))
            .then(|| std::array::from_fn::<_, ENTITY_COUNT, _>(|index| self.visual_card_rect(index)));
        let camera_moving = if self.reduced {
            self.hub_canvas.settle_to_target()
        } else {
            self.hub_canvas.step(dt)
        };
        let mut active = camera_moving;
        for motion in [&mut self.page_mix, &mut self.pl_mix, &mut self.lyrics_mix, &mut self.recommendation_mix] {
            if motion.is_reduced() != self.reduced {
                motion.set_reduced(self.reduced);
                active = true;
            }
        }
        self.art_light_mix.set_reduced(self.reduced);
        let stage_song = self.stage_song_id();
        if self.song_palette != self.art_light_to || stage_song != self.stage_seed_to {
            if stage_song != self.stage_seed_to {
                self.stage_seed_from = if self.stage_seed_to == 0 { stage_song } else { self.stage_seed_to };
                self.stage_seed_to = stage_song;
            }
            self.art_light_from = self.displayed_art_light();
            self.art_light_to = self.song_palette;
            self.art_light_mix.jump_to(0.0);
            self.art_light_mix.retarget(1.0);
        }
        active |= self.art_light_mix.step(dt);
        if self.art_light_mix.is_settled() { self.stage_seed_from = self.stage_seed_to; }

        for i in 0..ENTITY_COUNT {
            if self.hub_in_delay[i] > 0.0 {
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

        if let Some(handoff) = &mut self.hub_play_handoff {
            if handoff.progress.is_reduced() != self.reduced {
                handoff.progress.set_reduced(self.reduced);
            }
            active |= handoff.progress.step(dt);
            if handoff.progress.is_settled() {
                let forward = handoff.progress.target() > 0.5;
                self.hub_play_handoff = None;
                if forward {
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
                            self.play_overview_target()
                        };
                        if (page_target - reveal).abs() > 1e-4 {
                            self.play_morph =
                                Some(PlayMorph::new(cards[2], to, reveal, page_target));
                        }
                    } else if page_target > 0.0 {
                        self.play_morph = None;
                        self.play_closing = false;
                    }
                }
                if let Some((owner, old_cards)) = self.page_owner().zip(old_cards) {
                    if page_target != reveal {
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
                self.hub_slot_delay[i] -= dt;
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
                if s.step(dt) {
                    active = true;
                }
            }
        }

        active
    }

    fn start_card_return(&mut self, root: usize) {
        let (sw, sh) = self.space_size();
        for i in 0..ENTITY_COUNT {
            if i == root {
                self.hub_in[i].jump_to(1.0);
                self.hub_in_off[i] = [0.0, 0.0];
                self.hub_in_delay[i] = 0.0;
            } else {
                self.hub_in[i].jump_to(0.0);
                let r = ENTITY_RECTS[i];
                let sx = if r[0] + r[2] * 0.5 >= 0.0 { 1.0 } else { -1.0 };
                let sy = if r[1] + r[3] * 0.5 >= 0.0 { 1.0 } else { -1.0 };
                self.hub_in_off[i] = [
                    sx * (sw * 0.58 + 220.0),
                    sy * (sh * 0.46 + 200.0),
                ];
                self.hub_in_delay[i] = 0.02 + i as f32 * 0.055;
            }
        }
    }

    /* ══════════ interaction ══════════ */

    pub fn hub_key(&mut self, key: &str, cx: &mut Context<Self>) {
        match key {
            "escape" | "backspace" => {
                if self.hub_play_handoff.is_some() {
                    self.redirect_play_handoff(false, cx);
                    return;
                }
                if self.play_settings_open {
                    self.play_settings_open = false;
                    cx.notify();
                    return;
                }
                if self.settings_open {
                    self.settings_open = false;
                    cx.notify();
                    return;
                }
                if !self.hub_stack.is_empty() {
                    self.hub_close_top(cx);
                } else if self.hub_album.is_some() || self.hub_playlist.is_some() {
                    self.close_collection_detail(cx);
                } else if self.hub_card_focus.is_some() || self.hub_page_target.is_some() {
                    self.unfocus(cx);
                }
            }
            "space" if self.hub_page_open && self.page_owner() == Some(2) => {
                self.toggle_play_in(false, cx);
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
        ((width - 32.0) / 1276.0)
            .min((height - 100.0) / 528.0)
            .clamp(ZMIN, 1.14)
    }

    fn page_rect(&self) -> [f32; 4] {
        let (sw, sh) = self.space_size();
        let width = (sw - 32.0).clamp(1.0, 1480.0);
        [(sw - width) / 2.0, 46.0, width, (sh - 58.0).max(1.0)]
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

    fn card_page_progress(&self, index: usize) -> f32 {
        if let Some(handoff) = &self.hub_play_handoff {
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
                ((0.40 - handoff.source_progress) / 0.40).clamp(0.0, 1.0)
            } else {
                1.0
            };
            return initial * (1.0 - t);
        }
        match self.page_owner() {
            Some(o) if o != i => ((0.40 - self.page_progress()) / 0.40).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }

    pub(crate) fn focus_entity(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.page_owner() == Some(2) && self.page_progress() > 0.001 {
            self.play_closing = true;
        }
        let r = ENTITY_RECTS[i];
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
            [r[0] + r[2] * 0.5, r[1] + r[3] * 0.5],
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
        }
        if self.page_origin_camera.is_none() && !self.hub_returning {
            let camera = self.hub_canvas.camera();
            self.page_origin_camera = Some((camera.center, camera.zoom));
        }
        if index == 3 {
            self.refresh_output_devices(cx);
        }
        let [x, y, width, height] = ENTITY_RECTS[index];
        self.hub_card_focus = Some(index);
        self.hub_page_target = Some(index);
        self.hub_page_open = true;
        self.hub_page_wheel_zoom = PAGE_FOCUS_ZOOM;
        self.hub_returning = false;
        self.hub_canvas.focus([x + width / 2.0, y + height / 2.0], PAGE_FOCUS_ZOOM);
        cx.notify();
    }

    fn activate_canvas_card(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == 3 || (self.hub_card_focus == Some(index) && self.page_owner() == Some(index)) {
            self.open_canvas_page(index, cx);
        } else {
            self.focus_entity(index, cx);
        }
    }

    fn unfocus(&mut self, cx: &mut Context<Self>) {
        self.play_settings_open = false;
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
        let (center, zoom) = self.page_origin_camera.unwrap_or(([OVERVIEW_CENTER_X, 0.0], self.fit_zoom()));
        self.hub_canvas.focus(center, zoom);

        cx.notify();
    }

    pub fn hub_click(&mut self, local: [f32; 2], cx: &mut Context<Self>) {
        if self.hub_play_handoff.is_some() {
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
        // Once the card has zoomed into its page, clicks inside it belong to the
        // page controls, not to the camera.
        if self.hub_card_focus.is_some()
            || self.page_owner().is_some()
        {
            if self.page_progress() > 0.05 && self.inside_page(local) {
                return;
            }
        }
        if let Some(i) = self.hit_entity(local) {
            self.activate_canvas_card(i, cx);
        } else {
            self.unfocus(cx);
        }
    }

    pub(crate) fn goto_play_room(&mut self, cx: &mut Context<Self>) {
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
        let source = self.page_owner().filter(|_| self.page_progress() > 0.0);
        let mut progress = MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring();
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
        self.hub_play_handoff = Some(PlayHandoff {
            progress,
            source,
            source_rect: source.map_or([0.0; 4], |i| self.visual_card_rect(i)),
            source_target_rect: source.map_or([0.0; 4], |i| {
                Self::projected_card(i, forma_ui::Camera::new(self.hub_canvas.viewport, ZMAX * 0.86, [12.0, 0.0]))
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
        let mut prog = MotionValue::new(0.0, MotionPreset::Focus);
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
            LibKind::Albums => album_groups(&self.tracks).len(),
            LibKind::Artists => artist_groups(&self.tracks).len(),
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
        let mut prog = MotionValue::new(0.0, MotionPreset::Focus);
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

    fn zoom_from_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.compact_seek_preview.get().is_some() || self.full_seek_preview.get().is_some() {
            return;
        }
        if self.search_open || self.login_open || self.overlay.read(cx).is_visible() {
            return;
        }
        let lines = match event.delta {
            ScrollDelta::Lines(point) => point.y,
            ScrollDelta::Pixels(point) => f32::from(point.y) / 36.0,
        };
        if lines.abs() < 1e-3 {
            return;
        }
        if self.hub_album.is_some() && self.page_owner() == Some(1) {
            return;
        }
        if self.hub_play_handoff.is_some() {
            self.redirect_play_handoff(lines > 0.0, cx);
            return;
        }
        let local = [
            f32::from(event.position.x) - SPACE_INSET,
            f32::from(event.position.y) - SPACE_INSET,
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
            self.hub_page_target = self.hit_entity(local);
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
            let [x, y, width, height] = ENTITY_RECTS[owner];
            self.hub_canvas.focus([x + width / 2.0, y + height / 2.0], target);
        } else {
            self.hub_canvas.zoom_at(target, local);
        }
        self.clamp_camera();
        cx.notify();
    }

    pub fn render_hub(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let exps = self.hub_stack.clone();
        let capture_zoom = cx.listener(|this, event: &ScrollEvent, _, cx| {
            if this.search_open || this.login_open || this.online_open || this.overlay.read(cx).is_visible() {
                return;
            }
            let down = match event.delta {
                ScrollDelta::Lines(p) => p.y < 0.0 && p.y.abs() >= p.x.abs(),
                ScrollDelta::Pixels(p) => p.y < px(0.0) && p.y.abs() >= p.x.abs(),
            };
            let now = std::time::Instant::now();
            if down && this.album_wheel_close.is_some_and(|last| now.duration_since(last).as_millis() < 180) {
                this.album_wheel_close = Some(now);
                cx.stop_propagation();
                return;
            }
            if down && this.hub_album.is_some() && this.page_owner() == Some(1) {
                let list = &this.album_tracks_scroll;
                let can_scroll = list.bounds().contains(&event.position)
                    && list.max_offset().y + list.offset().y > px(1.0);
                if event.modifiers.control || !can_scroll {
                    this.album_wheel_close = Some(now);
                    this.close_collection_detail(cx);
                    cx.stop_propagation();
                }
                return;
            }
            if event.modifiers.control {
                this.zoom_from_wheel(event, cx);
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
            .rounded(px(8.0))
            .overflow_hidden()
            .when(self.backdrop_image.is_none() && !self.desktop_backdrop, |space| {
                space.bg(rgb(self.palette().canvas))
            })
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
                if this.search_open && key == "escape" {
                    this.close_search(cx);
                    return;
                }
                this.hub_key(key, cx);
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                this.zoom_from_wheel(ev, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    this.hub_focus.focus(window, cx);
                    if !this.hub_stack.is_empty() {
                        return;
                    }
                    let local = [
                        f32::from(ev.position.x) - SPACE_INSET,
                        f32::from(ev.position.y) - SPACE_INSET,
                    ];
                    // Dragging on a card (slider/knob) belongs to its controls, never to
                    // the camera; only empty canvas pans.
                    if this.hit_entity(local).is_some()
                        || (this.page_progress() > 0.05 && this.inside_page(local))
                    {
                        return;
                    }
                    this.hub_drag = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    this.hub_drag_moved = 0.0;
                    this.hub_canvas.stop_inertia();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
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
                this.hub_canvas.pan_by([dx, dy]);
                this.clamp_camera();
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, _cx| {
                    this.hub_drag = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, _cx| {
                    this.hub_drag = None;
                }),
            )
            .on_click(cx.listener(|this, ev: &ClickEvent, _window, cx| {
                if this.hub_drag_moved > 6.0 {
                    return;
                }
                let p = ev.position();
                let local = [
                    f32::from(p.x) - SPACE_INSET,
                    f32::from(p.y) - SPACE_INSET,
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

        let toolbar = div().absolute().top(px(SPACE_INSET)).left(px(SPACE_INSET + 16.0))
            .child(self.search_trigger(false, cx));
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
            .child(toolbar)
            .into_any_element()
    }

    /* ══════════ canvas home: three weighted entities + periphery ══════════ */

    fn projected_card_at_camera_target(&self, index: usize) -> [f32; 4] {
        let camera = forma_ui::Camera::new(
            self.hub_canvas.viewport, self.hub_canvas.zoom.target,
            [self.hub_canvas.center[0].target, self.hub_canvas.center[1].target],
        );
        Self::projected_card(index, camera)
    }

    fn play_overview_target(&self) -> [f32; 4] {
        let camera = forma_ui::Camera::new(
            self.hub_canvas.viewport,
            self.hub_canvas.zoom.target,
            [
                self.hub_canvas.center[0].target,
                self.hub_canvas.center[1].target,
            ],
        );
        Self::projected_card(2, camera)
    }

    fn projected_card(index: usize, camera: forma_ui::Camera) -> [f32; 4] {
        let [x, y, w, h] = ENTITY_RECTS[index];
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
            if i == 2 {
                return rect_lerp(handoff.play_rect, self.page_rect(), t);
            }
            if handoff.source == Some(i) {
                return rect_lerp(handoff.source_rect, handoff.source_target_rect, t);
            }
        }
        if i == 2
            && let Some(morph) = &self.play_morph
        {
            return morph.sample(self.page_progress());
        }
        let progress = self.page_progress();
        if progress == 1.0 && self.page_owner() == Some(i) {
            return self.page_rect();
        }
        if let Some(path) = self.hub_card_path.as_ref() {
            return path.sample(i, progress);
        }
        if self.page_owner() == Some(i) {
            rect = rect_lerp(rect, self.page_rect(), progress);
        } else if let Some(owner) = self.page_owner() {
            let direction = (ENTITY_RECTS[i][0] - ENTITY_RECTS[owner][0]).signum();
            rect[0] += direction * progress * 54.0;
            rect[1] += (ENTITY_RECTS[i][1] - ENTITY_RECTS[owner][1]).signum() * progress * 24.0;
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
        let mut cards = Vec::with_capacity(ENTITY_COUNT);
        for index in canvas_draw_order(self.canvas_front_card()) {
            if self.entity_fade(index) <= 0.0 {
                continue;
            }
            cards.push(match index {
                0 => self.render_queue_entity(cx),
                1 => self.render_collection_entity(cx),
                2 => self.render_play_entity(window, cx),
                3 => self.render_settings_entity(cx),
                _ => self.render_recommendations_entity(cx),
            });
        }
        cards
    }

    fn displayed_art_light(&self) -> [u32; 3] {
        use forma_ui::color::LinearRgba;
        let t = self.art_light_mix.value().clamp(0.0, 1.0);
        std::array::from_fn(|i| {
            let from = LinearRgba::from_srgb_hex(self.art_light_from[i], 1.0);
            let to = LinearRgba::from_srgb_hex(self.art_light_to[i], 1.0);
            let [r, g, b, _] = from.lerp(to, t).to_srgb8();
            (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
        })
    }

    fn canvas_frame(
        &self, index: usize, rect: [f32; 4], _cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let [x, y, width, height] = rect;
        let preset = self.material;
        let tone = match index {
            0 => 0x718783,
            1 => 0xc9a67a,
            2 => self.song_palette[0],
            3 => 0x819393,
            RECOMMENDATIONS => 0x8289b2,
            _ => unreachable!("known canvas card"),
        };
        let reveal = self.card_page_progress(index);
        let time = if self.reduced { 0.0 } else { self.flow_t };
        let finish = if index == 2 {
            let colors = self.displayed_art_light();
            forma_ui::CardFinish::from_album_palette(preset, colors, self.theme_light)
                .with_album_flow(colors, time, lerp(0.76, 1.0, reveal))
        } else {
            forma_ui::CardFinish::from_preset(preset, tone, self.theme_light)
        }
        .with_ambient_light(time + index as f32 * 4.0);
        let density = match preset {
            AetherPreset::Clear => 0.45,
            AetherPreset::Orbit => 0.51,
            AetherPreset::Lumen => 0.55,
            AetherPreset::Nebula => 0.60,
            AetherPreset::Void => 0.68,
        };
        let density = if self.theme_light { density } else { density + 0.14 };
        let mut opacity = lerp(density, 0.90, reveal);
        if index == 2 && (self.desktop_backdrop || self.backdrop_image.is_some()) {
            let play_density = if self.theme_light { 0.79 } else { 0.84 };
            opacity = lerp(density, play_density, reveal);
            if self.stage_seed_to != 0 {
                let lyrics_reveal = self.lyrics_mix.value() * smooth_progress(reveal, 0.35, 1.0);
                // The lyric wash replaces most of the card fill as it enters.
                opacity *= lerp(1.0, 0.34, lyrics_reveal * lyrics_reveal);
            }
        }
        let finish = finish.with_glass(opacity, [0.0, 0.0], reveal);
        div().id(ElementId::Name(format!("hub:entity:{index}").into()))
            .absolute().left(px(x)).top(px(y)).w(px(width)).h(px(height))
            .rounded(px(CARD_RADIUS)).overflow_hidden()
            .opacity(self.hub_in[index].value().clamp(0.0, 1.0) * self.entity_fade(index))
            .child(div().absolute().left_0().top_0().w(px(width)).h(px(height))
                .child(finish.into_element(CARD_RADIUS)))
    }

    fn render_play_entity(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rect = self.visual_card_rect(2);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(2);
        let lyrics_reveal = self.lyrics_mix.value() * smooth_progress(page, 0.35, 1.0);
        let mut frame = self.canvas_frame(2, rect, cx);
        if lyrics_reveal > 0.0 && self.stage_seed_to != 0 {
            let background_opacity = if self.desktop_backdrop || self.backdrop_image.is_some() {
                if self.theme_light { 0.84 } else { 0.89 }
            } else {
                1.0
            };
            frame = frame.child(div().absolute().inset_0().opacity(lyrics_reveal * background_opacity).child(
                crate::lyric_backdrop::stage(
                    self.stage_seed_from, self.stage_seed_to, self.art_light_mix.value(),
                    self.displayed_art_light(), self.theme_light, if self.reduced { 0.0 } else { self.flow_t },
                ),
            ));
        }
        frame
            .child(self.render_play_room(w, h, page, window, cx))
            .into_any_element()
    }

    fn collection_artwork(
        cover: Option<std::sync::Arc<gpui::RenderImage>>,
        size: f32,
        palette: ControlPalette,
    ) -> AnyElement {
        let frame = div().size(px(size)).rounded(px(6.0)).flex_none();
        if let Some(cover) = cover {
            return frame.child(Image::new(cover, size, size)
                .fixed_size()
                .with_corner_radius(6.0)
                .into_element()).into_any_element();
        }
        frame.bg(rgb(palette.card_hover)).flex().items_center().justify_center()
            .child(
                div().size(px(size * 0.60)).rounded_full().border_1()
                    .border_color(rgb(palette.text_muted)).flex().items_center().justify_center()
                    .child(div().size(px(size * 0.11)).rounded_full().bg(rgb(palette.text_muted))),
            )
            .into_any_element()
    }

    fn render_collection_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rect = self.visual_card_rect(1);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(1);
        self.canvas_frame(1, rect, cx)
            .child(self.render_collection_content(w, h, page, cx))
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
        let albums = self.album_shelf.clone();
        let pad = (w * 0.06).clamp(10.0, 24.0);
        let available = (w - 2.0 * pad).max(1.0);
        let mut selected_rect = None;
        let shelf_width = available;
        let page_rect = self.page_rect();
        let final_pad = (page_rect[2] * 0.06).clamp(10.0, 24.0);
        let final_available = page_rect[2] - 2.0 * final_pad;
        let wide_columns = (((final_available + 12.0) / 166.0).floor() as usize / 2 * 2).clamp(2, 6);
        let heading_height = lerp(44.0, 54.0, page);
        let shelf_height = (h - 2.65 * pad - heading_height).max(0.0);
        let compact_tile = ((available - 7.0) * 0.5)
            .min((shelf_height - 48.0).max(1.0)).clamp(1.0, 228.0);
        let wide_tile = ((final_available - (wide_columns - 1) as f32 * 12.0)
            / wide_columns as f32).clamp(1.0, 200.0);
        // Album meta (year + track count) only occupies space in the expanded
        // shelf, so compact rows keep their original pitch.
        let meta_h = 16.0;
        let size = lerp(compact_tile, wide_tile, page);
        let mut shelf = div().relative().w_full().flex_none();
        let limit = albums.len();
        let scrolling = page == 1.0
            && self.page_mix.is_settled()
            && !self.hub_returning
            && self.hub_play_handoff.is_none();
        // Only an offset possible in the expanded layout may carry into a
        // transition. For a single fitting row this is exactly zero both ways.
        let final_rows = limit.div_ceil(wide_columns);
        let final_height = (page_rect[3] - 2.65 * final_pad - 54.0).max(0.0);
        let content_height = final_rows as f32 * (wide_tile + 60.0 + meta_h);
        let max_scroll = (content_height - final_height).max(0.0);
        let saved_scroll = (-f32::from(self.hub_shelf_scroll.offset().y)).clamp(0.0, max_scroll);
        let scroll_top = saved_scroll * page;
        let visible_top = (scroll_top - 140.0).max(0.0);
        let visible_bottom = scroll_top + h + 140.0;
        let shelf_interactive = self.page_mix.is_settled()
            && self.pl_mix.is_settled()
            && self.hub_play_handoff.is_none()
            && !self.hub_returning
            && self.hub_canvas.zoom.is_settled(0.0005, 0.01)
            && self.hub_canvas.center.iter().all(|axis| axis.is_settled(0.02, 0.5));

        for (i, album) in albums.iter().enumerate() {
            let from_left = (i % 2) as f32 * (compact_tile + 7.0);
            let to_left = (i % wide_columns) as f32 * (wide_tile + 12.0);
            let left = lerp(from_left, to_left, page);
            let from_top = (i / 2) as f32 * (compact_tile + 54.0);
            let to_top = (i / wide_columns) as f32 * (wide_tile + 60.0 + meta_h);
            let shelf_y = lerp(from_top, to_top, page);
            if self.hub_album == Some(i) {
                selected_rect = Some([left, shelf_y - scroll_top, size, size + 42.0 + meta_h * page]);
            }
            if shelf_y > visible_bottom || shelf_y + size + 48.0 + meta_h * page < visible_top {
                continue;
            }
            let top = if scrolling { shelf_y } else { shelf_y - scroll_top };
            // The viewport clips moving tiles. Never discard an entire row
            // because its top edge is a fraction of a pixel outside the clip.
            let cover = album.indices.iter().find_map(|&idx| self.cover_of(idx));
            let selected = self.hub_album == Some(i) && !self.hub_detail_closing;
            let title = if album.title.trim().is_empty() { "未命名专辑" } else { album.title.as_str() };
            shelf = shelf.child(
                div().id(ElementId::Name(format!("hub:album:{i}").into()))
                    .absolute().left(px(left)).top(px(top)).w(px(size)).min_w_0().flex_none().flex().flex_col().gap(px(4.0))
                    .cursor_pointer().rounded(px(6.0))
                    .when(shelf_interactive, |tile| tile.hover(move |s| s.bg(rgb(palette.card_hover))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if this.hub_album == Some(i) && !this.hub_detail_closing {
                            this.close_collection_detail(cx);
                            return;
                        }
                        this.album_tracks_scroll = gpui::ScrollHandle::new();
                        this.album_wheel_close = None;
                        this.hub_album = Some(i);
                        this.hub_playlist = None;
                        this.hub_detail_closing = false;
                        this.open_canvas_page(1, cx);
                        cx.notify();
                    }))
                    .child(Self::collection_artwork(cover, size, palette))
                    .child(div().w_full().truncate().text_size(px((size * 0.11).clamp(10.0, 14.0)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if selected { palette.accent } else { palette.text })).child(title.to_owned()))
                    .child(div().w_full().truncate().text_size(px(11.0))
                        .opacity(((size - 68.0) / 24.0).clamp(0.0, 1.0))
                        .text_color(rgb(palette.text_muted)).child(album.artist.clone()))
                    .child(div().w_full().overflow_hidden().truncate()
                        .h(px(meta_h * page)).opacity(page)
                        .text_size(px(10.5)).text_color(rgb(palette.text_muted))
                        .child(match album.published.and_then(release_year) {
                            Some(year) => format!("{year} · {} 首", album.indices.len()),
                            None => format!("{} 首", album.indices.len()),
                        })),
            );
        }
        let rows = lerp(limit.div_ceil(2) as f32 * (compact_tile + 54.0),
            limit.div_ceil(wide_columns) as f32 * (wide_tile + 60.0 + meta_h), page);
        shelf = shelf.h(px(if limit == 0 { 40.0 } else { rows }));
        if albums.is_empty() {
            let focus = self.focus.get("hub:library:folder", cx);
            shelf = shelf.child(
                Button::new("hub:library:folder".into(), "选择音乐文件夹")
                    .focus(&focus)
                    .on_click(cx.listener(|this, _, window, cx| this.pick_library_folder(window, cx)))
                    .into_element(palette, self.metrics()),
            );
        }
        let mut body = div().relative().overflow_hidden().flex().h(px(shelf_height)).flex_none()
            .child(div().id(if scrolling { "hub:library:shelf" } else { "hub:library:transition" })
                .opacity(1.0 - detail).w(px(shelf_width)).h(px(shelf_height)).flex_none()
                .min_h_0()
                .when(scrolling, |scroll| scroll.overflow_y_scroll().track_scroll(&self.hub_shelf_scroll))
                .when(!scrolling, |scroll| scroll.overflow_hidden())
                .child(shelf));
        if let Some(album) = self.hub_album.and_then(|index| albums.get(index)).filter(|_| detail > 0.005) {
            let mut rows = div().flex().flex_col();
            for (i, &index) in album.indices.iter().enumerate() {
                if let Some(track) = self.tracks.get(index) {
                    rows = rows.child(self.canvas_track_row(i, &track.title, &track.artist, QAction::Local(index), cx));
                }
            }
            let title = if album.title.is_empty() { "未命名专辑" } else { &album.title };
            let subtitle = match album.published.and_then(release_year) {
                Some(year) => format!("{} · {} · {} 首", album.artist, year, album.indices.len()),
                None => format!("{} · {} 首", album.artist, album.indices.len()),
            };
            let drawer = self.canvas_detail(title, &subtitle, rows, cx);
            if let Some(origin) = selected_rect {
                let [x,y,w,h] = forma_ui::AnchoredRectMorph::new(origin, [0.0,0.0,available,shelf_height]).sample(detail);
                let cover = album.indices.iter().find_map(|&idx| self.cover_of(idx));
                let final_side = (available * 0.28).min(shelf_height * 0.55).min(280.0);
                let side = lerp(origin[2], final_side, detail);
                let inset = lerp(0.0, 12.0, detail);
                body = body.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
                    .overflow_hidden().rounded(px(8.0))
                    .bg(color_alpha(palette.card, (255.0 * detail) as u32))
                    .child(div().absolute().left(px(inset)).top(px(inset))
                        .child(Self::collection_artwork(cover, side, palette)))
                    .child(div().absolute().left(px(side + inset * 2.0)).top_0()
                        .w(px((available - final_side - 24.0).max(1.0))).h(px(shelf_height))
                        .opacity(smooth_progress(detail, 0.12, 0.8)).child(drawer)));
            }
        }
        div()
            .w(px(w))
            .h(px(h))
            .p(px(pad))
            .flex()
            .flex_col()
            .gap(px(pad * 0.65))
            .child(
                div().flex().items_center().justify_between().h(px(heading_height)).flex_none().overflow_hidden()
                    .child(self.canvas_heading("音乐收藏", format!("{} 张本地专辑", albums.len()), w, page))
                    .when(page > 0.5, |header| header.child(div().opacity(smooth_progress(page, 0.5, 0.92))
                        .child(self.search_trigger(true, cx)))) ,
            )
            .child(body)
            .into_any_element()
    }

    fn canvas_heading(&self, label: &str, description: String, width: f32, open: f32) -> gpui::Div {
        let palette = self.palette();
        let heading_font = lerp((width * 0.07).clamp(12.0, 22.0), 30.0, open);
        div().flex().flex_col().gap(px(4.0)).flex_none()
            .child(div().text_size(px(heading_font)).line_height(px(heading_font * 1.18))
                .font_weight(FontWeight::SEMIBOLD).text_color(rgb(palette.text)).child(label.to_owned()))
            .when(width >= 145.0, |header| header.child(
                div().text_size(px(11.0)).line_height(px(14.0)).text_color(rgb(palette.text_muted)).child(description),
            ))
    }

    fn canvas_track_row(
        &self, index: usize, title: &str, subtitle: &str, action: QAction, cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        div().id(ElementId::Name(format!("hub:canvas:track:{index}").into()))
            .flex().items_center().w_full().h(px(39.0)).gap(px(10.0)).px(px(8.0))
            .rounded(px(5.0)).cursor_pointer().hover(move |s| s.bg(rgb(palette.card_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                match &action {
                    QAction::Local(index) => this.play_index(*index, cx),
                    QAction::Online(song) => this.play_online(song.clone(), cx),
                }
            }))
            .child(div().w(px(24.0)).text_size(px(11.0)).text_color(rgb(palette.text_muted))
                .child(format!("{:02}", index + 1)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.0))
                .text_color(rgb(palette.text)).child(title.to_owned()))
            .child(div().max_w(px(124.0)).truncate().text_size(px(11.0))
                .text_color(rgb(palette.text_muted)).child(subtitle.to_owned()))
            .into_any_element()
    }

    fn canvas_detail(
        &mut self, title: &str, subtitle: &str, rows: gpui::Div, cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let focus = self.focus.get("hub:detail:back", cx);
        div().size_full().flex().flex_col().gap(px(12.0)).p(px(14.0))
            .rounded(px(8.0)).bg(rgb(palette.card))
            .child(div().flex().items_start().justify_between().gap(px(8.0))
                .child(div().min_w_0().flex_1().flex().flex_col().gap(px(4.0))
                    .child(div().text_size(px(20.0)).truncate().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text)).child(title.to_owned()))
                    .child(div().text_size(px(11.0)).truncate().text_color(rgb(palette.text_muted))
                        .child(subtitle.to_owned())))
                .child(Button::new("hub:detail:back".into(), "收起").variant(ButtonVariant::Ghost)
                    .focus(&focus).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_collection_detail(cx);
                    })).into_element(palette, self.metrics())))
            .child(div().id("hub:inline:tracks").flex_1().min_h_0().overflow_y_scroll()
                .when(self.page_owner() == Some(1), |list| list.track_scroll(&self.album_tracks_scroll))
                .child(rows))
            .into_any_element()
    }

    fn render_recommendations_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let [x, y, w, h] = self.visual_card_rect(RECOMMENDATIONS);
        let progress = self.card_page_progress(RECOMMENDATIONS);
        let detail = if self.hub_playlist.is_some() { self.pl_mix.value().clamp(0.0, 1.0) } else { 0.0 };
        let pad = (w * 0.055).clamp(10.0, 22.0);
        let available = (w - 2.0 * pad).max(1.0);
        let side = (available * 0.60).min(730.0);
        let artwork = lerp((w * 0.16).clamp(25.0, 52.0), 54.0, progress);
        let mut lists = div().flex().flex_col().gap(px(6.0));
        if let Some(home) = self.online_home.as_ref().filter(|home| !home.lists.is_empty()) {
            for (i, list) in home.lists.iter().enumerate() {
                let title = list.name.clone();
                let artist = list.count.map(|count| format!("{count} 首")).unwrap_or_default();
                let cover = self.online_covers.get(&list.cover_key).cloned();
                lists = lists.child(
                    div().id(ElementId::Name(format!("hub:recommendation:{i}").into()))
                        .flex().items_center().gap(px(9.0)).min_w_0().cursor_pointer()
                        .rounded(px(7.0))
                        .when(self.hub_playlist == Some(i), |row| row.bg(rgb(palette.card)))
                        .hover(move |style| style.bg(rgb(palette.card_hover)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.select_recommendation(i, cx);
                        }))
                        .child(Self::collection_artwork(cover, artwork, palette))
                        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.0))
                            .child(div().truncate().font_weight(FontWeight::MEDIUM).text_size(px(13.0))
                                .text_color(rgb(palette.text)).child(title))
                            .child(div().text_size(px(10.0)).text_color(rgb(palette.text_muted)).child(artist))),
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
                        .on_click(cx.listener(|this, _, _, cx| this.open_login(cx)))
                        .into_element(palette, self.metrics()),
                ));
        }
        let preview_h = 2.0 * artwork + 6.0;
        let full_h = (h - pad * 2.6 - 55.0).max(preview_h);
        let scroll_ready = progress > 0.99 && self.page_mix.is_settled() && !self.hub_returning;
        let mut body = div().flex().gap(px(12.0 * detail)).min_h_0().flex_1()
            .child(div().id("hub:recommendation:list").w(px((available - (side + 12.0) * detail).max(1.0)))
                .max_h(px(lerp(preview_h, full_h, progress)))
                .flex_none().min_h_0()
                .when(!scroll_ready, |list| list.overflow_hidden())
                .when(scroll_ready, |list| list.overflow_y_scroll())
                .child(lists));
        if detail > 0.005 {
            let mut rows = div().flex().flex_col();
            for (i, song) in self.online_songs.iter().enumerate() {
                rows = rows.child(self.canvas_track_row(i, &song.title, &song.artist, QAction::Online(song.clone()), cx));
            }
            if self.online_songs.is_empty() {
                rows = rows.child(div().text_size(px(12.0)).text_color(rgb(palette.text_muted))
                    .child(self.online_status.clone()));
            }
            let title = self.online_title.clone();
            let outgoing = self.recommendation_leave.as_ref().map(|(title, tracks)| {
                let mut preview = div().flex().flex_col().gap(px(14.0))
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(20.0)).child(title.clone()));
                for track in tracks {
                    preview = preview.child(div().h(px(39.0)).flex_none().truncate().child(track.title.clone()));
                }
                preview
            });
            let mix = if outgoing.is_some() { self.recommendation_mix.value().clamp(0.0, 1.0) } else { 1.0 };
            let drawer = self.canvas_detail(&title, &format!("{} 首", self.online_songs.len()), rows, cx);
            body = body.child(div().w(px(side * detail)).overflow_hidden().opacity(detail)
                .child(div().relative().w(px(side)).h_full().rounded(px(8.0)).bg(rgb(palette.card)).overflow_hidden()
                    .when_some(outgoing, |frame, content| frame.child(
                        div().absolute().inset_0().p(px(14.0)).opacity(1.0 - mix)
                            .text_color(rgb(palette.text)).child(content),
                    ))
                    .child(div().absolute().left(px(10.0 * (1.0 - mix))).right_0()
                        .top_0().bottom_0().opacity(mix).child(drawer))));
        }
        self.canvas_frame(RECOMMENDATIONS, [x, y, w, h], cx)
            .p(px(pad)).flex().flex_col().gap(px(pad * 0.6))
            .child(self.canvas_heading("每日推荐", "网易云音乐".into(), w, progress))
            .child(body).into_any_element()
    }

    fn select_recommendation(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(home) = self.online_home.as_ref() else { return };
        let Some(list) = home.lists.get(index) else { return };
        if self.hub_playlist == Some(index) && !self.hub_detail_closing {
            return;
        }
        if self.hub_playlist.is_some() && self.pl_mix.value() > 0.08 && !self.reduced {
            self.recommendation_leave = Some((self.online_title.clone(), self.online_songs.iter().take(18).cloned().collect()));
            self.recommendation_mix.jump_to(0.0);
            self.recommendation_mix.retarget(1.0);
        }
        self.online_title = list.name.clone();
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
        let (mut t_title, _, mut t_meta, mut t_row, mid_t, near_t) = self.zoom_metrics();
        let expanded = t > 0.55;
        if expanded {
            t_title = 28.0;
            t_meta = 12.0;
            t_row = 14.0;
        }
        let pad = (w * 0.07).clamp(12.0, 28.0);
        let rows_n = if expanded { usize::MAX } else if h >= 182.0 { 3 } else { 2 };
        let mut rows: Vec<(String, String, QAction)> = Vec::new();
        if self.now_online.is_some() {
            for song in self
                .online_queue
                .iter()
                .skip(self.online_queue_pos + 1)
                .take(rows_n)
            {
                rows.push((
                    song.title.clone(),
                    song.artist.clone(),
                    QAction::Online(song.clone()),
                ));
            }
            if rows.is_empty() {
                if let Some(home) = &self.online_home {
                    for song in home.daily.iter().take(rows_n) {
                        rows.push((
                            song.title.clone(),
                            song.artist.clone(),
                            QAction::Online(song.clone()),
                        ));
                    }
                }
            }
        } else if let Some(current) = self.selected {
            for (i, t) in self
                .tracks
                .iter()
                .enumerate()
                .skip(current + 1)
                .take(rows_n)
            {
                rows.push((t.title.clone(), t.artist.clone(), QAction::Local(i)));
            }
        } else {
            for (i, t) in self.tracks.iter().enumerate().take(rows_n) {
                rows.push((t.title.clone(), t.artist.clone(), QAction::Local(i)));
            }
        }

        let has_rows = !rows.is_empty();
        let mut list = div().w_full().max_w(px(840.0)).flex().flex_col().gap(px(2.0));
        for (i, (title, artist, action)) in rows.into_iter().enumerate() {
            let row_op = if expanded { 1.0 } else { match i {
                0 | 1 => 1.0,
                2 => mid_t,
                _ => near_t,
            }};
            list = list.child(
                div()
                    .id(ElementId::Name(format!("hub:queue:{i}").into()))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .h(px((t_row * 2.3).max(24.0)))
                    .px(px(6.0))
                    .rounded(px(4.0))
                    .opacity(row_op)
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(palette.card_hover)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        match &action {
                            QAction::Online(song) => this.play_online(song.clone(), cx),
                            QAction::Local(index) => this.play_index(*index, cx),
                        }
                    }))
                    .when(expanded, |row| row.child(
                        div().w(px(32.0)).text_size(px(12.0)).text_color(rgb(palette.text_muted))
                            .child(format!("{:02}", i + 1)),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(t_row))
                            .text_color(rgb(palette.text))
                            .child(title),
                    )
                    .child(
                        div()
                            .max_w(px((w * 0.34).max(60.0)))
                            .truncate()
                            .text_size(px(t_meta))
                            .text_color(rgb(palette.text_muted))
                            .child(artist),
                    ),
            );
        }

        let body = if expanded {
            div().id("hub:queue:scroll").flex_1().min_h_0().overflow_y_scroll().child(list).into_any_element()
        } else {
            list.into_any_element()
        };
        self.canvas_frame(0, [x, y, w, h], cx)
        .child(
            div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(pad))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_baseline()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(t_title))
                                .text_color(rgb(palette.text))
                                .child("聆听序列"),
                        )
                        .child(
                            div()
                                .text_size(px(t_meta))
                                .text_color(rgb(palette.text_muted))
                                .opacity(mid_t)
                                .child(if self.now_online.is_some() {
                                    "接下来"
                                } else {
                                    "播放列表"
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
                let thumb_img = if self.now_online.is_some() {
                    self.online_covers.get("now").cloned()
                } else {
                    self.selected.and_then(|t| self.cover_of(t))
                };
                if let Some(img) = thumb_img {
                    foot = foot.child(
                        div()
                            .w(px(thumb))
                            .h(px(thumb))
                            .flex_none()
                            .rounded(px(6.0 * s))
                            .child(Image::new(img, thumb, thumb).with_corner_radius(6.0).into_element()),
                    );
                }
                let dur = self.snap.duration.max(1.0);
                let ratio = (self.snap.position / dur).clamp(0.0, 1.0) as f32;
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
                let albums = album_groups(&self.tracks).len();
                let artists = artist_groups(&self.tracks).len();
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
                        "{} · {} kHz · {} bit",
                        self.snap.spec.codec,
                        rate_khz(self.snap.spec.sample_rate),
                        self.snap.spec.bit_depth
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
                let thumb_img = if self.now_online.is_some() {
                    self.online_covers.get("now").cloned()
                } else {
                    self.selected.and_then(|t| self.cover_of(t))
                };
                if let Some(img) = thumb_img {
                    foot = foot.child(
                        div()
                            .w(px(thumb))
                            .h(px(thumb))
                            .flex_none()
                            .rounded(px(6.0 * s))
                            .child(Image::new(img, thumb, thumb).with_corner_radius(6.0).into_element()),
                    );
                }
                let dur = self.snap.duration.max(1.0);
                let ratio = (self.snap.position / dur).clamp(0.0, 1.0) as f32;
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
                            .child(format!("{} · 材质按层级映射", mode)),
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

        let icon_el = div()
            .absolute()
            .left(px(icon[0]))
            .top(px(icon[1]))
            .w(px(icon[2]))
            .h(px(icon[3]))
            .rounded(px(CARD_RADIUS))
            .overflow_hidden()
            .bg(self.glass(AetherPreset::Orbit, 0.88))
            .border_1()
            .border_color(if top && prog > 0.5 {
                rgba(0x1a1d2259)
            } else {
                self.glass_border(AetherPreset::Orbit)
            })
            .opacity(dim)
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
            .rounded(px(8.0))
            .overflow_hidden()
            .bg(rgba(0xfbfaf6ff))
            .opacity((0.35 + 0.65 * prog) * dim)
            .flex()
            .flex_col()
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
                    if let Some(a) = album_groups(&self.tracks).get(idx) {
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
                    if let Some(a) = artist_groups(&self.tracks).get(idx) {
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
            .child("‹ 返回")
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
                    if let Some(a) = album_groups(&self.tracks).get(idx) {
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
                    if let Some(a) = artist_groups(&self.tracks).get(idx) {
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
                        .child(row("专辑", format!("{} 张", album_groups(&self.tracks).len())))
                        .child(row("歌手", format!("{} 位", artist_groups(&self.tracks).len())))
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
        col.child(extra)
            .child(
                div()
                    .text_size(px(10.0))
                    .text_color(rgba(0x1a1d2266))
                    .child("材质按层级固定映射 · 不做切换器"),
            )
            .into_any_element()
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
                let groups = album_groups(&self.tracks);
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
                let groups = artist_groups(&self.tracks);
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
            Some(img) => div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .rounded(px(8.0))
                .overflow_hidden()
                .child(Image::new(img, size, size).with_corner_radius(6.0).into_element())
                .into_any_element(),
            None => div()
                .w(px(size))
                .h(px(size))
                .flex_none()
                .rounded(px(8.0))
                .bg(rgba(0x1a1d2210))
                .flex()
                .items_center()
                .justify_center()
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
                        Some(img) => div()
                            .w(px(tw))
                            .h(px(tw))
                            .rounded(px(10.0))
                            .flex_none()
                            .child(Image::new(img, tw, tw).with_corner_radius(6.0).into_element())
                            .into_any_element(),
                        None => div()
                            .w(px(tw))
                            .h(px(tw))
                            .flex_none()
                            .rounded(px(10.0))
                            .bg(self.glass(AetherPreset::Nebula, 0.92))
                            .flex()
                            .items_center()
                            .justify_center()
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
                    Some(img) => div()
                        .w(px(rec_w))
                        .h(px(rec_w))
                        .flex_none()
                        .rounded(px(10.0))
                        .child(Image::new(img, rec_w, rec_w).with_corner_radius(6.0).into_element())
                        .into_any_element(),
                    None => div()
                        .w(px(rec_w))
                        .h(px(rec_w))
                        .flex_none()
                        .rounded(px(10.0))
                        .bg(self.glass(AetherPreset::Nebula, 0.92))
                        .flex()
                        .items_center()
                        .justify_center()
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
                        .rounded(px(6.0))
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
                        .rounded(px(6.0))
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
            "扫码登录 ›"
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
                    .rounded(px(7.0))
                    .on_click(cx.listener(|this, _, _, cx| this.open_login(cx)))
                    .child(
                        div()
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(10.0))
                            .bg(self.glass(AetherPreset::Nebula, 1.0))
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
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(account_action),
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
        let pills = ElasticBar::<Self>::new(
            ElementId::Name("hub:lib:pills".into()),
            vec![
                ElasticBarItem::new("歌曲", PILL_MIN, PILL_MAX, 1.0),
                ElasticBarItem::new("专辑", PILL_MIN, PILL_MAX, 1.0),
                ElasticBarItem::new("歌手", PILL_MIN, PILL_MAX, 1.0),
            ],
            Some(active),
            PILL_MAX + PILL_MIN * 2.0 + PILL_GAP * 2.0,
            &pill_focus,
        )
        .height(34.0)
        .gap(PILL_GAP)
        .show_detail(false)
        .morph(self.hub_lib_morph.clone())
        .on_press(|this, idx, _window, cx| {
            if let Some(i) = idx {
                let kind = match i {
                    0 => LibKind::Songs,
                    1 => LibKind::Albums,
                    _ => LibKind::Artists,
                };
                this.switch_lib_kind(kind, cx);
            }
        })
        .into_element(palette, self.metrics(), cx);

        let (_, tw, th) = self.lib_metrics(w, h);
        let count = self.lib_count();
        let albums = album_groups(&self.tracks);
        let artists = artist_groups(&self.tracks);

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
                Some(img) => div()
                    .w(px(cover_w))
                    .h(px(cover_w))
                    .flex_none()
                    .rounded(px(8.0))
                    .child(Image::new(img, cover_w, cover_w).with_corner_radius(6.0).into_element())
                    .into_any_element(),
                None => div()
                    .w(px(cover_w))
                    .h(px(cover_w))
                    .flex_none()
                    .rounded(px(8.0))
                    .bg(rgba(0x1a1d2210))
                    .flex()
                    .items_center()
                    .justify_center()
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
                .rounded(px(6.0))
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
                    .rounded(px(7.0))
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
        let albums = album_groups(&self.tracks);
        let artists = artist_groups(&self.tracks);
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
                Some(img) => div()
                    .w(px(cover_w))
                    .h(px(cover_w))
                    .flex_none()
                    .rounded(px(8.0))
                    .child(Image::new(img, cover_w, cover_w).with_corner_radius(6.0).into_element())
                    .into_any_element(),
                None => div()
                    .w(px(cover_w))
                    .h(px(cover_w))
                    .flex_none()
                    .rounded(px(8.0))
                    .bg(rgba(0x1a1d2210))
                    .flex()
                    .items_center()
                    .justify_center()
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
                .rounded(px(6.0))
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
            LibKind::Albums => album_groups(&self.tracks)
                .get(idx)
                .map(|a| a.indices.clone())
                .unwrap_or_default(),
            LibKind::Artists => artist_groups(&self.tracks)
                .get(idx)
                .map(|a| a.indices.clone())
                .unwrap_or_default(),
            LibKind::Songs => vec![idx],
        };
        let (kind_title, sub) = match kind {
            LibKind::Albums => album_groups(&self.tracks)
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
            LibKind::Artists => artist_groups(&self.tracks)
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
            Some(img) => div()
                .w(px(cover_size))
                .h(px(cover_size))
                .flex_none()
                .rounded(px(4.0))
                .child(Image::new(img, cover_size, cover_size).fixed_size().with_corner_radius(10.0).into_element())
                .into_any_element(),
            None => {
                let pal = self.displayed_art_light();
                div()
                    .w(px(cover_size))
                    .h(px(cover_size))
                    .flex_none()
                    .rounded(px(4.0))
                    .bg(linear_gradient(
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
                    .rounded(px(4.0))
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

    fn overview_transport(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let duration = if self.pending_online.is_some() { 0.0 } else { self.snap.duration.max(0.0) };
        let position = f64::from(self.playhead.value()).clamp(0.0, duration);
        let playing = self.snap.playing;
        let can_play = !self.tracks.is_empty() || self.now_online.is_some();
        let seek = self.focus.get("hub:mini:seek", cx);
        let transport_focus = self.focus.get("hub:mini:play", cx);
        let prev_focus = self.focus.get("hub:mini:prev", cx);
        let next_focus = self.focus.get("hub:mini:next", cx);
        let can_step = if self.now_online.is_some() { self.online_queue.len() > 1 } else { self.tracks.len() > 1 };
        let show_step = width >= 310.0;
        let step_button = |name: &'static str, icon, delta, focus: &gpui::FocusHandle| {
            IconButton::transport(name.into(), icon).size(28.0).variant(ButtonVariant::Ghost)
                .focus(focus).disabled(!can_step).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.now_online.is_some() {
                        this.online_step(delta, cx);
                    } else if let Some(index) = this.next_local_index(this.selected.unwrap_or(0), delta, true) {
                        this.play_index_in(index, false, cx);
                    }
                })).into_element(palette, metrics).rounded_full().flex_none()
        };
        let prev = show_step.then(|| step_button("hub:mini:prev", IconKind::Prev, -1, &prev_focus));
        let next = show_step.then(|| step_button("hub:mini:next", IconKind::Next, 1, &next_focus));
        let mut lane = div().flex().flex_col().min_w_0().flex_1().gap(px(1.0));
        if width > 135.0 {
            lane = lane.child(
                MediaScrubber::<Self>::new(
                    "hub:mini:seek".into(), duration as f32, position as f32,
                    &seek, self.compact_seek_preview.clone(), |this, value, _, cx| {
                        this.commit_seek(value, cx);
                    },
                ).into_element(palette, cx),
            );
        }
        lane = lane.child(div().flex().justify_between().gap(px(3.0)).text_size(px(10.0))
            .text_color(rgb(palette.text))
            .child(clock(self.compact_seek_preview.get().map(f64::from).unwrap_or(position)))
            .when(width > 135.0, |time| time.child(if duration > 0.0 { clock(duration) } else { "—:—".into() })));
        div().w_full().pt(px(9.0)).border_t_1().border_color(color_alpha(palette.text, 0x26))
            .flex().items_center().gap(px(8.0))
                .children(prev)
                .child(IconButton::transport("hub:mini:play".into(), if playing { IconKind::Pause } else { IconKind::Play })
                    .variant(ButtonVariant::Primary).size(if width < 160.0 { 28.0 } else { 38.0 })
                    .focus(&transport_focus).disabled(!can_play)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_play_in(false, cx);
                    })).into_element(palette, metrics).rounded_full().flex_none())
                .children(next)
                .child(lane)
            .into_any_element()
    }

    fn render_play_room(
        &mut self,
        w: f32,
        h: f32,
        page: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let type_w = w;
        let snap = self.snap.clone();
        let (track_title, artist, cover) = if let Some(pending) = &self.pending_online {
            (pending.title.clone(), format!("{} · 正在获取音频", pending.artist), self.online_covers.get("now").cloned())
        } else if let Some(now) = &self.now_online {
            let artist = if self.now_quality.is_empty() {
                now.artist.clone()
            } else {
                format!("{} · 在线·{}", now.artist, self.now_quality)
            };
            (now.title.clone(), artist, self.online_covers.get("now").cloned())
        } else {
            (
                self.current_track()
                    .map(|t| t.title.clone())
                    .unwrap_or_else(|| "未选择曲目".into()),
                self.current_track()
                    .map(|t| format!("{} · {}", t.artist, t.album))
                    .unwrap_or_else(|| "从曲库选一首开始".into()),
                self.selected.and_then(|i| self.cover_of(i)),
            )
        };
        // One measured column keeps cover, lyrics, the seek bar and the
        // transport on the same left axis as the room header.
        let (_, height_mix) = transport_reveal(page);
        let controls_height = lerp(COMPACT_TRANSPORT_H, EXPANDED_TRANSPORT_H, height_mix);
        let controls_reveal = smooth_progress(page, 0.35, 1.0);
        let col_w = (w * lerp(0.88, 0.76, page)).min(850.0).min(w - 28.0).max(1.0);
        let bar_w = col_w;
        let vertical_pad = (h * 0.026).clamp(10.0, 20.0);
        let room_gap = (h * 0.018).clamp(8.0, 14.0);
        let stage_w = (w - 32.0).max(1.0);
        let stage_h = (h - 2.0 * vertical_pad - controls_height - room_gap).max(1.0);
        let presentation = self.lyrics_mix.value() * controls_reveal;
        let split = ((stage_w - 620.0) / 230.0).clamp(0.0, 1.0);
        let migration = presentation * split;
        let lyric_enter = ((presentation - 0.24 * split) / (1.0 - 0.24 * split)).clamp(0.0, 1.0);
        let lyric_opacity = lyric_enter * lyric_enter * (3.0 - 2.0 * lyric_enter);
        let inset = (stage_w * 0.072).clamp(14.0, 86.0);
        let cover_left = lerp((stage_w - col_w).max(0.0) * 0.5, inset, migration);
        let cover_width = lerp(col_w, stage_w * 0.28, migration);
        let lyrics_left = lerp(inset, stage_w * 0.41, split);
        let lyrics_width = (stage_w - lyrics_left - inset).max(1.0);
        let available_for_cover = (stage_h - 90.0).max(24.0);
        let hero_cover = (h * lerp(0.56, 0.46, page))
            .min(col_w * lerp(0.71, 0.51, page))
            .min(available_for_cover)
            .clamp(24.0, 365.0);
        let lyric_cover = (stage_w * 0.205).min(hero_cover * 0.82);
        let cover_size = lerp(hero_cover, lyric_cover, migration);
        let audio_format = (self.pending_online.is_none() && !snap.track.as_os_str().is_empty()).then(|| {
            let sample_rate = snap.spec.sample_rate as f32 / 1000.0;
            let resolution = if snap.spec.bit_depth > 0 {
                format!("{} bit / {sample_rate} kHz", snap.spec.bit_depth)
            } else {
                format!("{sample_rate} kHz")
            };
            snap.track.extension().and_then(|ext| ext.to_str())
                .filter(|ext| ["flac", "wav", "mp3", "m4a", "aac", "ogg", "opus", "aiff", "alac"]
                    .iter().any(|format| ext.eq_ignore_ascii_case(format)))
                .map_or_else(|| resolution.clone(), |ext| format!("{}  ·  {resolution}", ext.to_ascii_uppercase()))
        });

        let img: AnyElement = match cover {
            Some(img) => div()
                .w(px(cover_size))
                .h(px(cover_size))
                .flex_none()
                .rounded(px(10.0))
                .overflow_hidden()
                .child(Image::new(img, cover_size, cover_size).with_corner_radius(10.0).into_element())
                .into_any_element(),
            None => {
                let pal = self.displayed_art_light();
                div()
                    .w(px(cover_size))
                    .h(px(cover_size))
                    .flex_none()
                    .rounded(px(6.0))
                    .bg(linear_gradient(
                        140.0,
                        linear_color_stop(color_alpha(pal[0], 0x26), 0.0),
                        linear_color_stop(color_alpha(pal[2], 0x0d), 1.0),
                    ))
                    .into_any_element()
            }
        };

        let mut lyric_palette = palette;
        lyric_palette.accent = crate::lyric_backdrop::lyric_accent(
            self.displayed_art_light()[2], self.theme_light,
        );
        let seek_lyric = cx.weak_entity();
        let lyrics: Option<AnyElement> = (presentation > 0.0).then(|| match &self.lyric {
            Some(stage) => stage.render(
                lyric_palette,
                lyrics_width,
                stage_h,
                self.lyric_time(),
                crate::lyrics_page::LyricDisplay {
                    style: self.lyric_style,
                    translation: self.show_translation,
                    romanization: self.show_romanization,
                    word_reveal: self.word_reveal,
                    reduced: self.reduced,
                    browse_line: self.lyric_browse.map(|(line, _)| line),
                },
                move |time, _, cx| { let _ = seek_lyric.update(cx, |this, cx| this.commit_seek(time as f32, cx)); },
            ),
            None => {
                let (line1, line2) = if self.lyrics_pending {
                    ("正在获取歌词…", "歌词和音频分别加载")
                } else if self.now_online.is_some() {
                    ("网易云未提供这首歌的歌词", "可以试试同目录 .lrc")
                } else {
                    ("该曲目没有内嵌或同目录 .lrc 歌词", "同目录使用同名增强 LRC、YRC 或 TTML 可保留逐字时间戳")
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(palette.text_muted))
                            .child(line1),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(palette.text_muted))
                            .child(line2),
                    )
                    .into_any_element()
            }
        });

        let mut root = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(room_gap))
            .px(px(16.0))
            .py(px(vertical_pad));

        let cover_layer = div()
            .absolute()
            .left(px(cover_left)).top_0().bottom_0()
            .w(px(cover_width))
            .flex()
            .flex_col()
            .items_start()
            .justify_center()
            .gap(px((h * 0.02).clamp(8.0, 14.0)))
            .opacity(1.0 - presentation * (1.0 - split))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px((w * 0.03).clamp(10.0, 18.0)))
                    .child(img)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w_full()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(lerp((type_w * 0.052).clamp(12.0, 36.0), 24.0, migration)))
                                    .text_color(rgb(palette.text))
                                    .truncate()
                                    .child(track_title),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px((type_w * 0.024).clamp(11.0, 15.0)))
                                    .text_color(rgb(palette.text_muted))
                                    .truncate()
                                    .child(artist),
                            )
                            .when_some(self.online_play_error.clone().or_else(|| self.snap.output_error.as_ref()
                        .map(|error| format!("音频输出中断 · {error}"))), |meta, error| {
                                meta.child(div().text_size(px(12.0)).text_color(rgb(palette.error)).child(error))
                            })
                            .when_some(audio_format, |meta, spec| {
                                meta.child(
                                    div().h(px(20.0 * controls_reveal)).overflow_hidden().opacity(controls_reveal)
                                        .text_size(px(12.0)).text_color(rgb(palette.text_muted)).child(spec),
                                )
                            }),
                    ),
            );

        root = root.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(cover_layer)
                .when_some(lyrics, |stage, lyrics| stage.child(
                    div().absolute().top_0().bottom_0().left(px(lyrics_left))
                        .w(px(lyrics_width)).opacity(lyric_opacity).id("hub:lyric-scroll")
                        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                            if event.modifiers.control || this.lyric_style != LyricStyle::Scroll { return; }
                            let Some(stage) = &this.lyric else { return; };
                            if stage.lyrics.lines.is_empty() { return; }
                            let delta = match event.delta {
                                ScrollDelta::Lines(point) => point.y,
                                ScrollDelta::Pixels(point) => f32::from(point.y) / 58.0,
                            };
                            let active = stage.lyrics.active(this.lyric_time()).unwrap_or(0) as f32;
                            let position = this.lyric_browse.map_or(active, |(position, _)| position);
                            this.lyric_browse = Some(((position - delta).clamp(0.0, (stage.lyrics.lines.len() - 1) as f32),
                                std::time::Instant::now()));
                            cx.stop_propagation();
                            cx.notify();
                        })).child(lyrics),
                )),
        );

        let mut controls = div().relative().w(px(bar_w)).h(px(controls_height)).flex_none().overflow_hidden();
        let blend = smooth_progress(height_mix, 0.22, 0.78);
        let compact = (blend < 1.0).then(|| div().absolute().left_0().right_0().top_0()
            .h(px(COMPACT_TRANSPORT_H)).opacity(1.0 - blend).child(self.overview_transport(bar_w, cx)));
        let expanded = (blend > 0.0).then(|| div().absolute().left_0().right_0().top_0()
            .h(px(EXPANDED_TRANSPORT_H)).opacity(blend)
            .child(self.render_play_bottom(bar_w, palette, metrics, cx)));
        // Paint the dominant controls last so pointer input follows what is visible.
        controls = if blend < 0.5 { controls.children(expanded).children(compact) }
            else { controls.children(compact).children(expanded) };
        root = root.child(controls);
        if self.play_settings_open && page > 0.78 {
            let panel_width = (bar_w * 0.72).clamp(270.0, 456.0).min(stage_w);
            root = root.child(div().absolute()
                .right(px(((w - bar_w) * 0.5).max(16.0)))
                .bottom(px(vertical_pad + controls_height + 8.0))
                .w(px(panel_width))
                .child(self.render_play_quick_settings(palette, metrics, (stage_h - 16.0).max(64.0), cx)));
        }
        root.into_any_element()
    }

    fn render_play_quick_settings(
        &mut self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        max_height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut quality = div().flex().flex_wrap().gap(px(4.0));
        for (choice, label) in ONLINE_QUALITIES {
            let id = format!("hub:play:quality:{label}");
            let focus = self.focus.get(&id, cx);
            quality = quality.child(
                Button::new(id.into(), label)
                    .variant(if self.online_quality == choice { ButtonVariant::Primary } else { ButtonVariant::Ghost })
                    .focus(&focus)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.online_quality = choice;
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        }

        let mut display = div().flex().flex_wrap().gap(px(4.0));
        for (key, label, active, apply) in [
            ("translation", "翻译", self.show_translation, (|app: &mut Self| app.show_translation = !app.show_translation) as fn(&mut Self)),
            ("romanization", "罗马音", self.show_romanization, (|app: &mut Self| app.show_romanization = !app.show_romanization) as fn(&mut Self)),
            ("highlight", "逐字高亮", self.word_reveal, (|app: &mut Self| app.word_reveal = !app.word_reveal) as fn(&mut Self)),
        ] {
            let id = format!("hub:play:quick:{key}");
            let focus = self.focus.get(&id, cx);
            display = display.child(
                Button::new(id.into(), label)
                    .variant(if active { ButtonVariant::Primary } else { ButtonVariant::Ghost })
                    .focus(&focus)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        apply(this);
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        }

        let mut styles = div().flex().flex_wrap().gap(px(4.0));
        for style in LyricStyle::ALL {
            let id = format!("hub:play:style:{}", style.id());
            let focus = self.focus.get(&id, cx);
            styles = styles.child(
                Button::new(id.into(), style.name_zh())
                    .variant(if self.lyric_style == style { ButtonVariant::Primary } else { ButtonVariant::Ghost })
                    .focus(&focus)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.lyric_style = style;
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        }
        let output_focus = self.focus.get("hub:play:quick:output", cx);
        let output = Button::new("hub:play:quick:output".into(), "输出详情")
            .variant(ButtonVariant::Secondary)
            .focus(&output_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.play_settings_open = false;
                let trigger = this.focus.get("hub:play:quick", cx);
                this.overlay.update(cx, |overlay, cx| overlay.open(&trigger, cx));
                cx.notify();
            }))
            .into_element(palette, metrics);
        let label = |text: &'static str| {
            div().text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text)).child(text)
        };
        let timing = self.lyric.as_ref().map(|stage| {
            if stage.lyrics.word_timed { "逐字时间轴" } else { "整行时间轴 · 逐字估算" }
        });
        div().id("hub:play:quick-panel")
            .max_h(px(max_height)).overflow_y_scroll()
            .p(px(14.0)).rounded(px(12.0)).border_1()
            .border_color(color_alpha(palette.text, 0x24))
            .bg(rgb(palette.card)).shadow_md()
            .flex().flex_col().gap(px(8.0))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(div().flex().items_center().justify_between().gap(px(8.0))
                .child(label("在线音质 · 下次播放生效"))
                .child(output))
            .child(quality)
            .child(div().h(px(1.0)).bg(color_alpha(palette.text, 0x1a)))
            .child(div().flex().items_center().gap(px(9.0))
                .child(label("歌词"))
                .when_some(timing, |row, timing| row.child(
                    div().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(timing))))
            .child(display)
            .child(styles)
            .into_any_element()
    }

    /// Bottom control block shared by the cover and lyrics views.

    fn render_play_bottom(
        &mut self,
        bar_w: f32,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let snap = self.snap.clone();
        let duration = if self.pending_online.is_some() { 0.0 } else { snap.duration.max(0.0) };
        let shown = self.full_seek_preview.get().unwrap_or(self.playhead.value()).clamp(0.0, duration as f32);
        let seek_focus = self.focus.get("hub.play.seek", cx);
        let vol_focus = self.focus.get("hub.play.vol", cx);
        let text_toggle = |label: &str, active: bool| -> gpui::Div {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgb(if active { palette.text } else { palette.text_muted }))
                .cursor_pointer()
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(if active {
                            rgb(palette.text)
                        } else {
                            rgba(0x00000000)
                        }),
                )
                .child(label.to_string())
        };
        let toggle: AnyElement = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .p(px(2.0))
            .rounded(px(7.0))
            .bg(color_alpha(palette.surface, 0x7d))
            .child(
                text_toggle("封面", !self.lyrics_view)
                    .px(px(10.0)).py(px(5.0)).rounded(px(5.0))
                    .when(!self.lyrics_view, |tab| tab.bg(rgb(palette.card)))
                    .id(ElementId::Name("hub:play:cover".into()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.lyrics_view = false;
                        this.lyrics_mix.retarget(0.0);
                        cx.notify();
                    })),
            )
            .child(
                text_toggle("歌词", self.lyrics_view)
                    .px(px(10.0)).py(px(5.0)).rounded(px(5.0))
                    .when(self.lyrics_view, |tab| tab.bg(rgb(palette.card)))
                    .id(ElementId::Name("hub:play:lyrics".into()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.lyrics_view = true;
                        this.lyrics_mix.retarget(1.0);
                        this.request_lyrics(cx);
                        cx.notify();
                    })),
            )
            .into_any_element();

        let step_track = |this: &mut Self, delta: i64, cx: &mut Context<Self>| {
            if this.tracks.is_empty() {
                return;
            }
            let cur = this.selected.unwrap_or(0);
            if let Some(next) = this.next_local_index(cur, delta, true) {
                this.play_index(next, cx);
            }
        };
        let previous_focus = self.focus.get("hub.play.previous", cx);
        let next_focus = self.focus.get("hub.play.next", cx);
        let play_focus = self.focus.get("hub.play.toggle", cx);
        let can_step = if self.now_online.is_some() {
            self.online_queue.len() > 1
        } else {
            self.tracks.len() > 1
        };
        let ctrl_prev = IconButton::transport("hub:rm:prev".into(), IconKind::Prev)
            .focus(&previous_focus)
            .disabled(!can_step)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.now_online.is_some() {
                    this.online_step(-1, cx);
                } else {
                    step_track(this, -1, cx);
                }
            }))
            .into_element(palette, metrics)
            .rounded(px(18.0));
        let ctrl_next = IconButton::transport("hub:rm:next".into(), IconKind::Next)
            .focus(&next_focus)
            .disabled(!can_step)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if this.now_online.is_some() {
                    this.online_step(1, cx);
                } else {
                    step_track(this, 1, cx);
                }
            }))
            .into_element(palette, metrics)
            .rounded(px(18.0));
        let ctrl_play = IconButton::transport(
            "hub:rm:toggle".into(),
            if snap.playing { IconKind::Pause } else { IconKind::Play },
        )
        .variant(ButtonVariant::Primary)
        .size(46.0)
        .focus(&play_focus)
        .disabled(self.tracks.is_empty() && self.now_online.is_none())
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_play(cx);
        }))
        .into_element(palette, metrics)
        .rounded(px(23.0));

        let quick_focus = self.focus.get("hub:play:quick", cx);
        let quick_label = if bar_w < 440.0 {
            "调节".to_owned()
        } else {
            format!("调节 · {}", online_quality_label(self.online_quality))
        };
        let quick = Button::new("hub:play:quick".into(), quick_label)
            .variant(if self.play_settings_open { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
            .focus(&quick_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.play_settings_open = !this.play_settings_open;
                cx.notify();
            }))
            .into_element(palette, metrics);
        let mut col = div()
            .relative()
            .w(px(bar_w))
            .h(px(EXPANDED_TRANSPORT_H))
            .flex()
            .flex_col()
            .gap(px((bar_w * 0.018).clamp(6.0, 10.0)));

        col = col.child(
            div()
                .w(px(bar_w))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .opacity(if self.selected.is_some() || self.now_online.is_some() || self.pending_online.is_some() {
                    1.0
                } else {
                    0.0
                })
                .child(
                    MediaScrubber::<Self>::new(
                        "hub:play:seek".into(), duration as f32, shown, &seek_focus,
                        self.full_seek_preview.clone(), |this, value, _, cx| {
                            this.commit_seek(value, cx);
                        },
                    ).into_element(palette, cx),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(palette.text_muted))
                                .child(clock(shown as f64)),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(palette.text_muted))
                                .child(if duration > 0.0 { clock(duration) } else { "—:—".into() }),
                        ),
                ),
        );
        // Prev/next and volume appear as the card grows into its page.
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.0))
                .justify_center()
                .child(ctrl_prev)
                .child(ctrl_play)
                .child(ctrl_next),
        );
        col = col.child(
            div()
                .w(px(bar_w))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(toggle)
                .child(div().flex_1())
                .child(quick)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(palette.text_muted))
                                .child("音量"),
                        )
                        .child(
                            Slider::<Self>::new(
                                ElementId::Name("hub:play:vol".into()),
                                snap.volume,
                                0.0,
                                1.0,
                                &vol_focus,
                                self.volume_drag.clone(),
                                |this, value, _window, cx| {
                                    this.engine.command(forma_audio::Command::Volume(value));
                                    cx.notify();
                                },
                            )
                            .width(if bar_w < 360.0 { 82.0 } else { 132.0 })
                            .step(0.05)
                            .into_element(palette, metrics, cx)
                            .into_any_element(),
                        )
                        .into_any_element(),
                ),
        );

        col.into_any_element()
    }

    fn render_settings_room(&mut self, w: f32, h: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
                "当前流",
                format!(
                    "{} kHz / {} bit / {} ch",
                    rate_khz(self.snap.spec.sample_rate),
                    self.snap.spec.bit_depth,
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
            .variant(ButtonVariant::Secondary)
            .focus(&pick_focus)
            .on_click(cx.listener(|this, _, window, cx| this.pick_library_folder(window, cx)))
            .into_element(palette, metrics);
        let rescan = Button::new(ElementId::Name("hub:settings:rescan".into()), "重新扫描")
            .variant(ButtonVariant::Ghost)
            .focus(&rescan_focus)
            .on_click(cx.listener(|this, _, _, cx| this.rescan_library(cx)))
            .into_element(palette, metrics);
        let scan_state = if self.scan_rx.is_some() {
            "扫描中…".to_string()
        } else {
            format!("{} 首", self.tracks.len())
        };
        let library_rows = vec![
            row("目录", self.library_dir.display().to_string()),
            row(
                "支持",
                "FLAC · WAV · MP3 · M4A/AAC · OGG/Opus · ALAC · ncm（自动解密）".into(),
            ),
            row("状态", scan_state),
            div()
                .flex()
                .flex_row()
                .gap(px(8.0))
                .mt(px(4.0))
                .child(pick)
                .child(rescan)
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
        let source = if self.snap.track.as_os_str().is_empty() {
            "源流 · 未选择曲目".to_owned()
        } else {
            format!("源流 · {} · {} kHz / {} bit / {} ch", self.snap.spec.codec,
                rate_khz(self.snap.spec.sample_rate), self.snap.spec.bit_depth, self.snap.spec.channels)
        };
        let request = if self.audio_output.mode == forma_audio::OutputMode::Exclusive { "独占优先" } else { "共享" };
        let device = self.snap.route.endpoint.as_deref().unwrap_or("等待打开");
        let mut body = format!("请求模式 · {request}\n设备 · {device}\n{source}\n{}",
            chain_text(&self.snap));
        if self.snap.output_open {
            body.push_str(&format!("\n提交给 WASAPI · {} kHz / {} bit",
                rate_khz(self.snap.output_rate), self.snap.output_bits));
            if let Some((rate, bits)) = self.snap.route.mix_format {
                body.push_str(&format!("\nWindows 混音格式 · {} kHz / {} bit", rate_khz(rate), bits));
            }
        }
        if self.snap.output_open && self.snap.volume < 0.999_999 {
            body.push_str(&format!("\n数字音量 · {:.0}%", self.snap.volume * 100.0));
        }
        if let Some(reason) = &self.snap.route.exclusive_error {
            let label = if self.snap.output_open { "独占失败，已回退共享" } else { "独占打开失败" };
            body.push_str(&format!("\n{label} · {reason}"));
        }
        let close = Button::new(ElementId::Name("hub:dlg.close".into()), "完成")
            .variant(ButtonVariant::Primary)
            .focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                this.overlay.update(cx, |o, cx| o.close(cx));
                cx.notify();
            }))
            .into_element(palette, metrics);
        Dialog::<Self>::new(ElementId::Name("hub:dlg".into()), "输出详情", &focus)
            .body(body)
            .action(close)
            .transition(progress)
            .material(forma_ui::CardFinish::from_preset(AetherPreset::Clear, palette.card, self.theme_light)
                .into_element(metrics.card_radius))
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

    fn search_trigger(&mut self, library: bool, cx: &mut Context<Self>) -> AnyElement {
        let (id, label) = if library { ("hub:library:search", "搜索曲库") }
            else { ("hub:toolbar:search", "搜索   Ctrl+K") };
        let focus = self.focus.get(id, cx);
        let anchor = self.search_anchors[usize::from(library)].clone();
        let opacity = if self.search_from_library == library { 1.0 - self.search_mix.value() } else { 1.0 };
        Button::new(id.into(), label).variant(ButtonVariant::Secondary).focus(&focus)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_search_from(library, cx);
            }))
            .into_element(self.palette(), self.metrics()).relative().opacity(opacity)
            .child(gpui::canvas(move |bounds, _, _| {
                anchor.set([bounds.origin.x.into(), bounds.origin.y.into(),
                    bounds.size.width.into(), bounds.size.height.into()]);
            }, |_, _, _, _| {}).absolute().inset_0()).into_any_element()
    }

    pub fn render_search(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let reveal = self.search_mix.value();
        if !self.search_open && reveal <= 0.0 {
            return div().into_any_element();
        }
        use crate::state::SearchScope;
        let palette = self.palette();
        let metrics = self.metrics();
        let width = (self.vw - 48.0).clamp(270.0, 640.0);
        let query_empty = self.result_query.trim().is_empty();
        let height = (self.vh - 96.0).clamp(220.0, 564.0);
        let destination = [(self.vw - width) * 0.5, (self.vh - height) * 0.5, width, height];
        let [x,y,w,h] = forma_ui::AnchoredRectMorph::new(self.search_anchors[usize::from(self.search_from_library)].get(), destination).sample(reveal);
        let result_reveal = self.result_mix.value();
        let online_reveal = self.online_result_mix.value();
        self.search_input.update(cx, |input, cx| {
            input.set_palette(palette, cx);
            input.set_width(width - 40.0, cx);
        });
        let close_focus = self.focus.get("hub.search.close", cx);
        let close = Button::new("hub:search:close".into(), "关闭")
            .variant(ButtonVariant::Ghost).focus(&close_focus)
            .on_click(cx.listener(|this, _, _, cx| this.close_search(cx)))
            .into_element(palette, metrics);
        let mut filters = div().flex().items_center().gap(px(6.0));
        for (scope, label) in [(SearchScope::All, "全部"), (SearchScope::Local, "本地曲库"), (SearchScope::Online, "网易云")] {
            let id = format!("hub:search:scope:{scope:?}");
            let focus = self.focus.get(&id, cx);
            filters = filters.child(Button::new(ElementId::Name(id.into()), label)
                .variant(if scope == self.search_scope { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
                .focus(&focus)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.search_scope != scope {
                        this.search_scope = scope;
                        this.search_changed(cx);
                    }
                    this.search_input.read(cx).focus_handle(cx).focus(window, cx);
                }))
                .into_element(palette, metrics));
        }

        let mut list = div().id("hub:search:results").flex().flex_col().min_h_0()
            .flex_1().opacity(result_reveal).mt(px(8.0 * (1.0 - result_reveal))).overflow_y_scroll()
            .track_scroll(&self.search_scroll);
        let header = |title: String| {
            div().px(px(8.0)).py(px(7.0)).text_size(px(11.0))
                .text_color(rgb(palette.text_muted)).child(title)
        };
        let row = |index: usize, title: String, detail: String, duration: f64| {
            div().id(ElementId::Name(format!("hub:search:result:{index}").into()))
                .w_full().h(px(44.0)).flex_none().px(px(9.0)).gap(px(10.0))
                .flex().items_center().rounded(px(6.0)).cursor_pointer()
                .when(index == self.search_selected, |row| row.bg(rgb(palette.surface_hover)))
                .hover(move |row| row.bg(rgb(palette.surface_pressed)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.choose_search_result(index, cx);
                }))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.0))
                    .child(div().truncate().text_size(px(13.0)).text_color(rgb(palette.text)).child(title))
                    .child(div().truncate().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(detail)))
                .child(div().flex_none().text_color(rgb(palette.text_muted)).text_size(px(11.0))
                    .child(if duration > 0.0 { clock(duration) } else { String::new() }))
        };
        if query_empty {
            list = list.child(header("按歌曲、歌手或专辑搜索".into()));
        } else {
            if !self.search_local.is_empty() {
                list = list.child(header(format!("本地曲库 · {}", self.search_local.len())));
                for (index, &track) in self.search_local.iter().enumerate() {
                    if let Some(track) = self.tracks.get(track) {
                        list = list.child(row(index, track.title.clone(),
                            format!("{} · {}", track.artist, track.album), track.duration));
                    }
                }
            }
            if !self.search_online.is_empty() {
                list = list.child(header(format!("网易云 · {}", self.search_online.len())).opacity(online_reveal));
                for (index, song) in self.search_online.iter().enumerate() {
                    list = list.child(row(index + self.search_local.len(), song.title.clone(),
                        format!("{} · {}", song.artist, song.album), song.duration)
                        .when_some(song.album_id.clone(), |row, id| row.child(
                            Button::new(ElementId::Name(format!("search:download-album:{index}").into()), "下载整张专辑")
                                .variant(ButtonVariant::Secondary).disabled(self.album_downloading)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.download_online_album(id.clone(), cx);
                                })).into_element(palette, metrics)))
                        .opacity(online_reveal));
                }
            }
            if self.search_loading {
                list = list.child(header("正在搜索网易云…".into()));
            } else if let Some(error) = &self.search_error {
                let retry_focus = self.focus.get("hub.search.retry", cx);
                list = list.child(div().flex().child(Button::new("hub:search:retry".into(), error.clone())
                    .variant(ButtonVariant::Ghost).focus(&retry_focus)
                    .on_click(cx.listener(|this, _, _, cx| this.search_changed(cx)))
                    .into_element(palette, metrics)));
            } else if self.search_local.is_empty() && self.search_online.is_empty() {
                list = list.child(header("没有匹配的歌曲。试试其他关键词。".into()));
            }
        }
        div().id("hub:search:overlay").absolute().inset_0()
            .bg(color_alpha(0x0b0d10, (80.0 * reveal) as u32))
            .on_click(cx.listener(|this, _, _, cx| this.close_search(cx)))
            .child(div().id("hub:search:panel").absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).overflow_hidden().rounded(px(lerp(6.0,14.0,reveal)))
                .bg(rgb(palette.surface)).flex().flex_col().gap(px(10.0))
                .on_click(|_, _, cx| cx.stop_propagation())
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if this.search_input.read(cx).is_composing(cx) { return; }
                    match event.keystroke.key.as_str() {
                        "up" => this.step_search_result(-1, cx),
                        "down" => this.step_search_result(1, cx),
                        "enter" => this.choose_search_result(this.search_selected, cx),
                        "escape" => this.close_search(cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().w(px(width)).h(px(height)).flex_none().p(px(18.0)).flex().flex_col().gap(px(10.0)).opacity(smooth_progress(reveal,0.12,0.8))
                .child(div().flex().items_center().justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(19.0))
                        .text_color(rgb(palette.text)).child("搜索"))
                    .child(close))
                .child(self.search_input.clone())
                .child(filters)
                .when(!self.album_download_status.is_empty(), |panel| panel.child(header(self.album_download_status.clone())))
                .child(list)
                .when(!query_empty, |panel| panel.child(
                    div().text_size(px(11.0)).text_color(rgb(palette.text_muted))
                        .child("↑ ↓ 选择    Enter 播放    Esc 关闭"),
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
        let songs = self.online_songs.clone();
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
                    .w(px(360.0))
                    .p(px(16.0))
                    .rounded(px(14.0))
                    .bg(self.glass_solid(AetherPreset::Nebula, 0xf7))
                    .border_1()
                    .border_color(self.glass_border(AetherPreset::Nebula))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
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
        if !self.login_open {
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
                .rounded(px(12.0))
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
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .child(Image::new(img, 200.0, 200.0).with_corner_radius(6.0).into_element())
                    .into_any_element(),
                None => div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(200.0))
                    .h(px(200.0))
                    .rounded(px(12.0))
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
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0b0d1047))
            .child(
                div()
                    .w(px(288.0))
                    .p(px(18.0))
                    .rounded(px(14.0))
                    .bg(self.glass_solid(AetherPreset::Nebula, 0xf7))
                    .border_1()
                    .border_color(self.glass_border(AetherPreset::Nebula))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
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
    fn render_settings_entity(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let rect = self.visual_card_rect(3);
        let (w, h) = (rect[2].max(1.0), rect[3].max(1.0));
        let page = self.card_page_progress(3);
        let inset = lerp((w * 0.06).clamp(8.0, 22.0), 20.0, page);
        let title_size = lerp((w * 0.07).clamp(11.0, 20.0), 26.0, page);
        let header_h = title_size * 1.35;
        let header_y = ((h - self.page_rect()[3] * page - header_h * (1.0 - page)) * 0.5).max(0.0) + 16.0 * page;
        let reveal = smooth_progress(page, 0.18, 0.90);
        let header = div().id("hub:settings:header").absolute().top(px(header_y))
            .left(px(inset)).right(px(inset)).h(px(header_h)).flex().items_center()
            .justify_between().cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                if this.hub_page_open && this.page_owner() == Some(3) {
                    this.unfocus(cx);
                } else {
                    this.open_canvas_page(3, cx);
                }
            }))
            .child(div().text_size(px(title_size)).font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text)).child("设置"))
            .child(div().relative().w(px(52.0)).h_full().text_size(px(11.0))
                .text_color(rgb(palette.text_muted))
                .child(div().absolute().inset_0().flex().items_center().justify_end().opacity(1.0 - reveal)
                    .child(if self.theme_light { "暖白" } else { "深色" }))
                .child(div().absolute().inset_0().flex().items_center().justify_end().opacity(reveal).child("收起")));
        let mut frame = self.canvas_frame(3, rect, cx);
        if reveal > 0.0 {
            let top = header_y + header_h + 4.0;
            let details = self.render_settings_body(palette, metrics, cx);
            frame = frame.child(div().absolute().top(px(top)).bottom_0().left_0().right_0()
                .overflow_hidden().opacity(reveal)
                .child(div().w(px(self.page_rect()[2])).h(px((h - top).max(1.0))).child(details)));
        }
        frame.child(header).into_any_element()
    }

    fn render_output_settings(
        &mut self, details: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>,
    ) -> AnyElement {
        use forma_audio::OutputMode;
        let palette = self.palette();
        let metrics = self.metrics();
        let mut modes = div().flex().gap(px(6.0));
        for (mode, id, label) in [
            (OutputMode::Shared, "hub:output:shared", "WASAPI 共享"),
            (OutputMode::Exclusive, "hub:output:exclusive", "独占优先"),
        ] {
            let focus = self.focus.get(id, cx);
            modes = modes.child(Button::new(id.into(), label).focus(&focus)
                .variant(if self.audio_output.mode == mode { ButtonVariant::Primary } else { ButtonVariant::Ghost })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.audio_output.mode != mode || !this.snap.output_open {
                        this.audio_output.mode = mode;
                        this.apply_audio_output(cx);
                    }
                })).into_element(palette, metrics));
        }
        let refresh_focus = self.focus.get("hub:output:refresh", cx);
        let refresh = Button::new("hub:output:refresh".into(), "刷新设备")
            .variant(ButtonVariant::Ghost).focus(&refresh_focus)
            .disabled(self.output_list_loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh_output_devices(cx)))
            .into_element(palette, metrics);
        let devices = std::iter::once((None, "跟随系统默认".to_owned())).chain(
            self.output_devices.iter().map(|device| (Some(device.id.clone()), device.name.clone())));
        let mut list = div().id("hub:output:devices").flex().flex_col().gap(px(3.0))
            .max_h(px(145.0)).overflow_y_scroll();
        for (index, (id, name)) in devices.enumerate() {
            let key = format!("hub:output:device:{index}");
            let focus = self.focus.get(&key, cx);
            list = list.child(Button::new(ElementId::Name(key.into()), name).focus(&focus)
                .variant(if self.audio_output.device_id == id { ButtonVariant::Secondary } else { ButtonVariant::Ghost })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.audio_output.device_id != id || !this.snap.output_open {
                        this.audio_output.device_id = id.clone();
                        this.apply_audio_output(cx);
                    }
                })).into_element(palette, metrics).justify_start());
        }
        let status = self.output_list_error.clone().or_else(|| {
            self.snap.output_error.as_ref().map(|e| format!("输出失败 · {e}"))
        }).or_else(|| {
            self.audio_output.device_id.as_ref().filter(|id|
                !self.output_list_loading && !self.output_devices.iter().any(|device| &device.id == *id))
                .map(|_| "已选设备未连接".to_owned())
        }).or_else(|| self.snap.route.exclusive_error.as_ref().map(|_| "独占协商失败，已回退共享".to_owned()));
        let endpoint = self.snap.route.endpoint.as_deref().unwrap_or("待播放时打开");
        div().flex().flex_col().gap(px(8.0))
            .child(div().flex().flex_wrap().items_center().gap(px(6.0)).child(modes).child(refresh).child(details))
            .child(list)
            .child(div().text_size(px(11.0)).text_color(rgb(palette.text_muted))
                .child(format!("当前设备 · {endpoint}")))
            .when_some(status, |panel, message| panel.child(
                div().text_size(px(11.0)).text_color(rgb(palette.text_muted)).child(message)))
            .into_any_element()
    }

    fn render_settings_body(
        &mut self,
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
                        .w(px(86.0))
                        .flex_none()
                        .text_size(px(10.5))
                        .text_color(rgba(0x303b4073))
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
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_muted))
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
            .variant(ButtonVariant::Secondary)
            .focus(&pick_focus)
            .on_click(cx.listener(|this, _, window, cx| this.pick_library_folder(window, cx)))
            .into_element(palette, metrics);
        let rescan = Button::new(ElementId::Name("hub:tool:rescan".into()), "重新扫描")
            .variant(ButtonVariant::Ghost)
            .focus(&rescan_focus)
            .on_click(cx.listener(|this, _, _, cx| this.rescan_library(cx)))
            .into_element(palette, metrics);
        let out = Button::new(ElementId::Name("hub:tool:out".into()), "输出详情")
            .variant(ButtonVariant::Ghost)
            .focus(&out_focus)
            .on_click(cx.listener(|this, _, _, cx| {
                let trigger = this.focus.get("hub.out", cx);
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

        let library = section(
            "曲库",
            vec![
                row("目录", self.library_dir.display().to_string()),
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .pl(px(96.0))
                    .child(pick)
                    .child(rescan)
                    .into_any_element(),
            ],
        );
        let output = section("音频输出", vec![self.render_output_settings(out, cx)]);
        let mut material_choices = div().flex().flex_wrap().gap(px(4.0));
        for preset in AetherPreset::all() {
            let id = format!("hub:material:{}", preset.label());
            let focus = self.focus.get(&id, cx);
            material_choices = material_choices.child(
                Button::new(ElementId::Name(id.into()), preset.name_zh())
                    .variant(if self.material == preset { ButtonVariant::Primary } else { ButtonVariant::Ghost })
                    .focus(&focus)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.material = preset;
                        this.save_settings();
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
            );
        }
        let background_name = self.backdrop_error.clone().or_else(|| {
            if self.desktop_backdrop {
                return Some("透出桌面".into());
            }
            self.backdrop_path.as_deref().map(|path| {
                let mut name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                #[cfg(target_os = "windows")]
                if crate::video_backdrop::is_video(path) {
                    name.push_str(" · 视频");
                    return name;
                }
                if self.backdrop_image.as_ref().is_some_and(|image| image.frame_count() > 1) {
                    name.push_str(" · 动图");
                }
                name
            })
        }).unwrap_or_else(|| "默认".into());
        let background_actions = div().flex().flex_wrap().gap(px(6.0)).pl(px(96.0))
            .child(Button::new("hub:background:choose".into(), if cfg!(windows) { "选择图片或 MP4" } else { "选择图片或动图" })
                .variant(ButtonVariant::Secondary)
                .on_click(cx.listener(|this, _, window, cx| this.pick_backdrop(window, cx)))
                .into_element(palette, metrics))
            .when(cfg!(windows), |actions| actions.child(
                Button::new("hub:background:desktop".into(), if self.desktop_backdrop { "关闭透出" } else { "透出桌面" })
                    .variant(if self.desktop_backdrop { ButtonVariant::Primary } else { ButtonVariant::Secondary })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_desktop_backdrop(cx)))
                    .into_element(palette, metrics)))
            .child(Button::new("hub:background:reset".into(), "恢复默认")
                .variant(ButtonVariant::Ghost)
                .on_click(cx.listener(|this, _, _, cx| this.clear_backdrop(cx)))
                .into_element(palette, metrics));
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
                    .pl(px(96.0))
                    .child(theme)
                    .child(flow)
                    .into_any_element(),
                row("全景背景", background_name),
                background_actions.into_any_element(),
                row("卡片材质", self.material.name_zh().to_owned()),
                material_choices.pl(px(96.0)).into_any_element(),
            ],
        );
        let account = section(
            "账号",
            vec![
                row(
                    "网易云",
                    if self.login_confirmed { "已登录" } else { "未登录" }.to_string(),
                ),
                div().flex().flex_row().gap(px(6.0)).pl(px(96.0)).child(login).into_any_element(),
            ],
        );

        div()
            .id("hub:settings:scroll")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .child(div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .child(library)
            .child(output)
            .child(look)
            .child(account))
            .into_any_element()
    }

}

/// The FORMA canvas sits on a pure white plate; all light comes from the
/// objects themselves, never from a background halo.
pub fn aurora(_t: f32, light: bool, _reduced: bool) -> AnyElement {
    if light {
        div().absolute().inset_0().bg(rgb(0xfbfaf6)).into_any_element()
    } else {
        div().absolute().inset_0().bg(rgb(0x10141a)).into_any_element()
    }
}



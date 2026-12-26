//! Synchronized lyrics for the playback stage.
use std::{cell::RefCell, collections::{HashMap, VecDeque}, ops::Range, rc::Rc, sync::Arc};

use forma_library::LyricSource;
use forma_ui::{ControlFeedback, ControlPalette, ReliefKind, ReliefMotion};
use gpui::{AnyElement, FontWeight, HighlightStyle, StyledText, TextRun, WrappedLine, div, prelude::*, px, rgb};

mod harmony;
mod ink;
mod studio;
#[cfg(windows)]
pub(crate) use studio::{reel_prepared, warm_monet_preview};
pub(crate) use studio::fonts::{LyricFont, SPECIMEN_LINES, StageFonts, display_family, specimen};
#[cfg(windows)]
pub(crate) use studio::fonts::prepare_specimen;

/// Retain the measured text block and the timing of the lyric animation.
/// The interaction moves ink only. It never paints a plate over the artwork.
fn seekable_line(
    hit: gpui::Div,
    key: usize,
    content: impl IntoElement,
    start: f64,
    palette: ControlPalette,
    reduced: bool,
    seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let motion = ReliefMotion::default();
    hit.id(gpui::ElementId::named_usize("lyric", key))
        .cursor_pointer()
        .relief_feedback(palette, false, reduced, ReliefKind::Inscription, motion.clone())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            seek(start, window, cx);
        })
        .child(motion.wrap(content))
        .when(reduced, |hit| hit.active(|style| style.opacity(0.78)))
        .into_any_element()
}

/* ─────────── styles ─────────── */

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricStyle {
    #[default]
    Scroll,
    Classic,
    Partita,
    Tilt,
    Cadenza,
    Still,
    Editorial,
    NeonEcho,
    Claddagh3D,
    Depth3D,
    Nebbia,
    Doom,
    Cut,
    Scatter,
    Inversion,
    Mirror,
    Strings,
    Roma,
    Monet,
    Album,
    Mad,
    Coast,
    Orbit,
    Journal,
}

impl LyricStyle {
    pub const ALL: [Self; 24] = [
        Self::Scroll,
        Self::Classic,
        Self::Partita,
        Self::Tilt,
        Self::Cadenza,
        Self::Still,
        Self::Editorial,
        Self::NeonEcho,
        Self::Claddagh3D,
        Self::Depth3D,
        Self::Nebbia,
        Self::Doom,
        Self::Cut,
        Self::Scatter,
        Self::Inversion,
        Self::Mirror,
        Self::Strings,
        Self::Roma,
        Self::Monet,
        Self::Album,
        Self::Mad,
        Self::Coast,
        Self::Orbit,
        Self::Journal,
    ];

    /// All entry points expose the same set. Old IDs stay readable so
    /// existing installations can transition without losing saved settings.
    pub const CURATED: [Self; 7 + cfg!(windows) as usize + 2 * cfg!(all(windows, feature = "cinema-preview")) as usize] = [
        Self::Roma,
        Self::Monet,
        Self::Album,
        Self::Mad,
        Self::Coast,
        #[cfg(all(windows, feature = "cinema-preview"))]
        Self::Orbit,
        #[cfg(all(windows, feature = "cinema-preview"))]
        Self::Journal,
        #[cfg(windows)]
        Self::Doom,
        Self::Nebbia,
        Self::Scroll,
    ];

    pub fn current_scene(self) -> Self {
        match self {
            Self::Editorial | Self::Tilt | Self::Cut => Self::Roma,
            Self::Claddagh3D | Self::Cadenza | Self::NeonEcho | Self::Scatter | Self::Inversion => Self::Album,
            Self::Still | Self::Depth3D | Self::Partita | Self::Mirror | Self::Strings => Self::Monet,
            #[cfg(not(windows))]
            Self::Doom => Self::Scroll,
            Self::Classic => Self::Scroll,
            #[cfg(not(all(windows, feature = "cinema-preview")))]
            Self::Orbit | Self::Journal => Self::Coast,
            other => other,
        }
    }

    pub(crate) fn is_writing(self)->bool{
        matches!(self, Self::Doom|Self::Nebbia)
    }

    pub fn is_scrolling(self) -> bool {
        matches!(self, Self::Scroll)
    }

    pub fn directed(self) -> bool {
        self.has_performance() || self == Self::Mirror
    }

    pub fn has_performance(self) -> bool {
        matches!(self, Self::Roma | Self::Monet | Self::Album | Self::Mad | Self::Coast
            | Self::Orbit | Self::Journal)
    }

    pub fn uses_rhythm(self) -> bool {
        matches!(self, Self::Mad | Self::Coast | Self::Orbit | Self::Journal)
    }

    pub fn is_kinetic(self) -> bool {
        self.paired_backdrop().is_kinetic()
    }

    /// True for full-canvas scenes where a floating side cover would intrude.
    pub fn hides_side_cover(self) -> bool {
        matches!(
            self,
            Self::Doom | Self::Nebbia | Self::Claddagh3D | Self::Depth3D
        ) || self.is_kinetic()
    }

    /// The relief still occupies the full wall when its lighting is frozen.
    pub fn hides_card_cover(self, reduced: bool) -> bool {
        self.hides_side_cover() && (!reduced || self == Self::Doom || self.is_kinetic())
    }

    /// Canonical 1-to-1 companion backdrop paired with this lyric scene.
    pub fn paired_backdrop(self) -> crate::lyric_backdrop::StageBackdropMode {
        use crate::lyric_backdrop::StageBackdropMode;
        match self {
            Self::Scroll | Self::Classic | Self::Partita => StageBackdropMode::Latent,
            Self::Doom => StageBackdropMode::Relief,
            Self::Nebbia => StageBackdropMode::NebbiaNight,
            Self::Roma => StageBackdropMode::Travertine,
            Self::Monet => StageBackdropMode::Garden,
            Self::Album => StageBackdropMode::Spectrum,
            Self::Cut | Self::Journal => StageBackdropMode::Newsprint,
            Self::Scatter | Self::Orbit => StageBackdropMode::Midnight,
            Self::Inversion | Self::Mad => StageBackdropMode::Duotone,
            Self::Coast => StageBackdropMode::Coast,
            Self::Mirror => StageBackdropMode::Aqua,
            Self::Strings => StageBackdropMode::Resonance,
            Self::Claddagh3D => StageBackdropMode::LiquidChrome,
            Self::Depth3D => StageBackdropMode::CinemaBokeh,
            Self::Editorial => StageBackdropMode::FlutedGlass,
            Self::NeonEcho | Self::Tilt => StageBackdropMode::LatentDither,
            Self::Cadenza | Self::Still => StageBackdropMode::Gradient,
        }
    }

    /// Unified scene label pairing the lyric engine with its signature backdrop.
    pub fn scene_label_zh(self) -> &'static str {
        match self {
            Self::Scroll => crate::i18n::text("经典流光 · 隐现流体", "Scroll · Fluid light"),
            Self::Doom => crate::i18n::text("DOOM · 留痕", "DOOM · Afterglow"),
            Self::Nebbia => crate::i18n::text("雾笺雨窗 · 逐笔手写", "Mist · Handwriting"),
            Self::Roma => crate::i18n::text("罗马 · 光认得你", "Roma · Arcades"),
            Self::Monet => crate::i18n::text("莫奈 · 伞下的夏天", "Monet · Summer shade"),
            Self::Album => crate::i18n::text("专辑取色 · 漏掉的一拍", "Album · Offbeat"),
            Self::Mad => crate::i18n::text("MAD · 破格", "MAD · Breakaway"),
            Self::Coast => crate::i18n::text("海风电车", "Coastal Tram"),
            Self::Orbit => crate::i18n::text("星轨纸页", "Paper Orbit"),
            Self::Journal => crate::i18n::text("构筑手稿", "Sketchbook"),
            Self::Cut => crate::i18n::text("切镜 · 朱日折光", "Cut · Red light"),
            Self::Scatter => crate::i18n::text("星图 · 金线星尘", "Star Map · Stardust"),
            Self::Inversion => crate::i18n::text("反相 · 暗房曝光", "Negative · Darkroom"),
            Self::Mirror => crate::i18n::text("水镜 · 月落潮生", "Reflection · Tides"),
            Self::Strings => crate::i18n::text("琴弦 · 丝弦泛音", "Strings · Overtones"),
            Self::Claddagh3D => crate::i18n::text("3D 环幕星轨 · 液态铬光", "Orbit 3D · Chrome"),
            Self::Depth3D => crate::i18n::text("3D 空间纵深 · 光廊", "Depth 3D · Light tunnel"),
            Self::Editorial => crate::i18n::text("黑胶典藏杂志 · 长虹玻璃", "Vinyl · Fluted glass"),
            Self::NeonEcho => crate::i18n::text("柔光重影 · 暗房抖动", "Echo · Darkroom"),
            Self::Cadenza => crate::i18n::text("心象诗笺 · 极简渐变", "Cadence · Gradient"),
            Self::Classic => crate::i18n::text("流光 · 隐现流体", "Flow · Liquid"),
            Self::Partita => crate::i18n::text("云阶 · 隐现流体", "Partita · Cloud steps"),
            Self::Tilt => crate::i18n::text("倾诉 · 暗房抖动", "Tilt · Darkroom"),
            Self::Still => crate::i18n::text("留白 · 极简渐变", "Still · Gradient"),
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|style| style.id() == id).unwrap_or_default()
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Scroll => "scroll",
            Self::Classic => "classic",
            Self::Partita => "partita",
            Self::Tilt => "tilt",
            Self::Cadenza => "cadenza",
            Self::Still => "still",
            Self::Editorial => "editorial",
            Self::NeonEcho => "neon-echo",
            Self::Claddagh3D => "claddagh-3d",
            Self::Depth3D => "depth-3d",
            Self::Doom => "doom",
            Self::Nebbia => "nebbia",
            Self::Roma => "roma",
            Self::Monet => "monet",
            Self::Album => "album-color",
            Self::Mad => "mad",
            Self::Coast => "coast",
            Self::Orbit => "orbit",
            Self::Journal => "journal",
            Self::Cut => "cut",
            Self::Scatter => "scatter",
            Self::Inversion => "inversion",
            Self::Mirror => "mirror",
            Self::Strings => "strings",
        }
    }

    /// Paper, ink and accent are shared by the player and the style samples.
    pub(crate) fn inks(self) -> (u32, u32, u32) {
        match self {
            Self::Roma => (0xefe3cc, 0x281e1a, 0x97391e),
            Self::Monet => (0xe0ecd9, 0x192e43, 0x664778),
            Self::Album => (0x172d92, 0xfff6e5, 0xff4125),
            Self::Mad => (0xd4fa20, 0x101012, 0x101012),
            Self::Coast => (0x1556a8, 0xfffbf4, 0xffda81),
            Self::Orbit => (0x091928, 0xfff4df, 0xffcf78),
            Self::Journal => (0xf9efd9, 0x1b3546, 0xc74939),
            Self::Cut => (0xf3f0e6, 0x242326, 0xbd311f),
            Self::Scatter => (0x111625, 0xf2f2ff, 0xffdf96),
            Self::Inversion => (0x14121d, 0xfff3db, 0xff603b),
            Self::Mirror => (0x091c31, 0xfff7df, 0xffcc82),
            Self::Strings => (0x0d1529, 0xf2f5ff, 0x81f5e9),
            Self::Doom => (0x292326, 0xffecd2, 0xe59755),
            Self::Nebbia => (0x374f5b, 0xf2f9fa, 0x9cdfe6),
            _ => (0xeadfd6, 0x302b2b, 0x664639),
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::Scroll => crate::i18n::text("经典滚动", "Classic scroll"),
            Self::Classic => crate::i18n::text("流光", "Flow"),
            Self::Partita => crate::i18n::text("云阶", "Partita"),
            Self::Tilt => crate::i18n::text("倾诉", "Tilt"),
            Self::Cadenza => crate::i18n::text("心象", "Cadence"),
            Self::Still => crate::i18n::text("留白", "Still"),
            Self::Editorial => crate::i18n::text("黑胶典藏杂志", "Vinyl"),
            Self::NeonEcho => crate::i18n::text("柔光重影", "Soft echo"),
            Self::Claddagh3D => crate::i18n::text("3D 环幕星轨", "Orbit 3D"),
            Self::Depth3D => crate::i18n::text("3D 空间纵深", "Depth 3D"),
            Self::Doom => crate::i18n::text("末日留痕", "Afterglow"),
            Self::Nebbia => crate::i18n::text("雾笺手写", "Mist"),
            Self::Roma => crate::i18n::text("罗马", "Roma"),
            Self::Monet => crate::i18n::text("莫奈", "Monet"),
            Self::Album => crate::i18n::text("专辑取色", "Album"),
            Self::Mad => "MAD",
            Self::Coast => crate::i18n::text("海风电车", "Coastal Tram"),
            Self::Orbit => crate::i18n::text("星轨纸页", "Paper Orbit"),
            Self::Journal => crate::i18n::text("构筑手稿", "Sketchbook"),
            Self::Cut => crate::i18n::text("切镜", "Cut"),
            Self::Scatter => crate::i18n::text("星图", "Star Map"),
            Self::Inversion => crate::i18n::text("反相", "Negative"),
            Self::Mirror => crate::i18n::text("水镜", "Reflection"),
            Self::Strings => crate::i18n::text("琴弦", "Strings"),
        }
    }
}

/* ─────────── lyrics data ─────────── */

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct LoadedLine {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<(f64, f64, String)>,
    pub translation: Option<String>,
    pub romanization: Option<String>,
    // Keep the flattened view for legacy layouts and the voices for the director.
    pub background: Vec<(f64, f64, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub background_vocals: Vec<folia_core::BackgroundVocal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub is_chorus: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) framing: Option<crate::lyric_workshop::Framing>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LoadedLyrics {
    pub word_timed: bool,
    pub lines: Vec<LoadedLine>,
}

impl LoadedLine {
    pub(crate) fn shift_time(&mut self, delta: f64, limit: f64) {
        let shift = |v: f64| (v + delta).clamp(0., limit);
        self.start = shift(self.start);
        self.end = shift(self.end);
        for (a, b, _) in self.words.iter_mut().chain(&mut self.background) {
            *a = shift(*a);
            *b = shift(*b);
        }
        for v in &mut self.background_vocals {
            v.start = shift(v.start);
            v.end = shift(v.end);
            for word in &mut v.words {
                word.start = shift(word.start);
                word.end = shift(word.end);
            }
        }
    }
}

impl LoadedLyrics {
    pub fn has_translation(&self) -> bool {
        self.lines.iter().any(|l| l.translation.as_deref().is_some_and(|t|!t.trim().is_empty())
            || l.background_vocals.iter().any(|v|v.translation.as_deref().is_some_and(|t|!t.trim().is_empty())))
    }

    pub fn has_romanization(&self) -> bool {
        self.lines.iter().any(|l| l.romanization.as_deref().is_some_and(|t|!t.trim().is_empty())
            || l.background_vocals.iter().any(|v|v.romanization.as_deref().is_some_and(|t|!t.trim().is_empty())))
    }

    pub fn active(&self, t: f64) -> Option<usize> {
        self.lines.partition_point(|line| line.start <= t).checked_sub(1)
    }

    /// Keep the reading head close to a fast chorus. A seek, a newly loaded
    /// file or a hidden page should never fly through intermediate verses.
    pub(crate) fn follow(&self, motion: &mut forma_ui::MotionValue, time: f64,
        browse: Option<f32>, snap: bool, dt: f32) -> bool {
        let index = self.active(time).unwrap_or(0);
        let last = self.lines.len().saturating_sub(1) as f32;
        let target = browse.unwrap_or(index as f32).clamp(0., last);
        motion.set_reduced(snap);
        if snap || browse.is_some() || (target - motion.value()).abs() > 2.5 {
            motion.jump_to(target);
            return false;
        }
        let gap = self.lines.get(index).zip(self.lines.get(index+1))
            .map_or(1., |(a,b)| (b.start-a.start) as f32);
        // Critical damping with the same clock as the measured audio head.
        let speed = (0.38 / gap.max(0.10)).clamp(1., 2.25);
        motion.retarget(target);
        motion.step(dt * speed)
    }

    pub fn progress(&self, line: usize, t: f64) -> f32 {
        let l = &self.lines[line];
        ((t - l.start) / (l.end - l.start).max(0.001)).clamp(0.0, 1.0) as f32
    }
}

pub fn load(src: &LyricSource) -> LoadedLyrics {
    from_parsed(folia_lyrics::parse_file(&src.extension, &src.content, &src.translation))
}

pub(crate) fn from_parsed(p: folia_core::Lyrics) -> LoadedLyrics {
    LoadedLyrics {
        word_timed: p.word_timed,
        lines: p
            .lines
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
                LoadedLine {
                    start: l.start,
                    end: l.end,
                    text: l.text,
                    words,
                    translation: l.translation,
                    romanization: l.romanization,
                    background: l
                        .background_vocals
                        .iter()
                        .flat_map(|bg| {
                            if bg.words.is_empty() {
                                vec![(bg.start, bg.end, bg.text.clone())]
                            } else {
                                bg.words
                                    .iter()
                                    .map(|w| (w.start, w.end, w.text.clone()))
                                    .collect()
                            }
                        })
                        .collect(),
                    background_vocals: l.background_vocals,
                    song_part: l.song_part,
                    block_index: l.block_index,
                    agent_id: l.agent_id,
                    is_chorus: l.is_chorus,
                    framing: None,
                }
            })
            .collect(),
    }
}

/* ─────────── stage ─────────── */

#[derive(Clone, Copy)]
pub struct LyricDisplay {
    /// Full-bleed scenes still keep interactive type clear of the player chrome.
    pub safe_edges: (f32, f32),
    /// Use the host card's continuous corners. Immersive stages are full bleed.
    pub corner_radius: f32,
    pub song_id: u64,
    pub(crate) visual: crate::state::track_visual::Performance,
    pub album: [u32; 6],
    pub style: LyricStyle,
    pub font: LyricFont,
    pub(crate) mad_element: crate::music_map::MadElement,
    pub(crate) ink: crate::lyric_ink::Coverage,
    pub translation: bool,
    pub romanization: bool,
    pub word_reveal: bool,
    pub reduced: bool,
    pub browse_line: Option<f32>,
    pub scroll_pos: Option<f32>,
    pub audio_energy: (f32, f32),
}

impl LyricDisplay {
    /// Apply once at the entry to either renderer, before looking up pages,
    /// scores or films. The playback and analysis IDs stay unchanged.
    fn for_performance(mut self) -> Self {
        if self.style.has_performance() {
            self.song_id = self.visual.arrangement(self.song_id);
            self.reduced = self.visual.reduced(self.reduced);
        }
        self
    }
}

struct LineMotion {
    glyphs: Vec<(Range<usize>, folia_lyrics::GraphemeTiming)>,
    enter: f64,
    exit: f64,
    hints: folia_lyrics::RenderHints,
    words: Vec<folia_core::Word>,
    word_glyphs: Vec<Vec<Range<usize>>>,
    units: Vec<(Range<usize>, f32)>,
    rows_cache: Option<(u32, Vec<Range<usize>>, Option<usize>)>,
}

impl LoadedLine {
    pub(crate) fn timed(&self) -> folia_core::Line {
        let line = self;
        folia_core::Line {
            text: line.text.clone(), start: line.start, end: line.end,
            words: line.words.iter().map(|(start,end,text)| folia_core::Word {
                start: *start, end: *end, text: text.clone()
            }).collect(),
            ..Default::default()
        }
    }
}

impl LineMotion {
    fn new(line: &LoadedLine) -> Self {
        let timed = line.timed();
        let glyphs = folia_lyrics::graphemes(&timed.text).into_iter()
            .zip(folia_lyrics::grapheme_timeline(&timed)).collect();
        let hints = folia_lyrics::RenderHints::of(&timed);
        let phases = hints.phases(&timed);
        let mut words = Vec::new();
        let mut units = Vec::new();
        for unit in folia_lyrics::layout_units(&timed, true) {
            let start = words.len();
            let weight = unit.text.chars().map(|c| if c.is_ascii() { 0.57 } else { 1.0 }).sum::<f32>();
            words.extend(folia_lyrics::display_words(&timed, std::slice::from_ref(&unit)));
            if start < words.len() { units.push((start..words.len(), weight + 0.3)); }
        }
        let word_glyphs = words.iter().map(|word| folia_lyrics::graphemes(&word.text)).collect();
        Self {
            glyphs,
            enter: phases.enter,
            exit: phases.exit,
            hints,
            words,
            word_glyphs,
            units,
            rows_cache: None,
        }
    }

    fn ensure_rows(&mut self, row_limit: f32) {
        let key = (row_limit.max(0.0) * 16.0).round() as u32;
        if self.rows_cache.as_ref().map(|(k, _, _)| *k) == Some(key) {
            return;
        }
        let layout = semantic_rows(&self.units, row_limit);
        let featured = layout
            .iter()
            .enumerate()
            .filter(|(_, range)| !range.is_empty())
            .max_by(|(_, a), (_, b)| {
                let duration = |range: &Range<usize>| self.words[range.end - 1].end - self.words[range.start].start;
                duration(a).total_cmp(&duration(b))
            })
            .map(|(row, _)| row);
        self.rows_cache = Some((key, layout, featured));
    }

    fn tail_at(&self, time: f64) -> f32 {
        if self.exit <= f64::EPSILON {
            return if time < self.hints.render_end { 1.0 } else { 0.0 };
        }
        1.0 - ease((time - (self.hints.render_end - self.exit)) / self.exit)
    }
}

type ShapedWord = Arc<smallvec::SmallVec<[WrappedLine; 1]>>;
type WordShapeCache = Rc<RefCell<HashMap<WordShapeKey, ShapedWord>>>;

#[derive(Clone, Eq, PartialEq, Hash)]
struct WordShapeKey {
    text: gpui::SharedString,
    face: gpui::Font,
    font_bits: u32,
    width_bits: u32,
}

pub struct LyricStage {
    responses: std::cell::OnceCell<crate::lyric_ink::Responses>,
    voice_cache: RefCell<[Option<harmony::Voice>; 2]>,
    active_motion: RefCell<[Option<(usize, LineMotion)>; 2]>,
    studio: studio::Cache,
    player_sweep: SweepCache,
    desktop_sweep: SweepCache,
    word_cache: WordShapeCache,
    classic_wrap: RefCell<ClassicWrap>,
    has_translation: bool,
    has_romanization: bool,
    text: Vec<gpui::SharedString>,
    background_text: Vec<gpui::SharedString>,
    pub lyrics: Arc<LoadedLyrics>,
}

impl LyricStage {
    pub fn new(lyrics: impl Into<Arc<LoadedLyrics>>) -> Self {
        let lyrics = lyrics.into();
        let text = lyrics.lines.iter().map(|line| line.text.clone().into()).collect();
        let background_text = lyrics.lines.iter().map(|line| line.background.iter()
            .map(|(_, _, text)| text.as_str()).collect::<String>().into()).collect();
        Self {
            responses: std::cell::OnceCell::new(),
            voice_cache: RefCell::default(),
            has_translation: lyrics.has_translation(),
            has_romanization: lyrics.has_romanization(),
            lyrics,
            active_motion: RefCell::new([None, None]),
            studio: studio::Cache::default(),
            player_sweep: SweepCache::default(),
            desktop_sweep: SweepCache::default(),
            word_cache: WordShapeCache::default(),
            classic_wrap: RefCell::default(),
            text,
            background_text,
        }
    }

    /// Returns the caption and its next visual change on the lyric timeline.
    pub(crate) fn desktop_line(
        &self,
        index: usize,
        time: f64,
        font: f32,
        reveal: bool,
        theme_colors: (u32, u32, u32),
        align: gpui::TextAlign,
    ) -> (AnyElement, Option<f64>) {
        let text = self.text[index].clone();
        let base = div().font_weight(FontWeight::SEMIBOLD).text_size(px(font)).line_height(px(font * 1.13));
        let next_line = self.lyrics.lines.get(index + 1).map(|line| line.start);
        let (front, next_change) = if reveal {
            let mut cache = self.active_motion.borrow_mut();
            let slot = cache.iter().position(|value| value.as_ref().is_some_and(|(key, _)| *key == index));
            let motion = if let Some(slot) = slot {
                &cache[slot].as_ref().unwrap().1
            } else {
                &cache[1].insert((index, LineMotion::new(&self.lyrics.lines[index]))).1
            };
            let next_glyph = motion.glyphs.iter().find(|(_, timing)| time < timing.end)
                .map(|(_, timing)| time.max(timing.start));
            (highlight_front(&motion.glyphs, time, text.len()), next_line.into_iter().chain(next_glyph).min_by(f64::total_cmp))
        } else {
            ((text.len(), text.len(), 0.0), next_line)
        };
        let colors = SweepColors {
            trace: false,
            sung: rgb(theme_colors.0).into(),
            waiting: rgb(theme_colors.1).into(),
            outline: Some(rgb(theme_colors.2).into()),
        };
        let caption = base.relative().w_full().overflow_hidden()
            .child(div().line_clamp(2).opacity(0.0).child(StyledText::new(text.clone())))
            .child(sweep_text(text, font, colors, front, align, &self.desktop_sweep).absolute().inset_0())
            .into_any_element();
        (caption, next_change)
    }

    pub fn render(
        &self,
        window: &gpui::Window,
        palette: ControlPalette,
        width: f32,
        height: f32,
        time: f64,
        display: LyricDisplay,
        seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    ) -> AnyElement {
        let lines = &self.lyrics.lines;
        let active = self.lyrics.active(time);
        if display.style == LyricStyle::Doom || (display.style == LyricStyle::Nebbia && !display.reduced) {
            return self.render_ink(width,height,time,display,seek);
        }
        if display.style.is_kinetic() {
            return self.render_kinetic(window, palette.accent, width, height, time, display.for_performance(), seek);
        }
        if !display.style.is_scrolling() && !display.reduced {
            return self.render_folia(palette, width, height, time, active, display, seek);
        }
        let mut cache = self.active_motion.borrow_mut();
        let cached = &mut cache[0];
        if let Some(index) = active.filter(|_| display.word_reveal && !display.reduced) {
            if cached.as_ref().map(|(line, _)| *line) != Some(index) {
                *cached = Some((index, LineMotion::new(&lines[index])));
            }
        } else {
            *cached = None;
        }
        let focus = active.unwrap_or(0);
        let scroll = display
            .browse_line
            .or_else(|| (!display.reduced).then_some(display.scroll_pos).flatten())
            .unwrap_or_else(|| {
                if display.reduced { focus as f32 } else { line_scroll(lines, focus, time) }
            })
            .clamp(0.0, lines.len().saturating_sub(1) as f32);
        let visible = (scroll.floor() as usize).min(lines.len().saturating_sub(1));
        // Reserve a previous and following line in short landscape windows.
        let font = (width * 0.072).min(height * 0.15).clamp(19.0, 40.0);
        let line_height = font * 1.13;
        let subtitle_font = (font * 0.43).clamp(11.0, 17.0);
        let subtitle_height = subtitle_font * 1.2;
        let row_gap = (font * 0.58)
            .clamp(11.0, 23.0);
        // Anchor the entire song consistently instead of shifting the baseline
        // when one line happens to have a translation and its neighbour does not.
        let translated = (display.translation && self.has_translation)
            || (display.romanization && self.has_romanization);
        let prev_height = line_height + row_gap + if translated { subtitle_height + 6.0 } else { 0.0 };
        let origin = (height * 0.36 - font * 0.45)
            .max((prev_height + 6.0).min((height - line_height) * 0.5))
            .max(10.0);
        let mut stage = div().relative().size_full().overflow_hidden();

        let first = visible.saturating_sub(4);
        let end = lines.len().min(visible + 8);
        let mut wrap = self.classic_wrap.borrow_mut();
        let mut style = window.text_style();
        style.font_weight = FontWeight::SEMIBOLD;
        // Match the padding and font of the rendered row, including its sweep.
        let measure_width = px((width - 20.0).max(1.0));
        let font_size = px(font);
        let mut rows = smallvec::SmallVec::<[(f32, f32, usize); 12]>::new();
        for index in first..end {
            let line = &lines[index];
            let until = lines.get(index + 1).map_or(f64::INFINITY, |next| next.start);
            // A backing phrase can finish just before the next lead starts.
            // Keep room for its release so the new line never overlaps it.
            let tail = if !display.reduced && display.word_reveal { harmony::RELEASE } else { 0. };
            let from = if index == 0 { 0. } else { (line.start - tail).max(0.) };
            let reserve_voice = self.responses().overlaps(from, until);
            let count = [
                line.translation.as_ref().filter(|_| display.translation),
                line.romanization.as_ref().filter(|_| display.romanization),
            ].into_iter().flatten().filter(|text| !text.trim().is_empty()).count()
                + usize::from(reserve_voice);
            let run = style.to_run(self.text[index].len());
            let wrapped = wrap.rows(index, &self.text[index], run, font_size, measure_width, window);
            let main_height = line_height * f32::from(wrapped);
            let extra = if count > 0 { 6.0 + count as f32 * subtitle_height + (count - 1) as f32 * 3.0 } else { 0.0 };
            rows.push((main_height, main_height + extra, count));
        }
        let stride = |row: &(f32, f32, usize)| row.1 + row_gap;
        let focus_row = visible - first;
        let preceding = rows.iter().take(focus_row).map(stride).sum::<f32>();
        let fraction = scroll.fract().clamp(0.0, 1.0);
        let movement = scroll_distance(&rows, focus_row, row_gap, fraction);
        let mut top = origin - preceding - movement;

        for (offset, (main_height, row_height, subtitle_count)) in rows.into_iter().enumerate() {
            let index = first + offset;
            let line = &lines[index];
            let position = index as f32 - scroll;
            let distance = position.abs();
            let (depth_opacity, focus_mix) = scroll_depth(distance);
            let weight = if active == Some(index) { 1.0 } else { (1.0 - distance).clamp(0.0, 1.0) };
            let row_top = top;
            top += row_height + row_gap;
            if row_top >= height {
                break;
            }
            let edge_opacity = lyric_edge_opacity(row_top, main_height, height, font);
            let opacity = depth_opacity
                * if active.is_none() { 0.72 } else { 1.0 }
                * edge_opacity;
            if opacity <= 0.0 {
                continue;
            }
            let motion = cached.as_ref().filter(|(line, _)| *line == index).map(|(_, motion)| motion);
            let ink_color = if active == Some(index) && line.is_chorus {
                gpui::Hsla::from(rgb(palette.text))
                    .blend(gpui::Hsla::from(rgb(palette.accent)).opacity(0.30 + display.audio_energy.1 * 0.22))
            } else if active == Some(index) && display.audio_energy.1 > 0.01 {
                gpui::Hsla::from(rgb(palette.text))
                    .blend(gpui::Hsla::from(rgb(palette.accent)).opacity(display.audio_energy.1 * 0.04))
            } else {
                gpui::Hsla::from(rgb(palette.text))
            };
            let text = self.text[index].clone();
            let foreground = if let Some(motion) = motion {
                let sweep = highlight_front(&motion.glyphs, time, text.len());
                let colors = SweepColors { trace: !display.reduced && display.word_reveal, sung: ink_color, waiting: ink_color.opacity(0.30), outline: None };
                div().relative().w_full().h_full().overflow_hidden()
                    .child(div().opacity(0.0).line_clamp(2).child(StyledText::new(text.clone())))
                    .child(sweep_text(text, font, colors, sweep, gpui::TextAlign::Left, &self.player_sweep).absolute().inset_0())
            } else {
                div().w_full().line_clamp(2).child(StyledText::new(text))
            };
            let subtitled = display.translation || display.romanization;
            let mut subtitles = div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .text_size(px(subtitle_font))
                .line_height(px(subtitle_height))
                .text_color(rgb(palette.text_muted))
                .opacity(weight);
            if subtitled {
                for text in [
                    line.translation.as_ref().filter(|_| display.translation),
                    line.romanization.as_ref().filter(|_| display.romanization),
                ]
                .into_iter()
                .flatten()
                .filter(|text| !text.trim().is_empty())
                {
                    subtitles = subtitles.child(div().truncate().child(text.clone()));
                }
            }
            if index == focus && let Some(voice) = self.harmony_line(
                time, palette, !display.reduced && display.word_reveal,
            ) {
                subtitles = subtitles.child(voice);
            }
            let seek_line = seek.clone();
            let start = line.start;
            let energy = display.audio_energy.1.clamp(0.,1.);
            let lift = if display.reduced || active.is_none() { 0. } else { -(2.5 + energy * 0.9) * focus_mix };
            let accent_bar = (!display.reduced && focus_mix > 0.05 && active.is_some()).then(|| {
                let length = 3. + (main_height * (0.58 + energy * 0.12) - 3.) * focus_mix;
                div()
                    .absolute()
                    .left(px(2.0))
                    .top(px((main_height - length) * 0.5))
                    .w(px(3.0))
                    .h(px(length))
                    .rounded_full()
                    .bg(rgb(palette.accent))
                    .opacity(focus_mix * (0.60 + 0.40 * display.audio_energy.1))
            });
            let hit = div().absolute().top(px(row_top + lift)).left_0().right_0()
                .px(px(10.)).opacity(opacity);
            let content = div().relative().w_full()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .min_w_0()
                    .children(accent_bar)
                    .child(
                        div()
                            .h(px(main_height)).flex_none().overflow_hidden()
                            .text_color(ink_color)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(font))
                            .line_height(px(line_height))
                            .child(foreground),
                    )
                    .when(subtitle_count > 0, |row| row.child(subtitles));
            stage = stage.child(seekable_line(
                hit, index, content, start, palette, display.reduced, seek_line,
            ));
        }
        if !display.reduced
            && let Some(progress) = interlude_progress(lines, active, time)
        {
            stage = stage.child(interlude_dots(palette.accent, progress, time,
                display.audio_energy.0, (origin - 22.0).max(6.0)));
        }
        stage.into_any_element()
    }
}

fn interlude_progress(lines: &[LoadedLine], active: Option<usize>, time: f64) -> Option<f32> {
    let (start, end, lead_in, lead_out) = if let Some(index) = active {
        (lines[index].end, lines.get(index + 1)?.start, 0.6, 1.2)
    } else {
        (0.0, lines.first()?.start, 0.0, 0.8)
    };
    let duration = end - start;
    let minimum = if active.is_some() { 4.0 } else { 2.5 };
    (duration > minimum && time >= start + lead_in && time < end - lead_out)
        .then(|| ((time - start) / duration) as f32)
}

fn interlude_dots(color: u32, progress: f32, time: f64, energy: f32, top: f32) -> gpui::Div {
    let size = 7.0 + energy * 3.0;
    div().absolute().left(px(6.0)).top(px(top)).flex().items_center().gap(px(8.0))
        .children((0..3).map(|index| {
            let phase = (progress * 3.0 - index as f32).clamp(0.0, 1.0);
            let pulse = (time as f32 * 2.8 + index as f32 * 0.9).sin() * 0.5 + 0.5;
            div().size(px(size)).rounded_full().bg(rgb(color))
                .opacity((0.25 + 0.55 * phase + 0.18 * pulse).clamp(0.15, 0.95))
        }))
}

#[derive(Default)]
struct ClassicWrap {
    geometry: Option<(gpui::Font, gpui::Pixels, gpui::Pixels)>,
    recent: VecDeque<(usize, u8)>,
}

impl ClassicWrap {
    fn rows(
        &mut self, index: usize, text: &gpui::SharedString, run: TextRun,
        font_size: gpui::Pixels, width: gpui::Pixels, window: &gpui::Window,
    ) -> u8 {
        let geometry = (run.font.clone(), font_size, width);
        if self.geometry.as_ref() != Some(&geometry) {
            self.geometry = Some(geometry);
            self.recent.clear();
        }
        if let Some((_, count)) = self.recent.iter().find(|(line, _)| *line == index) {
            return *count;
        }
        let count = window.text_system().shape_text(text.clone(), font_size, &[run], Some(width), Some(2))
            .map_or(1, |lines| lines.iter().take(2).map(|line| line.wrap_boundaries().len() + 1)
                .sum::<usize>().clamp(1, 2) as u8);
        if self.recent.len() == 24 {
            self.recent.pop_front();
        }
        self.recent.push_back((index, count));
        count
    }
}

fn highlight_front(
    glyphs: &[(Range<usize>, folia_lyrics::GraphemeTiming)], time: f64, len: usize,
) -> (usize, usize, f32) {
    glyphs.iter().find(|(_, timing)| time < timing.end).map_or((len, len, 0.0), |(range, timing)| {
        let fraction = ((time - timing.start) / (timing.end - timing.start).max(0.001)).clamp(0.0, 1.0);
        (range.start, range.end, fraction as f32)
    })
}

// Each viewport retains only the current highlighted line. Its paint mask
// changes with playback, while shaping only depends on text, style and width.
type SweepCache = Rc<RefCell<Option<Rc<SweepLayout>>>>;

#[derive(Clone, Copy, PartialEq)]
struct SweepColors {
    trace: bool,
    sung: gpui::Hsla,
    waiting: gpui::Hsla,
    outline: Option<gpui::Hsla>,
}

struct SweepLayout {
    text: gpui::SharedString,
    font_size: gpui::Pixels,
    width: gpui::Pixels,
    face: gpui::Font,
    lines: smallvec::SmallVec<[WrappedLine; 1]>,
}

fn sweep_text(
    text: gpui::SharedString, font: f32, colors: SweepColors,
    front: (usize, usize, f32), align: gpui::TextAlign, cache: &SweepCache,
) -> gpui::Canvas<Rc<SweepLayout>> {
    let cache = cache.clone();
    let font_size = px(font);
    let line_height = px(font * 1.13);
    gpui::canvas(
        move |bounds, window, _| {
            let mut style = window.text_style();
            style.font_weight = FontWeight::SEMIBOLD;
            let run = style.to_run(text.len());
            let width = bounds.size.width;
            let mut cache = cache.borrow_mut();
            if let Some(layout) = cache.as_ref().filter(|layout| {
                layout.text == text && layout.width == width && layout.font_size == font_size
                    && layout.face == run.font
            }) {
                return layout.clone();
            }
            let face = run.font.clone();
            let lines = window.text_system().shape_text(text.clone(), font_size, &[run], Some(width), Some(2))
                .unwrap_or_default();
            let layout = Rc::new(SweepLayout {
                text: text.clone(), font_size, width, face, lines,
            });
            *cache = Some(layout.clone());
            layout
        },
        move |bounds, shaped, window, cx| {
            use gpui::{ContentMask, TextAlign, bounds as rect, point, size};
            let (from, to, progress) = front;
            let mut byte = 0;
            let mut y = bounds.origin.y;
            let align_width = Some(bounds.size.width);
            for light in &shaped.lines {
                if y >= bounds.origin.y + bounds.size.height {
                    break;
                }
                let origin = point(bounds.origin.x, y);
                let height = light.size(line_height).height;
                if let Some(outline) = colors.outline {
                    let ring = outline.opacity(0.5);
                    for (x, y) in [
                        (-0.7, 0.0), (0.7, 0.0), (0.0, -0.7), (0.0, 0.7),
                        (-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5),
                    ] {
                        let _ = light.paint_colored(origin + point(px(x), px(y)), line_height,
                            align, align_width, ring, window, cx);
                    }
                    let _ = light.paint_colored(origin + point(px(0.0), px(1.4)), line_height,
                        align, align_width, outline.opacity(0.32), window, cx);
                }
                if from >= byte + light.len() {
                    let _ = light.paint_colored(origin, line_height, align, align_width, colors.sung, window, cx);
                    byte += light.len() + 1; // shape_text separates explicit newline characters.
                    y += height;
                    continue;
                }
                let _ = light.paint_colored(origin, line_height, align, align_width, colors.waiting, window, cx);
                let layout = &light.unwrapped_layout;
                let ends = light.wrap_boundaries().iter().map(|boundary| {
                    let glyph = &layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
                    (glyph.index, glyph.position.x)
                }).chain([(light.len(), layout.width)]);
                let mut begin = 0;
                let mut start_x = px(0.0);
                for (row, (end, end_x)) in ends.enumerate() {
                    if from < byte + begin {
                        break;
                    }
                    let row_width = (end_x - start_x).max(px(0.0));
                    let row_left = match align {
                        TextAlign::Left => px(0.0),
                        TextAlign::Center => (bounds.size.width - row_width) * 0.5,
                        TextAlign::Right => bounds.size.width - row_width,
                    };
                    let x = if from >= byte + end {
                        row_width
                    } else {
                        let left = layout.x_for_index(from - byte);
                        let right = if to - byte >= end { end_x } else { layout.x_for_index(to - byte) };
                        // Follow only the sung cluster, without moving the reading baseline.
                        if colors.trace && progress > 0.0 && right > left {
                            let bloom = (std::f32::consts::PI * progress).sin().max(0.);
                            let h = (line_height * 0.048).clamp(px(1.0), px(2.5));
                            let w = (right - left) * (0.44 + 0.32 * bloom);
                            let pos = point(origin.x + row_left + left - start_x + (right - left - w) * 0.5,
                                y + line_height * (row as f32 + 0.94) - h);
                            window.paint_quad(gpui::fill(rect(pos, size(w, h)), colors.sung.opacity(bloom * 0.66))
                                .corner_radii(h * 0.5));
                        }
                        (left - start_x + (right - left) * progress).max(px(0.0))
                    };
                    if x > px(0.0) {
                        let swept = x.min(row_width);
                        let mask = ContentMask { bounds: rect(point(origin.x + row_left, y + row as f32 * line_height),
                            size(swept, line_height)) };
                        window.with_content_mask(Some(mask), |window| {
                            let _ = light.paint_colored(origin, line_height, align, align_width, colors.sung, window, cx);
                        });
                        if swept < row_width {
                            let feather_total = (row_width - swept).min(px(22.0));
                            let slice_w = feather_total / 5.0;
                            for (step, alpha) in [0.80_f32, 0.58, 0.36, 0.18, 0.06].into_iter().enumerate() {
                                let feather_mask = ContentMask {
                                    bounds: rect(
                                        point(
                                            origin.x + row_left + swept + slice_w * step as f32,
                                            y + row as f32 * line_height,
                                        ),
                                        size(slice_w, line_height),
                                    ),
                                };
                                window.with_content_mask(Some(feather_mask), |window| {
                                    let _ = light.paint_colored(
                                        origin,
                                        line_height,
                                        align,
                                        align_width,
                                        colors.sung.opacity(alpha),
                                        window,
                                        cx,
                                    );
                                });
                            }
                        }
                    }
                    begin = end;
                    start_x = end_x;
                }
                y += height;
                byte += light.len() + 1; // shape_text separates explicit newline characters
            }
        },
    )
}

impl LyricStage {
    fn render_folia(
        &self, palette: ControlPalette, width: f32, height: f32, time: f64,
        active: Option<usize>, display: LyricDisplay,
        seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    ) -> AnyElement {
        let mut stage = div().relative().size_full().overflow_hidden();
        if let Some(progress) = interlude_progress(&self.lyrics.lines, active, time) {
            stage = stage.child(interlude_dots(palette.accent, progress, time,
                display.audio_energy.0, (height * 0.14).clamp(6.0, 48.0)));
        }
        if display.style != LyricStyle::Still
            && let Some(harmony) = self.harmony_caption(time, palette, display.word_reveal && !display.reduced)
        {
            stage = stage.child(harmony);
        }
        if display.style == LyricStyle::Claddagh3D && !self.lyrics.lines.is_empty() {
            let index = active.unwrap_or(0);
            return self.render_claddagh_3d(stage, palette, width, height, time, index, display, seek);
        }
        if display.style == LyricStyle::Depth3D && !self.lyrics.lines.is_empty() {
            let index = active.unwrap_or(0);
            return self.render_depth_3d(stage, palette, width, height, time, index, display, seek);
        }
        let Some(index) = active else { return stage.into_any_element(); };
        let mut cache = self.active_motion.borrow_mut();
        if cache[0].as_ref().map(|(key, _)| *key) != Some(index) {
            if cache[0].as_ref().is_some_and(|(key, _)| *key + 1 == index) {
                cache.swap(0, 1);
            } else {
                cache[1] = None;
            }
            cache[0] = Some((index, LineMotion::new(&self.lyrics.lines[index])));
        }
        let current = &self.lyrics.lines[index];
        let enter = cache[0].as_ref().map_or(0.28, |(_, motion)| motion.enter);
        let enter = self.lyrics.lines.get(index + 1).map_or(enter, |next| {
            enter.min((next.start - current.start).max(0.0) * 0.68)
        });
        let transition = if enter <= f64::EPSILON { 1.0 } else { ease((time - current.start) / enter) };
        let style = display.style;
        for (key, alpha, leaving) in [
            (index.checked_sub(1), 1.0 - transition, true), (Some(index), transition, false),
        ] {
            let Some(key) = key.filter(|_| alpha > 0.0) else { continue; };
            let line = &self.lyrics.lines[key];
            let slot = usize::from(leaving);
            if cache[slot].as_ref().map(|(key, _)| *key) != Some(key) {
                cache[slot] = Some((key, LineMotion::new(line)));
            }
            let motion = &mut cache[slot].as_mut().unwrap().1;
            // The old line can fade further, but never regain opacity when a
            // new line starts after an instrumental gap.
            let tail = motion.tail_at(time);
            if tail <= 0.0 { continue; }
            let word_time = if leaving { current.start } else { time };
            let font = (width * if style == LyricStyle::Classic { 0.096 } else { 0.083 }).clamp(22.0, 58.0);
            let chorus_scale = if line.is_chorus { 1.04 } else { 1.0 };
            let vocal_boost = 1.0 + display.audio_energy.1 * 0.45;
            if style == LyricStyle::Still {
                let still_font = (width * 0.078 * chorus_scale).clamp(20.0, 48.0);
                let ink: gpui::Hsla = if line.is_chorus {
                    gpui::Hsla::from(rgb(palette.text))
                        .blend(gpui::Hsla::from(rgb(palette.accent)).opacity(0.32 + display.audio_energy.1 * 0.24))
                } else {
                    rgb(palette.text).into()
                };
                let mut rows = div().w_full().flex().flex_col().items_center().gap(px(10.0))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(still_font))
                            .line_height(px(still_font * 1.24))
                            .text_color(ink)
                            .child(self.text[key].clone()),
                    );
                for text in [
                    line.translation.as_ref().filter(|_| display.translation),
                    line.romanization.as_ref().filter(|_| display.romanization),
                ]
                .into_iter()
                .flatten()
                {
                    rows = rows.child(
                        div()
                            .text_center()
                            .text_size(px(14.0))
                            .text_color(rgb(palette.text_muted))
                            .child(text.clone()),
                    );
                }
                if !self.background_text[key].is_empty() {
                    rows = rows.child(
                        div()
                            .text_center()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_muted))
                            .child(self.background_text[key].clone()),
                    );
                }
                let start = line.start;
                let seek_line = seek.clone();
                let still_row = if leaving {
                    rows.into_any_element()
                } else {
                    seekable_line(
                        div().w_full(), key, rows, start, palette, display.reduced, seek_line,
                    )
                };
                let offset = if leaving { -transition } else { 1.0 - transition };
                let breath = if leaving { 0.0 } else { line_breathing(time, display.audio_energy.0) };
                stage = stage.child(
                    div()
                        .absolute()
                        .size_full()
                        .px(px(16.0))
                        .flex()
                        .items_center()
                        .top(px(offset * 12.0 + breath))
                        .opacity(alpha * tail)
                        .child(still_row),
                );
                continue;
            }
            if style == LyricStyle::Cadenza {
                let cadenza_font = (width * 0.074).clamp(20.0, 46.0);
                let cloud = cadenza_layout(&motion.words, width, height, cadenza_font);
                let cx0 = width * 0.5;
                let cy0 = height * 0.48;
                let ink_base: gpui::Hsla = rgb(palette.text).into();
                let accent_hsla: gpui::Hsla = rgb(palette.accent).into();
                let mut cloud_layer = div().relative().size_full();
                // Paint waiting -> passed -> active Z-order so active words rise cleanly to the front.
                let z_tier = |w: &folia_core::Word| -> u8 {
                    if word_time < w.start - motion.hints.word_lookahead() {
                        0
                    } else if word_time > w.end + 0.15 {
                        1
                    } else {
                        2
                    }
                };
                let mut order: Vec<usize> = (0..cloud.len()).collect();
                order.sort_by_key(|&idx| z_tier(&motion.words[cloud[idx].word_idx]));
                for idx in order {
                    let item = &cloud[idx];
                    let word = &motion.words[item.word_idx];
                    let active_at = word.start - motion.hints.word_lookahead();
                    let dur = (word.end - word.start).max(0.08);
                    // Seek-deterministic closed-form exponential pose tracking.
                    let active_age = (word_time - active_at).max(0.0) as f32;
                    let after = (word_time - word.end).max(0.0) as f32;
                    let arrive = if word_time < active_at {
                        0.0
                    } else {
                        1.0 - (-11.0 * active_age).exp()
                    };
                    let settle = if word_time <= word.end {
                        0.0
                    } else {
                        1.0 - (-7.0 * after).exp()
                    };
                    let p = ((word_time - word.start) / dur).clamp(0.0, 1.0) as f32;
                    let shimmer = if word_time >= word.start && word_time <= word.end {
                        (std::f32::consts::PI * p).sin()
                    } else {
                        0.0
                    };
                    let scale_now = item.scale
                        * (if word_time < active_at {
                            0.84
                        } else {
                            0.84 + 0.16 * arrive + 0.12 * shimmer * if item.is_hero { 1.0 } else { 0.85 }
                                - 0.06 * settle
                        })
                        * chorus_scale;
                    let alpha_now = if !display.word_reveal {
                        1.0
                    } else if word_time < active_at {
                        0.26
                    } else {
                        (0.32 + 0.68 * arrive - 0.34 * settle).clamp(0.24, 1.0)
                    };
                    let seed = (key as f32 * 5.71 + item.word_idx as f32 * 3.17).sin();
                    let radial_drift = settle * (if item.is_hero { 3.0 } else { 8.0 });
                    let dir_len = (item.x * item.x + item.y * item.y).sqrt().max(1.0);
                    let dx = item.x + (item.x / dir_len) * radial_drift;
                    let dy = item.y + (item.y / dir_len) * radial_drift
                        - display.audio_energy.0 * 9.0 * item.scale
                        + ((word_time as f32 * 1.4 + item.word_idx as f32 * 0.9).sin() * 2.5);
                    let glow_now = (shimmer * (0.85 + display.audio_energy.1 * 0.6)).clamp(0.0, 1.4);
                    let color = if item.is_hero {
                        ink_base.blend(accent_hsla.opacity((0.45 + 0.55 * arrive - 0.35 * settle).clamp(0.25, 1.0)))
                    } else {
                        ink_base.blend(accent_hsla.opacity((shimmer * 0.85 * vocal_boost).min(0.95)))
                    }
                    .opacity(alpha_now);
                    let word_font = cadenza_font * item.scale;
                    let box_w = (item.half_w * 2.25).max(word_font * 1.3);
                    let box_h = word_font * 1.25;
                    cloud_layer = cloud_layer.child(
                        div()
                            .absolute()
                            .left(px(cx0 + dx - box_w * 0.5))
                            .top(px(cy0 + dy - box_h * 0.5))
                            .w(px(box_w))
                            .h(px(box_h))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                floating_word(
                                    word.text.clone().into(),
                                    word_font,
                                    color,
                                    scale_now / item.scale,
                                    (seed * 3.5 * (1.0 - shimmer * 0.6)).to_radians(),
                                    0.0,
                                    glow_now,
                                    0.0,
                                    &self.word_cache,
                                )
                                .size_full(),
                            ),
                    );
                }
                let mut sub_stack = div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .bottom(px(12.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0));
                for sub in [
                    line.translation.as_ref().filter(|_| display.translation),
                    line.romanization.as_ref().filter(|_| display.romanization),
                ]
                .into_iter()
                .flatten()
                {
                    sub_stack = sub_stack.child(
                        div()
                            .text_center()
                            .text_size(px(13.5))
                            .text_color(rgb(palette.text_muted))
                            .child(sub.clone()),
                    );
                }
                let start = line.start;
                let seek_line = seek.clone();
                let wrapper = if leaving {
                    cloud_layer.child(sub_stack).into_any_element()
                } else {
                    seekable_line(
                        div().size_full(), key, cloud_layer.child(sub_stack), start, palette, display.reduced, seek_line,
                    )
                };
                let offset = if leaving { -transition } else { 1.0 - transition };
                stage = stage.child(
                    div()
                        .absolute()
                        .size_full()
                        .top(px(offset * 14.0))
                        .opacity(alpha * tail)
                        .child(wrapper),
                );
                continue;
            }
            if style == LyricStyle::Editorial {
                let base_font = (width * 0.068 * chorus_scale).clamp(21.0, 44.0);
                motion.ensure_rows((width / base_font * 0.68).max(4.0));
                let (layout, featured_row) = motion
                    .rows_cache
                    .as_ref()
                    .map(|(_, rows, featured)| (rows.as_slice(), *featured))
                    .unwrap();
                let ed_font = base_font
                    .min((height * 0.50 / layout.len().max(1) as f32 / 1.48).max(16.0));
                let line_dur = (line.end - line.start).max(0.25);
                let line_prog = ((word_time - line.start) / line_dur).clamp(0.0, 1.0) as f32;
                let total_secs = line.start.max(0.0).floor() as u64;
                let folio_no = format!("{:02}", key + 1);
                let total_no = format!("{:02}", self.lyrics.lines.len().max(1));
                let clock_txt = format!("{:02}:{:02}", total_secs / 60, total_secs % 60);
                let bass = if display.reduced { 0.0 } else { display.audio_energy.0 };
                let vocal = if display.reduced { 0.0 } else { display.audio_energy.1 };
                let accent_hsla: gpui::Hsla = rgb(palette.accent).into();
                let ink_hsla: gpui::Hsla = rgb(palette.text).into();
                let muted_hsla: gpui::Hsla = rgb(palette.text_muted).into();
                let on_accent_hsla: gpui::Hsla = rgb(palette.on_accent).into();

                let spread_w = (width * 0.90).clamp(260.0, 860.0);
                let watermark_size = (height * 0.44).clamp(96.0, 210.0);
                let watermark_scale = 1.0 + bass * 0.035;
                let watermark = div()
                    .absolute()
                    .left(px(-14.0))
                    .top(px(-watermark_size * 0.22))
                    .w(px(watermark_size * 1.45))
                    .h(px(watermark_size * 1.15))
                    .child(
                        floating_word(
                            folio_no.clone().into(),
                            watermark_size,
                            accent_hsla.blend(ink_hsla.opacity(0.45)).opacity(0.075 + vocal * 0.025),
                            watermark_scale,
                            (-2.5f32).to_radians(),
                            0.0,
                            0.0,
                            -0.16,
                            &self.word_cache,
                        )
                        .size_full(),
                    );

                // Double-ruled print masthead bar with live accent sweep needle.
                let masthead = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .font_family("Consolas")
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(muted_hsla.opacity(0.92))
                                    .child(format!("FORMA EDITION  ·  SIDE A  ·  NO.{folio_no}/{total_no}")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(10.5))
                                            .text_color(muted_hsla.opacity(0.86))
                                            .child(clock_txt),
                                    )
                                    .child(if line.is_chorus {
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(3.0))
                                            .bg(accent_hsla)
                                            .font_family("Consolas")
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(on_accent_hsla)
                                            .child("CHORUS")
                                    } else {
                                        div()
                                            .px(px(7.0))
                                            .py(px(1.5))
                                            .rounded(px(3.0))
                                            .border_1()
                                            .border_color(ink_hsla.opacity(0.24))
                                            .font_family("Consolas")
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(muted_hsla.opacity(0.90))
                                            .child("VERSE")
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(2.5))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(1.5))
                                    .bg(ink_hsla.opacity(0.22))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(gpui::relative(line_prog.max(0.015)))
                                            .bg(accent_hsla),
                                    ),
                            )
                            .child(div().w_full().h(px(0.5)).bg(ink_hsla.opacity(0.12))),
                    );

                // Asymmetric hero body with left vertical timeline spine & opening quote mark.
                let hero_row_idx = featured_row.unwrap_or(0);
                let mut stanza = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px((ed_font * 0.24).clamp(6.0, 16.0)));

                for (row, range) in layout.iter().enumerate() {
                    let words = &motion.words[range.clone()];
                    let is_hero = row == hero_row_idx;
                    let row_font = ed_font * if is_hero { 1.56 } else { 0.88 };
                    let indent = if is_hero {
                        0.0
                    } else {
                        ((row as f32) * 18.0).min(42.0)
                    };
                    let mut band = div()
                        .w_full()
                        .pl(px(indent))
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap_x(px((ed_font * 0.16).clamp(4.0, 11.0)))
                        .gap_y(px(5.0))
                        .line_height(px(row_font * 1.12))
                        .font_weight(if is_hero {
                            FontWeight::EXTRA_BOLD
                        } else {
                            FontWeight::MEDIUM
                        });
                    for word in words {
                        let dur = (word.end - word.start).max(0.06);
                        let p = ((word_time - word.start) / dur).clamp(0.0, 1.0) as f32;
                        let active_now =
                            display.word_reveal && word_time >= word.start && word_time <= word.end;
                        let sung_past = !display.word_reveal || word_time > word.end;
                        let kick = if !display.reduced && active_now {
                            -(std::f32::consts::PI * p).sin() * if is_hero { 5.0 } else { 2.8 }
                        } else {
                            0.0
                        };
                        let col = if !display.word_reveal {
                            if is_hero { ink_hsla } else { ink_hsla.opacity(0.84) }
                        } else if word_time < word.start {
                            ink_hsla.opacity(if is_hero { 0.28 } else { 0.34 })
                        } else if word_time <= word.end {
                            let mix = (0.38 + 0.62 * p).min(1.0);
                            ink_hsla.blend(accent_hsla.opacity(if is_hero { 0.68 * mix } else { 0.36 * mix }))
                        } else {
                            ink_hsla.opacity(if is_hero { 0.98 } else { 0.84 })
                        };
                        let underline_op = if is_hero && display.word_reveal {
                            if active_now {
                                0.85 * p
                            } else if sung_past {
                                0.36
                            } else {
                                0.0
                            }
                        } else {
                            0.0
                        };
                        let mut word_el = div()
                            .relative()
                            .top(px(kick))
                            .pb(px(if is_hero { 3.0 } else { 0.0 }))
                            .text_size(px(row_font))
                            .when(is_hero && line.is_chorus, |w| w.italic())
                            .text_color(col)
                            .child(word.text.clone());
                        if underline_op > 0.02 {
                            word_el = word_el.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .h(px(2.0))
                                    .rounded(px(1.0))
                                    .bg(accent_hsla.opacity(underline_op)),
                            );
                        }
                        band = band.child(word_el);
                    }
                    stanza = stanza.child(band);
                }

                let spine = div()
                    .w(px(22.0))
                    .flex_none()
                    .self_stretch()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(4.0))
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family("Georgia")
                            .text_size(px((ed_font * 1.1).clamp(24.0, 44.0)))
                            .line_height(px((ed_font * 0.82).clamp(18.0, 32.0)))
                            .text_color(accent_hsla.opacity(0.82))
                            .child("“"),
                    )
                    .child(
                        div()
                            .w(px(2.0))
                            .flex_1()
                            .min_h(px(26.0))
                            .rounded(px(1.0))
                            .bg(ink_hsla.opacity(0.14))
                            .overflow_hidden()
                            .child(
                                div()
                                    .w_full()
                                    .h(gpui::relative(line_prog.clamp(0.08, 1.0)))
                                    .bg(accent_hsla.opacity(0.88)),
                            ),
                    );

                let middle_spread = div()
                    .w_full()
                    .py(px(8.0))
                    .flex()
                    .items_stretch()
                    .gap(px(14.0))
                    .child(spine)
                    .child(stanza);

                // Bottom editorial colophon: left translation footnote + right upcoming line whisper.
                let subs: Vec<String> = [
                    line.translation.as_ref().filter(|_| display.translation),
                    line.romanization.as_ref().filter(|_| display.romanization),
                ]
                .into_iter()
                .flatten()
                .cloned()
                .collect();
                let next_preview = self
                    .lyrics
                    .lines
                    .get(key + 1)
                    .map(|l| l.text.trim().to_string())
                    .filter(|s| !s.is_empty());

                let mut colophon_row = div()
                    .w_full()
                    .pt(px(10.0))
                    .border_t_1()
                    .border_color(ink_hsla.opacity(0.14))
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(18.0));

                if !subs.is_empty() {
                    let mut foot = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(accent_hsla.opacity(0.82))
                                .child("TRANSLATION"),
                        );
                    for sub in subs {
                        foot = foot.child(
                            div()
                                .text_size(px(13.5))
                                .line_height(px(19.0))
                                .text_color(muted_hsla.opacity(0.94))
                                .child(sub),
                        );
                    }
                    colophon_row = colophon_row.child(foot);
                } else {
                    colophon_row = colophon_row.child(
                        div()
                            .flex_1()
                            .font_family("Consolas")
                            .text_size(px(9.5))
                            .text_color(muted_hsla.opacity(0.62))
                            .child(if self.background_text[key].is_empty() {
                                gpui::SharedString::from("HI-RES LINER NOTES")
                            } else {
                                self.background_text[key].clone()
                            }),
                    );
                }

                if let Some(next_txt) = next_preview {
                    colophon_row = colophon_row.child(
                        div()
                            .w(px((spread_w * 0.36).clamp(110.0, 270.0)))
                            .flex_none()
                            .pl(px(10.0))
                            .border_l_1()
                            .border_color(ink_hsla.opacity(0.14))
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .font_family("Consolas")
                                    .text_size(px(9.0))
                                    .text_color(muted_hsla.opacity(0.72))
                                    .child("NEXT  ▸"),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_right()
                                    .truncate()
                                    .text_size(px(12.0))
                                    .text_color(muted_hsla.opacity(0.74))
                                    .child(next_txt),
                            ),
                    );
                }

                let spread = div()
                    .relative()
                    .w(px(spread_w))
                    .max_w_full()
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(watermark)
                    // Delicate print registration corner marks (top-left & bottom-right)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .w(px(12.0))
                            .h(px(12.0))
                            .border_t_1()
                            .border_l_1()
                            .border_color(accent_hsla.opacity(0.42)),
                    )
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .bottom_0()
                            .w(px(12.0))
                            .h(px(12.0))
                            .border_b_1()
                            .border_r_1()
                            .border_color(accent_hsla.opacity(0.42)),
                    )
                    .child(masthead)
                    .child(middle_spread)
                    .child(colophon_row);

                let start = line.start;
                let seek_line = seek.clone();
                let card = if leaving {
                    spread.into_any_element()
                } else {
                    seekable_line(
                        div().w(px(spread_w)).max_w_full(), key, spread, start, palette, display.reduced, seek_line,
                    )
                };
                let slide_y = if display.reduced {
                    0.0
                } else if leaving {
                    -transition * 18.0
                } else {
                    (1.0 - transition) * 20.0
                };
                let slide_x = if display.reduced {
                    0.0
                } else if leaving {
                    -transition * 12.0
                } else {
                    (1.0 - transition) * 14.0
                };
                stage = stage.child(
                    div()
                        .absolute()
                        .size_full()
                        .px(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .left(px(slide_x))
                        .top(px(slide_y))
                        .opacity(alpha * tail)
                        .child(card),
                );
                continue;
            }
            if style == LyricStyle::NeonEcho {
                let neon_font = (width * 0.084 * chorus_scale).clamp(22.0, 54.0);
                let bass = if display.reduced { 0.0 } else { display.audio_energy.0 };
                let vocal = if display.reduced { 0.0 } else { display.audio_energy.1 };
                let accent_hsla: gpui::Hsla = rgb(palette.accent).into();
                let ink_hsla: gpui::Hsla = rgb(palette.text).into();
                let muted_hsla: gpui::Hsla = rgb(palette.text_muted).into();

                let drift_base = if display.reduced {
                    2.0
                } else {
                    2.8 + bass * 6.5 + vocal * 3.5 + if leaving { transition * 12.0 } else { (1.0 - transition) * 8.0 }
                };
                let sway = if display.reduced { 0.0 } else { (time as f32 * 1.9).sin() * 1.8 };
                let echo_a_op = (0.24 + vocal * 0.28 + bass * 0.14).clamp(0.18, 0.56);
                let echo_b_op = (0.16 + bass * 0.22).clamp(0.12, 0.42);

                let text_full = self.text[key].clone();
                let foreground_text: AnyElement = if display.word_reveal && !motion.glyphs.is_empty() {
                    let highlights = motion.glyphs.iter().map(|(bytes, timing)| {
                        let dur = (timing.end - timing.start).max(0.04);
                        let p = ((word_time - timing.start) / dur).clamp(0.0, 1.0) as f32;
                        let lit = ease(f64::from(p));
                        let active_glow = if word_time >= timing.start && word_time <= timing.end {
                            (std::f32::consts::PI * p).sin() * (0.48 + vocal * 0.35)
                        } else {
                            0.0
                        };
                        (
                            bytes.clone(),
                            HighlightStyle {
                                color: Some(
                                    ink_hsla.blend(accent_hsla.opacity(active_glow.clamp(0.0, 0.78))),
                                ),
                                fade_out: Some((1.0 - (0.34 + 0.66 * lit)).clamp(0.0, 0.66)),
                                ..Default::default()
                            },
                        )
                    });
                    div()
                        .relative()
                        .w_full()
                        .text_center()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(neon_font))
                        .line_height(px(neon_font * 1.20))
                        .text_color(ink_hsla)
                        .child(StyledText::new(text_full.clone()).with_highlights(highlights))
                        .into_any_element()
                } else {
                    div()
                        .relative()
                        .w_full()
                        .text_center()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(neon_font))
                        .line_height(px(neon_font * 1.20))
                        .text_color(ink_hsla)
                        .child(text_full.clone())
                        .into_any_element()
                };

                let echo_box = div()
                    .relative()
                    .w_full()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .left(px(-drift_base + sway))
                            .top(px(-drift_base * 0.42))
                            .text_center()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(neon_font))
                            .line_height(px(neon_font * 1.20))
                            .text_color(accent_hsla.opacity(echo_a_op))
                            .child(text_full.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .left(px(drift_base * 1.12 - sway))
                            .top(px(drift_base * 0.38))
                            .text_center()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(neon_font))
                            .line_height(px(neon_font * 1.20))
                            .text_color(
                                ink_hsla
                                    .blend(accent_hsla.opacity(0.45))
                                    .opacity(echo_b_op),
                            )
                            .child(text_full),
                    )
                    .child(foreground_text);

                let mut stack = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(echo_box);
                for sub in [
                    line.translation.as_ref().filter(|_| display.translation),
                    line.romanization.as_ref().filter(|_| display.romanization),
                ]
                .into_iter()
                .flatten()
                {
                    stack = stack.child(
                        div()
                            .text_center()
                            .text_size(px(14.0))
                            .text_color(muted_hsla.opacity(0.92))
                            .child(sub.clone()),
                    );
                }
                if !self.background_text[key].is_empty() {
                    stack = stack.child(
                        div()
                            .text_center()
                            .text_size(px(12.0))
                            .text_color(muted_hsla.opacity(0.78))
                            .child(self.background_text[key].clone()),
                    );
                }
                let start = line.start;
                let seek_line = seek.clone();
                let node = if leaving {
                    stack.into_any_element()
                } else {
                    seekable_line(
                        div().w_full(), key, stack, start, palette, display.reduced, seek_line,
                    )
                };
                let offset = if leaving { -transition } else { 1.0 - transition };
                let breath = if leaving || display.reduced {
                    0.0
                } else {
                    line_breathing(time, display.audio_energy.0)
                };
                stage = stage.child(
                    div()
                        .absolute()
                        .size_full()
                        .px(px(20.0))
                        .flex()
                        .items_center()
                        .top(px(offset * 14.0 + breath))
                        .opacity(alpha * tail)
                        .child(node),
                );
                continue;
            }
            let row_limit = width / font * match style {
                LyricStyle::Classic => 0.88,
                LyricStyle::Partita => 0.49,
                LyricStyle::Tilt => 0.66,
                LyricStyle::Scroll
                | LyricStyle::Cadenza
                | LyricStyle::Still
                | LyricStyle::Editorial
                | LyricStyle::NeonEcho
                | LyricStyle::Claddagh3D
                | LyricStyle::Depth3D
                | LyricStyle::Doom | LyricStyle::Nebbia | LyricStyle::Cut | LyricStyle::Scatter
                | LyricStyle::Inversion | LyricStyle::Mirror | LyricStyle::Strings
                | LyricStyle::Roma | LyricStyle::Monet | LyricStyle::Album | LyricStyle::Mad
                | LyricStyle::Coast | LyricStyle::Orbit | LyricStyle::Journal => unreachable!(),
            };
            motion.ensure_rows(row_limit);
            let motion = &*motion;
            let (layout, featured_row) = motion
                .rows_cache
                .as_ref()
                .map(|(_, rows, featured)| (rows.as_slice(), *featured))
                .unwrap();
            let font = font.min((height * 0.62 / layout.len().max(1) as f32 / 1.5).max(15.0));
            let elapsed = word_time - line.start;
            let mut rows = div().w_full().flex().flex_col().items_center().gap(px(font * 0.25));
            for (row, range) in layout.iter().enumerate() {
                let words = &motion.words[range.clone()];
                let from = words[0].start;
                let entry = if motion.enter < 0.1 {
                    1.0
                } else {
                    let stagger = row as f64 * motion.enter * 0.20;
                    match style {
                        LyricStyle::Classic => 1.0,
                        LyricStyle::Partita => ease((word_time - (from - 0.42).max(line.start + stagger).min(from)) / motion.enter),
                        LyricStyle::Tilt => ease((word_time - (from - 0.28).max(line.start)) / (motion.enter * 1.24)),
                        LyricStyle::Scroll
                        | LyricStyle::Cadenza
                        | LyricStyle::Still
                        | LyricStyle::Editorial
                        | LyricStyle::NeonEcho
                        | LyricStyle::Claddagh3D
                        | LyricStyle::Depth3D
                        | LyricStyle::Doom | LyricStyle::Nebbia | LyricStyle::Cut | LyricStyle::Scatter
                | LyricStyle::Inversion | LyricStyle::Mirror | LyricStyle::Strings
                | LyricStyle::Roma | LyricStyle::Monet | LyricStyle::Album | LyricStyle::Mad
                | LyricStyle::Coast | LyricStyle::Orbit | LyricStyle::Journal => unreachable!(),
                    }
                };
                let featured = style == LyricStyle::Tilt && featured_row == Some(row);
                let direction = if row % 2 == 0 { -1.0 } else { 1.0 };
                let row_font = font * if featured { 1.42 } else if style == LyricStyle::Tilt { 0.83 } else { 1.0 };
                let mut band = div().relative().flex().flex_wrap().items_center().max_w_full()
                    .when(style != LyricStyle::Partita, |band| band.w_full())
                    .when(style == LyricStyle::Partita, |band| band.px(px(14.0)))
                    .justify_center().gap_x(px(font * 0.18)).gap_y(px(font * 0.18))
                    .font_weight(FontWeight::SEMIBOLD).line_height(px(row_font * 1.16))
                    .opacity(entry)
                    .left(px(if style == LyricStyle::Partita { (row as f32 - (layout.len() - 1) as f32 * 0.5) * font * 0.44 + direction * (1.0 - entry) * 33.0 } else { 0.0 }))
                    .top(px(if style == LyricStyle::Tilt { (1.0 - entry) * 20.0 } else { 0.0 }));
                if style == LyricStyle::Partita && layout.len() > 1 {
                    let guide_color = gpui::Hsla::from(rgb(palette.accent))
                        .blend(gpui::Hsla::from(rgb(palette.text)).opacity(entry * 0.58));
                    let guide_op = 0.68 - entry * 0.34;
                    let arm_w = (16.0 + row_font * 0.56) * entry;
                    let arm_h = (row_font * 0.26).max(8.0);
                    let tl_guide = div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(arm_w))
                        .h(px(arm_h))
                        .border_t_1()
                        .border_l_1()
                        .border_color(guide_color)
                        .opacity(guide_op);
                    let br_guide = div()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .w(px(arm_w))
                        .h(px(arm_h))
                        .border_b_1()
                        .border_r_1()
                        .border_color(guide_color)
                        .opacity(guide_op);
                    band = band.child(tl_guide).child(br_guide);
                }
                for (index, word) in words.iter().enumerate() {
                    let duration = (word.end - word.start).max(0.05);
                    let p = ((word_time - word.start) / duration).clamp(0.0, 1.0) as f32;
                    let envelope = if display.word_reveal { (std::f32::consts::PI * p).sin() } else { 0.0 };
                    let age = (word_time - word.start + motion.hints.word_lookahead()).max(0.0);
                    let arrive = if motion.enter < 0.1 { 1.0 } else { ease(age / 0.26) };
                    let settled = ease((word_time - word.end) / 0.65);
                    let spring = if motion.enter < 0.1 { 0.0 } else { spring_offset(age as f32) };
                    let offset = (elapsed as f32 * 0.7 + index as f32 * 0.76).sin() * row_font * 0.029 + if style == LyricStyle::Tilt {
                        (1.0 - arrive) * 14.0 - envelope * 3.0
                    } else {
                        spring * 8.0 - envelope * row_font * 0.18
                            + settled * (1.5 + (index % 3) as f32)
                    };
                    let ink: gpui::Hsla = rgb(if featured { palette.accent } else { palette.text }).into();
                    let accent: gpui::Hsla = rgb(palette.accent).into();
                    let extra_gap = if style != LyricStyle::Tilt && index + 1 < words.len() {
                        let est_w = |s: &str| {
                            s.chars().map(|c| if c.is_ascii() { 0.57 } else { 1.0 }).sum::<f32>() * row_font
                        };
                        word_pair_extra_gap(
                            est_w(&word.text),
                            est_w(&words[index + 1].text),
                            row_font,
                            if style == LyricStyle::Partita { 1.28 } else { 1.22 },
                            7.0,
                        )
                    } else {
                        0.0
                    };
                    let mut word_view = div().relative().top(px(offset)).min_w_0().max_w_full()
                        .when(extra_gap > 0.2, |w| w.mr(px(extra_gap)))
                        .text_size(px(row_font)).when(featured, |word| word.italic());
                    if style == LyricStyle::Tilt && display.word_reveal {
                        let glyphs = &motion.word_glyphs[range.start + index];
                        let count = glyphs.len() as f32;
                        let since = word_time - (from - 0.25).max(line.start);
                        let highlights = glyphs.iter().enumerate().map(|(glyph, bytes)| {
                            let reveal = if motion.enter < 0.1 { 1.0 }
                                else { ease((since - glyph as f64 * 0.045) / 0.50) };
                            let lit = ease(f64::from(count * p - glyph as f32));
                            (bytes.clone(), HighlightStyle {
                                color: Some(accent.opacity(envelope * lit * 0.67)),
                                fade_out: Some(1.0 - reveal * (0.38 + 0.62 * lit)),
                                ..Default::default()
                            })
                        });
                        let text = word.text.clone();
                        let glyph_style = StyledText::new(text.clone()).with_highlights(highlights);
                        if featured && glyphs.len() == 1 {
                            let stagger = if index % 2 == 0 { -1.0 } else { 1.0 };
                            let glyph_y = stagger * row_font * (0.045 + (1.0 - entry) * 0.11) - envelope * 3.0;
                            let ink = ink.opacity((0.35 + 0.65 * arrive).min(1.0));
                            word_view = word_view.top(px(glyph_y))
                                .child(div().opacity(0.0).child(text.clone()))
                                .child(floating_word(
                                    text.into(),
                                    row_font,
                                    ink,
                                    0.96 + envelope * 0.16,
                                    (stagger * 2.4 - (1.0 - entry) * 8.0).to_radians(),
                                    0.0,
                                    0.0,
                                    -0.20,
                                    &self.word_cache,
                                )
                                    .absolute().inset_0());
                        } else {
                            word_view = word_view.text_color(ink).child(glyph_style);
                        }
                    } else if style != LyricStyle::Tilt {
                        let active_at = word.start - motion.hints.word_lookahead();
                        let passed_at = motion.hints.word_active_end(word.start, word.end);
                        let active_dur = (passed_at - word.start).max(0.08);
                        let (glow_base, color_mix, passed_drift, scale_boost) = if !display.word_reveal {
                            (0.0, 0.0, 0.0, 0.0)
                        } else if word_time < active_at {
                            (0.0, 0.0, 0.0, 0.0)
                        } else if word_time <= passed_at {
                            let elapsed_w = word_time - active_at;
                            let g = reveal_glow(motion.hints.reveal, elapsed_w, active_dur);
                            let c = ease(elapsed_w / active_dur);
                            let peak = if style == LyricStyle::Partita { 0.28 } else { 0.22 };
                            (g, c, 0.0, peak * g)
                        } else {
                            let after = word_time - passed_at;
                            let full = reveal_glow(motion.hints.reveal, passed_at - active_at, active_dur);
                            let g = full * (1.0 - ease(after / 0.30));
                            let decay = match motion.hints.reveal {
                                folia_lyrics::Reveal::Instant => 0.12,
                                folia_lyrics::Reveal::Fast => 0.24,
                                folia_lyrics::Reveal::Normal => 0.65,
                            };
                            let c = (1.0 - ease(after / decay)).max(0.0);
                            let peak = if style == LyricStyle::Partita { 0.28 } else { 0.22 };
                            (g, c, ease(after / 2.8) * 4.5, peak * g)
                        };
                        let seed = (key as f32 * 7.31 + row as f32 * 2.63 + index as f32 * 1.91).sin();
                        let scale = (1.0 - spring * 0.36 + scale_boost) * chorus_scale;
                        let rotation = (seed * 6.5 + 13.0 * spring - passed_drift).to_radians();
                        let alpha = if display.word_reveal {
                            if word_time < active_at { 0.0 } else { arrive * (1.0 - 0.16 * settled) }
                        } else {
                            1.0
                        };
                        let shift = seed * spring * row_font * 0.30;
                        let glow_amount = (glow_base * vocal_boost).clamp(0.0, 1.5);
                        let color = ink.blend(accent.opacity((color_mix * 0.85 * vocal_boost).min(1.0))).opacity(alpha);
                        word_view = word_view
                            .child(div().opacity(0.0).child(word.text.clone()))
                            .child(floating_word(
                                word.text.clone().into(),
                                row_font,
                                color,
                                scale,
                                rotation,
                                shift,
                                glow_amount,
                                0.0,
                                &self.word_cache,
                            )
                                .absolute().inset_0());
                    } else {
                        word_view = word_view.text_color(ink).child(word.text.clone());
                    }
                    band = band.child(word_view);
                }
                rows = rows.child(band);
            }
            for text in [
                line.translation.as_ref().filter(|_| display.translation),
                line.romanization.as_ref().filter(|_| display.romanization),
            ].into_iter().flatten() {
                rows = rows.child(div().text_center().text_size(px(14.0))
                    .text_color(rgb(palette.text_muted)).child(text.clone()));
            }
            if !self.background_text[key].is_empty() {
                rows = rows.child(div().text_center().text_size(px(12.0))
                    .text_color(rgb(palette.text_muted)).child(self.background_text[key].clone()));
            }
            let rows = if leaving {
                rows.into_any_element()
            } else {
                let start = line.start;
                let seek_line = seek.clone();
                seekable_line(
                    div().w_full(), key, rows, start, palette, display.reduced, seek_line,
                )
            };
            let (dx, dy) = match style {
                LyricStyle::Classic => (0.0, (height * 0.06).clamp(8.0, 24.0)),
                LyricStyle::Partita => ((width * 0.045).clamp(10.0, 34.0), 5.0),
                LyricStyle::Tilt => ((width * 0.025).clamp(5.0, 18.0), (height * 0.055).clamp(8.0, 22.0)),
                LyricStyle::Scroll
                | LyricStyle::Cadenza
                | LyricStyle::Still
                | LyricStyle::Editorial
                | LyricStyle::NeonEcho
                | LyricStyle::Claddagh3D
                | LyricStyle::Depth3D
                | LyricStyle::Doom | LyricStyle::Nebbia | LyricStyle::Cut | LyricStyle::Scatter
                | LyricStyle::Inversion | LyricStyle::Mirror | LyricStyle::Strings
                | LyricStyle::Roma | LyricStyle::Monet | LyricStyle::Album | LyricStyle::Mad
                | LyricStyle::Coast | LyricStyle::Orbit | LyricStyle::Journal => unreachable!(),
            };
            let offset = if leaving { -transition } else { 1.0 - transition };
            let breath = if leaving { 0.0 } else { line_breathing(time, display.audio_energy.0) };
                stage = stage.child(div().absolute().size_full().px(px(12.0)).flex().items_center()
                    .left(px(dx * offset)).top(px(dy * offset + breath))
                    .opacity(alpha * tail).child(rows));
            }
            stage.into_any_element()
        }

        /// Folia `Claddagh`-inspired 3D tilted orbital ellipse lyric engine.
        fn render_claddagh_3d(
            &self,
            stage: gpui::Div,
            palette: ControlPalette,
            width: f32,
            height: f32,
            time: f64,
            center: usize,
            display: LyricDisplay,
            seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
        ) -> AnyElement {
            let lines = &self.lyrics.lines;
            let rx = (width * 0.41).clamp(130.0, 420.0);
            // Quantize to 4px steps so live window resizes reuse cached 3D glyph atlas pages.
            let font_px = ((width * 0.064).clamp(21.0, 46.0) / 4.0).round() * 4.0;
            let bass = if display.reduced { 0.0 } else { display.audio_energy.0 };
            let vocal = if display.reduced { 0.0 } else { display.audio_energy.1 };
            let tilt_deg = -11.5 + if display.reduced { 0.0 } else { (time as f32 * 0.42).sin() * 1.6 };
            let ring = claddagh_ring_angle(lines, center, time);

            let first = center.saturating_sub(1);
            let last = (center + 1).min(lines.len().saturating_sub(1));

            let placed_lines: Vec<(usize, Vec<CladdaghGlyphItem>, f64, f64)> = (first..=last)
                .map(|li| {
                    let items = place_claddagh_line(&lines[li], font_px, rx);
                    let end = lines
                        .get(li + 1)
                        .map(|n| (n.start - 0.34).max(lines[li].end))
                        .unwrap_or(lines[li].end + 6.0);
                    let sung = claddagh_sung_offset(&items, time, end);
                    let prog = claddagh_line_progress(&items, time, end);
                    (li, items, sung, prog)
                })
                .collect();

            let (active_sung, active_prog) = placed_lines
                .iter()
                .find(|(li, _, _, _)| *li == center)
                .map(|(_, _, s, p)| (*s, *p))
                .unwrap_or((0.0, 0.0));

            let mut draw_glyphs: Vec<CladdaghDrawGlyph> = Vec::new();
            for (li, items, own_sung, _) in &placed_lines {
                let li = *li;
                let line = &lines[li];
                let line_diff = (ring - li as f64 * std::f64::consts::PI).abs() / std::f64::consts::PI;
                let follow = if li > center {
                    1.0
                } else {
                    line_diff.clamp(0.0, 1.0)
                };
                let back_orbit =
                    std::f64::consts::PI * 0.24 * (1.0 - (1.0 - active_prog).powf(1.35));
                let word_offset = if li < center {
                    *own_sung
                } else {
                    own_sung + (active_sung * 0.28 + back_orbit) * follow
                };
                let upcoming = if li > center {
                    ((time - (line.start - 0.38)) / 0.38).clamp(0.0, 1.0) as f32
                } else {
                    1.0
                };
                for (gi, item) in items.iter().enumerate() {
                    if item.text.trim().is_empty() {
                        continue;
                    }
                    let pose = project_claddagh_glyph(
                        item,
                        gi,
                        li,
                        center,
                        ring,
                        word_offset,
                        rx,
                        tilt_deg,
                        bass,
                        line.is_chorus,
                        upcoming,
                        font_px,
                    );
                    if pose.opacity <= 0.015 || pose.scale <= 0.05 {
                        continue;
                    }
                    let dur = (item.end - item.start).max(0.04);
                    let p = ((time - item.start) / dur).clamp(0.0, 1.0) as f32;
                    let sung = if !display.word_reveal {
                        if li == center { 0.85 } else { 0.0 }
                    } else if time < item.start {
                        0.0
                    } else {
                        ease(f64::from(p))
                    };
                    let flash = if display.word_reveal && p > 0.0 && p < 0.42 {
                        (1.0 - p / 0.42).powi(2) * (0.55 + vocal * 0.35)
                    } else {
                        0.0
                    };
                    draw_glyphs.push(CladdaghDrawGlyph {
                        text: item.text.clone().into(),
                        pose,
                        sung,
                        flash,
                        is_chorus: line.is_chorus,
                    });
                }
            }
            // Painter's algorithm: paint far back-arc glyphs first, crisp front focus last.
            draw_glyphs.sort_by(|a, b| a.pose.depth.total_cmp(&b.pose.depth));

            let ink_base: gpui::Hsla = rgb(palette.text).into();
            let accent_hsla: gpui::Hsla = rgb(palette.accent).into();
            let cache = self.word_cache.clone();

            let ring_canvas = gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    use gpui::{PathBuilder, Radians, TextAlign, TransformationMatrix, point, size};
                    let dpi = window.scale_factor();
                    let cx0 = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                    let cy0 = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.48;
                    let tilt = -tilt_deg.to_radians();
                    let (cos_t, sin_t) = (tilt.cos(), tilt.sin());

                    // 1. Delicate 3D tilted orbital ellipse axis ring (back arc subtle, front arc luminous).
                    let build_arc = |start_a: f32, end_a: f32, steps: usize, stroke_w: f32| {
                        let mut b = PathBuilder::stroke(px(stroke_w));
                        for s in 0..=steps {
                            let a = start_a + (end_a - start_a) * (s as f32 / steps as f32);
                            let raw_x = a.sin() * rx * 1.02;
                            let raw_y = a.cos() * rx * 0.21;
                            let px_x = cx0 + raw_x * cos_t - raw_y * sin_t;
                            let px_y = cy0 + raw_x * sin_t + raw_y * cos_t;
                            let pt = point(px(px_x), px(px_y));
                            if s == 0 {
                                b.move_to(pt);
                            } else {
                                b.line_to(pt);
                            }
                        }
                        b.build().ok()
                    };
                    if let Some(back_arc) =
                        build_arc(std::f32::consts::FRAC_PI_2, std::f32::consts::PI * 1.5, 40, 1.0)
                    {
                        window.paint_path(back_arc, ink_base.opacity(0.08));
                    }
                    let front_arc = build_arc(
                        -std::f32::consts::FRAC_PI_2,
                        std::f32::consts::FRAC_PI_2,
                        40,
                        1.35,
                    );
                    let mut front_arc_drawn = false;

                    // 2. Paint depth-sorted 3D orbital graphemes with 1.5x supersampling,
                    //    horizontal foreshortening, tangent rotation, and optical DOF.
                    let mut style = window.text_style();
                    style.font_weight = FontWeight::BOLD;
                    let raster_px = (font_px * 1.5).min(72.0);
                    let inv_ss = font_px / raster_px;
                    let line_h = px(raster_px * 1.18);
                    let wrap_px = raster_px * 4.0;
                    for g in &draw_glyphs {
                        if !front_arc_drawn && g.pose.depth >= 0.5 {
                            front_arc_drawn = true;
                            if let Some(arc) = front_arc.clone() {
                                window.paint_path(arc, accent_hsla.opacity(0.24 + vocal * 0.14));
                            }
                        }
                        let run = style.to_run(g.text.len());
                        let key = WordShapeKey {
                            text: g.text.clone(),
                            face: run.font.clone(),
                            font_bits: raster_px.to_bits(),
                            width_bits: wrap_px.to_bits(),
                        };
                        let shaped = {
                            let mut c = cache.borrow_mut();
                            if let Some(hit) = c.get(&key) {
                                hit.clone()
                            } else {
                                let s = Arc::new(
                                    window
                                        .text_system()
                                        .shape_text(
                                            g.text.clone(),
                                            px(raster_px),
                                            &[run],
                                            Some(px(wrap_px)),
                                            None,
                                        )
                                        .unwrap_or_default(),
                                );
                                if c.len() >= 512 {
                                    c.clear();
                                }
                                c.insert(key, s.clone());
                                s
                            }
                        };
                        let Some(first_line) = shaped.first() else {
                            continue;
                        };
                        let glyph_sz = first_line.size(line_h);
                        let gx = cx0 + g.pose.x;
                        let gy = cy0 + g.pose.y;
                        let cos_mag = (2.0 * g.pose.depth - 1.0).abs().clamp(0.0, 1.0);
                        let sx = g.pose.scale * (0.30 + 0.70 * cos_mag.powf(0.75)) * inv_ss;
                        let sy = g.pose.scale * inv_ss;
                        let shear = -g.pose.curve_sin * (1.0 - g.pose.depth) * 0.16;
                        let mut mat = TransformationMatrix::unit()
                            .translate(point(px(gx), px(gy)).scale(dpi))
                            .rotate(Radians(g.pose.rotation.to_radians()))
                            .scale(size(sx, sy));
                        if shear.abs() > 1e-3 {
                            mat = mat.compose(TransformationMatrix {
                                rotation_scale: [[1.0, shear], [0.0, 1.0]],
                                translation: [0.0, 0.0],
                            });
                        }
                        mat = mat.translate(
                            point(-glyph_sz.width * 0.5, -glyph_sz.height * 0.5).scale(dpi),
                        );

                        let col = ink_base
                            .blend(accent_hsla.opacity((g.sung * 0.85 + g.flash * 0.5).min(1.0)))
                            .opacity((g.pose.opacity * (0.68 + 0.32 * g.sung)).clamp(0.0, 1.0));

                        window.with_sprite_transform(mat, |window| {
                            // Subtle depth drop shadow on front arc for studio legibility
                            if g.pose.depth > 0.55 {
                                let sh_off = px(raster_px * 0.045);
                                let sh_col = gpui::Hsla {
                                    h: 0.0,
                                    s: 0.0,
                                    l: 0.0,
                                    a: (0.28 * g.pose.depth * g.pose.opacity).clamp(0.0, 0.34),
                                };
                                let _ = first_line.paint_colored(
                                    point(px(0.0), sh_off),
                                    line_h,
                                    TextAlign::Left,
                                    None,
                                    sh_col,
                                    window,
                                    cx,
                                );
                            }
                            // Front attack bloom glow
                            let glow = (g.pose.focus * (0.55 + g.flash + if g.is_chorus { 0.35 } else { 0.0 }))
                                .clamp(0.0, 1.4);
                            if glow > 0.25 && g.sung > 0.05 {
                                let glow_col = accent_hsla.opacity((glow * 0.18 * g.pose.opacity).min(0.36));
                                let r = px(raster_px * 0.055);
                                for (ox, oy) in [(-r, px(0.0)), (r, px(0.0)), (px(0.0), -r), (px(0.0), r)] {
                                    let _ = first_line.paint_colored(
                                        point(ox, oy),
                                        line_h,
                                        TextAlign::Left,
                                        None,
                                        glow_col,
                                        window,
                                        cx,
                                    );
                                }
                            }
                            // Back-arc shallow depth-of-field optical soften
                            if g.pose.depth < 0.46 {
                                let blur_r = px((1.0 - g.pose.depth) * raster_px * 0.05);
                                let soft = col.opacity(0.42);
                                for (ox, oy) in [(-blur_r, px(0.0)), (blur_r, px(0.0))] {
                                    let _ = first_line.paint_colored(
                                        point(ox, oy),
                                        line_h,
                                        TextAlign::Left,
                                        None,
                                        soft,
                                        window,
                                        cx,
                                    );
                                }
                            }
                            let _ = first_line.paint_colored(
                                point(px(0.0), px(0.0)),
                                line_h,
                                TextAlign::Left,
                                None,
                                col,
                                window,
                                cx,
                            );
                        });
                    }
                },
            )
            .absolute()
            .inset_0();

            let active_line = &lines[center];
            let sub_stack = div()
                .absolute()
                .left(px(24.0))
                .right(px(24.0))
                .bottom(px((height * 0.14).clamp(18.0, 72.0)))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .when_some(
                    active_line.translation.as_ref().filter(|_| display.translation),
                    |col, tr| {
                        col.child(
                            div()
                                .text_center()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.text_muted))
                                .child(tr.clone()),
                        )
                    },
                )
                .when_some(
                    active_line.romanization.as_ref().filter(|_| display.romanization),
                    |col, rom| {
                        col.child(
                            div()
                                .text_center()
                                .text_size(px(12.0))
                                .text_color(gpui::Hsla::from(rgb(palette.text_muted)).opacity(0.76))
                                .child(rom.clone()),
                        )
                    },
                );

            let next_start = lines.get(center + 1).map(|l| l.start);
            stage
                .child(ring_canvas)
                .child(sub_stack)
                .when_some(next_start, |s, ns| {
                    let seek_next = seek.clone();
                    s.child(
                        div()
                            .id("claddagh-next-hit")
                            .absolute()
                            .inset_0()
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                seek_next(ns, window, cx);
                            }),
                    )
                })
                .into_any_element()
        }

        /// Folia `Lumière`-inspired 3D Z-axis perspective stage with depth-of-field
        /// corridor and drifting 3D sheared echo fragments.
        fn render_depth_3d(
            &self,
            stage: gpui::Div,
            palette: ControlPalette,
            width: f32,
            height: f32,
            time: f64,
            center: usize,
            display: LyricDisplay,
            seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
        ) -> AnyElement {
            let lines = &self.lyrics.lines;
            let cam_line = if display.reduced {
                center as f32
            } else {
                line_scroll(lines, center, time)
            };
            let bass = if display.reduced { 0.0 } else { display.audio_energy.0 };
            let vocal = if display.reduced { 0.0 } else { display.audio_energy.1 };
            let base_font = ((width * 0.068).clamp(22.0, 48.0) / 4.0).round() * 4.0;
            let ink_base: gpui::Hsla = rgb(palette.text).into();
            let accent_hsla: gpui::Hsla = rgb(palette.accent).into();
            let muted_hsla: gpui::Hsla = rgb(palette.text_muted).into();

            // 1. Collect drifting 3D background echo fragments from recently sung words (Lumière-inspired).
            let mut echoes: Vec<DepthEchoFragment> = Vec::new();
            let echo_first = center.saturating_sub(2);
            for li in echo_first..=center {
                for (wi, (ws, _we, wtxt)) in lines[li].words.iter().enumerate() {
                    let age = (time - *ws) as f32;
                    if age < 0.0 || age > 4.6 || wtxt.trim().is_empty() {
                        continue;
                    }
                    let seed = (li as f32 * 13.37 + wi as f32 * 5.71).sin();
                    let seed2 = (li as f32 * 7.19 + wi as f32 * 11.43).cos();
                    let life_t = age / 4.6;
                    let fade = ease(f64::from((age / 0.55).min(1.0)))
                        * (1.0 - ease(f64::from(((age - 2.2) / 2.4).clamp(0.0, 1.0))));
                    let alpha = (fade * (0.11 + vocal * 0.06)).clamp(0.0, 0.18);
                    if alpha <= 0.004 {
                        continue;
                    }
                    echoes.push(DepthEchoFragment {
                        text: wtxt.clone().into(),
                        nx: 0.5 + seed * (0.18 + life_t * 0.34),
                        ny: 0.46 + seed2 * (0.12 + life_t * 0.28) - life_t * 0.08,
                        scale: 1.35 + life_t * 0.85 + bass * 0.08,
                        rotation: (seed * 16.0 + life_t * seed2 * 12.0).to_radians(),
                        shear: seed2 * 0.18,
                        alpha,
                    });
                }
            }

            // 2. Collect visible 3D corridor lines sorted far-to-near (largest z first).
            let first = center.saturating_sub(2);
            let last = (center + 3).min(lines.len().saturating_sub(1));
            let mut planes: Vec<DepthLinePlane> = Vec::new();
            let sway_rad = if display.reduced { 0.0 } else { (time as f32 * 0.55).sin() * 0.032 };
            let sway_x = if display.reduced { 0.0 } else { (time as f32 * 0.42).cos() * 14.0 };
            for li in first..=last {
                let delta = li as f32 - cam_line;
                let proj = project_depth_plane(delta);
                if proj.opacity <= 0.015 {
                    continue;
                }
                let line = &lines[li];
                let progress = if !display.word_reveal {
                    if li <= center { 1.0 } else { 0.0 }
                } else if time < line.start {
                    0.0
                } else {
                    ((time - line.start) / (line.end - line.start).max(0.15)).clamp(0.0, 1.0) as f32
                };
                planes.push(DepthLinePlane {
                    index: li,
                    text: line.text.clone().into(),
                    translation: line
                        .translation
                        .as_ref()
                        .filter(|_| display.translation && li == center)
                        .cloned()
                        .map(Into::into),
                    proj,
                    progress,
                    is_chorus: line.is_chorus,
                });
            }
            planes.sort_by(|a, b| b.proj.z.total_cmp(&a.proj.z));

            let cache = self.word_cache.clone();
            let depth_canvas = gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    use gpui::{Radians, TextAlign, TransformationMatrix, point, size};
                    let dpi = window.scale_factor();
                    let bx = f32::from(bounds.origin.x);
                    let by = f32::from(bounds.origin.y);
                    let bw = f32::from(bounds.size.width).max(1.0);
                    let bh = f32::from(bounds.size.height).max(1.0);
                    let cx0 = bx + bw * 0.5;
                    let cy0 = by + bh * 0.47;

                    // Subtle focal-plane optical reticle ticks on left & right stage margins.
                    let tick_w = 18.0 + vocal * 10.0;
                    let tick_col = accent_hsla.opacity(0.28 + vocal * 0.20);
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(point(px(bx + 18.0), px(cy0 - 0.6)), size(px(tick_w), px(1.2))),
                        tick_col,
                    ));
                    window.paint_quad(gpui::fill(
                        gpui::Bounds::new(point(px(bx + bw - 18.0 - tick_w), px(cy0 - 0.6)), size(px(tick_w), px(1.2))),
                        tick_col,
                    ));

                    let mut style = window.text_style();
                    style.font_weight = FontWeight::BOLD;
                    let wrap_w = (bw * 0.84).max(200.0);

                    // Paint 1.5x-supersampled drifting 3D echo fragments behind the corridor.
                    let echo_font = base_font * 0.90;
                    let echo_raster = (echo_font * 1.5).min(68.0);
                    let echo_inv_ss = echo_font / echo_raster;
                    let echo_wrap = wrap_w / echo_inv_ss;
                    let echo_lh = px(echo_raster * 1.15);
                    for e in &echoes {
                        let run = style.to_run(e.text.len());
                        let key = WordShapeKey {
                            text: e.text.clone(),
                            face: run.font.clone(),
                            font_bits: echo_raster.to_bits(),
                            width_bits: echo_wrap.to_bits(),
                        };
                        let shaped = {
                            let mut c = cache.borrow_mut();
                            if let Some(hit) = c.get(&key) {
                                hit.clone()
                            } else {
                                let s = Arc::new(
                                    window
                                        .text_system()
                                        .shape_text(
                                            e.text.clone(),
                                            px(echo_raster),
                                            &[run],
                                            Some(px(echo_wrap)),
                                            None,
                                        )
                                        .unwrap_or_default(),
                                );
                                if c.len() >= 512 { c.clear(); }
                                c.insert(key, s.clone());
                                s
                            }
                        };
                        let Some(first_line) = shaped.first() else { continue; };
                        let sz = first_line.size(echo_lh);
                        let ex = bx + bw * e.nx;
                        let ey = by + bh * e.ny;
                        let es = e.scale * echo_inv_ss;
                        let mat = TransformationMatrix::unit()
                            .translate(point(px(ex), px(ey)).scale(dpi))
                            .rotate(Radians(e.rotation))
                            .scale(size(es, es))
                            .compose(TransformationMatrix {
                                rotation_scale: [[1.0, e.shear], [0.0, 1.0]],
                                translation: [0.0, 0.0],
                            })
                            .translate(point(-sz.width * 0.5, -sz.height * 0.5).scale(dpi));
                        let col = accent_hsla.blend(ink_base.opacity(0.35)).opacity(e.alpha);
                        window.with_sprite_transform(mat, |window| {
                            let _ = first_line.paint_colored(
                                point(px(0.0), px(0.0)),
                                echo_lh,
                                TextAlign::Left,
                                None,
                                col,
                                window,
                                cx,
                            );
                        });
                    }

                    // Paint 1.5x-supersampled Z-corridor lyric planes far -> near.
                    let raster_font = (base_font * 1.5).min(72.0);
                    let inv_ss = base_font / raster_font;
                    let raster_wrap = wrap_w / inv_ss;
                    let lh = px(raster_font * 1.22);
                    for plane in &planes {
                        let run = style.to_run(plane.text.len());
                        let key = WordShapeKey {
                            text: plane.text.clone(),
                            face: run.font.clone(),
                            font_bits: raster_font.to_bits(),
                            width_bits: raster_wrap.to_bits(),
                        };
                        let shaped = {
                            let mut c = cache.borrow_mut();
                            if let Some(hit) = c.get(&key) {
                                hit.clone()
                            } else {
                                let s = Arc::new(
                                    window
                                        .text_system()
                                        .shape_text(
                                            plane.text.clone(),
                                            px(raster_font),
                                            &[run],
                                            Some(px(raster_wrap)),
                                            None,
                                        )
                                        .unwrap_or_default(),
                                );
                                if c.len() >= 512 { c.clear(); }
                                c.insert(key, s.clone());
                                s
                            }
                        };
                        let total_h: f32 = shaped
                            .iter()
                            .map(|l| f32::from(l.size(lh).height))
                            .sum();
                        let max_w: f32 = shaped
                            .iter()
                            .map(|l| f32::from(l.size(lh).width))
                            .fold(0.0_f32, f32::max);
                        let chorus_boost = if plane.is_chorus && plane.proj.focus > 0.4 {
                            1.0 + 0.06 * plane.proj.focus + bass * 0.035
                        } else {
                            1.0
                        };
                        let px_x = cx0 + sway_x * (1.0 - plane.proj.focus) * plane.proj.persp;
                        let px_y = cy0 + plane.proj.y_norm * bh;
                        let sx = plane.proj.persp * chorus_boost * inv_ss;
                        let sy = plane.proj.persp * plane.proj.pitch_squash * chorus_boost * inv_ss;
                        let shear = plane.proj.shear + sway_rad * (1.0 - plane.proj.focus);
                        let rot = sway_rad * 0.65 * plane.proj.z.clamp(-1.0, 1.5);
                        let mat = TransformationMatrix::unit()
                            .translate(point(px(px_x), px(px_y)).scale(dpi))
                            .rotate(Radians(rot))
                            .scale(size(sx, sy))
                            .compose(TransformationMatrix {
                                rotation_scale: [[1.0, shear], [0.0, 1.0]],
                                translation: [0.0, 0.0],
                            })
                            .translate(point(px(-max_w * 0.5), px(-total_h * 0.5)).scale(dpi));

                        let lit_mix = (plane.proj.focus * (0.28 + 0.62 * plane.progress + vocal * 0.25))
                            .clamp(0.0, 0.92);
                        let col = ink_base
                            .blend(accent_hsla.opacity(lit_mix))
                            .opacity(plane.proj.opacity);

                        window.with_sprite_transform(mat, |window| {
                            // Optical depth-of-field blur halo for non-focal planes
                            if plane.proj.blur > 0.3 {
                                let r = px(plane.proj.blur * 1.15 / inv_ss);
                                let halo = col.opacity(0.34);
                                for (ox, oy) in [(-r, px(0.0)), (r, px(0.0)), (px(0.0), -r), (px(0.0), r)] {
                                    let mut y = oy;
                                    for l in shaped.iter() {
                                        let lw = f32::from(l.size(lh).width);
                                        let _ = l.paint_colored(
                                            point(px((max_w - lw) * 0.5) + ox, y),
                                            lh,
                                            TextAlign::Left,
                                            None,
                                            halo,
                                            window,
                                            cx,
                                        );
                                        y += l.size(lh).height;
                                    }
                                }
                            } else if plane.proj.focus > 0.55 {
                                // Subtle shadow + luminous cinema aura on active focal plane
                                let sh_y = px(raster_font * 0.045);
                                let sh_col = gpui::Hsla {
                                    h: 0.0,
                                    s: 0.0,
                                    l: 0.0,
                                    a: (0.30 * plane.proj.focus).clamp(0.0, 0.34),
                                };
                                let mut y = sh_y;
                                for l in shaped.iter() {
                                    let lw = f32::from(l.size(lh).width);
                                    let _ = l.paint_colored(
                                        point(px((max_w - lw) * 0.5), y),
                                        lh,
                                        TextAlign::Left,
                                        None,
                                        sh_col,
                                        window,
                                        cx,
                                    );
                                    y += l.size(lh).height;
                                }
                                let r = px(raster_font * 0.04);
                                let glow = accent_hsla.opacity((0.16 + vocal * 0.14) * plane.proj.focus);
                                for (ox, oy) in [(-r, px(0.0)), (r, px(0.0)), (px(0.0), -r), (px(0.0), r)] {
                                    let mut y = oy;
                                    for l in shaped.iter() {
                                        let lw = f32::from(l.size(lh).width);
                                        let _ = l.paint_colored(
                                            point(px((max_w - lw) * 0.5) + ox, y),
                                            lh,
                                            TextAlign::Left,
                                            None,
                                            glow,
                                            window,
                                            cx,
                                        );
                                        y += l.size(lh).height;
                                    }
                                }
                            }
                            let mut y = px(0.0);
                            for l in shaped.iter() {
                                let lw = f32::from(l.size(lh).width);
                                let _ = l.paint_colored(
                                    point(px((max_w - lw) * 0.5), y),
                                    lh,
                                    TextAlign::Left,
                                    None,
                                    col,
                                    window,
                                    cx,
                                );
                                y += l.size(lh).height;
                            }
                        });

                        if let Some(tr) = &plane.translation {
                            let tr_font = 14.5_f32;
                            let tr_lh = px(tr_font * 1.25);
                            let mut tr_style = window.text_style();
                            tr_style.font_weight = FontWeight::MEDIUM;
                            let tr_run = tr_style.to_run(tr.len());
                            let tr_key = WordShapeKey {
                                text: tr.clone(),
                                face: tr_run.font.clone(),
                                font_bits: tr_font.to_bits(),
                                width_bits: wrap_w.to_bits(),
                            };
                            let tr_shaped = {
                                let mut c = cache.borrow_mut();
                                if let Some(hit) = c.get(&tr_key) {
                                    hit.clone()
                                } else {
                                    let s = Arc::new(
                                        window
                                            .text_system()
                                            .shape_text(
                                                tr.clone(),
                                                px(tr_font),
                                                &[tr_run],
                                                Some(px(wrap_w)),
                                                None,
                                            )
                                            .unwrap_or_default(),
                                    );
                                    if c.len() >= 512 {
                                        c.clear();
                                    }
                                    c.insert(tr_key, s.clone());
                                    s
                                }
                            };
                            let tr_y = px_y + total_h * sy * 0.5 + 14.0;
                            let mut cur_y = px(tr_y);
                            let tr_col = muted_hsla.opacity(plane.proj.opacity * 0.92);
                            for l in tr_shaped.iter() {
                                let lw = f32::from(l.size(tr_lh).width);
                                let _ = l.paint_colored(
                                    point(px(cx0 - lw * 0.5), cur_y),
                                    tr_lh,
                                    TextAlign::Center,
                                    None,
                                    tr_col,
                                    window,
                                    cx,
                                );
                                cur_y += l.size(tr_lh).height;
                            }
                        }
                    }
                },
            )
            .absolute()
            .inset_0();

            // Invisible click bands for quick prev/next line seeking inside 3D corridor.
            let prev_start = center.checked_sub(1).and_then(|i| lines.get(i)).map(|l| l.start);
            let next_start = lines.get(center + 1).map(|l| l.start);
            stage
                .child(depth_canvas)
                .when_some(prev_start, |s, ps| {
                    let seek_prev = seek.clone();
                    s.child(
                        div()
                            .id("depth3d-prev-hit")
                            .absolute()
                            .left_0()
                            .right_0()
                            .top_0()
                            .h(px((height * 0.28).max(40.0)))
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                seek_prev(ps, window, cx);
                            }),
                    )
                })
                .when_some(next_start, |s, ns| {
                    let seek_next = seek.clone();
                    s.child(
                        div()
                            .id("depth3d-next-hit")
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(px((height * 0.28).max(40.0)))
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                seek_next(ns, window, cx);
                            }),
                    )
                })
                .into_any_element()
        }
    }

    /* ─────────── 3D projection helpers (Folia Claddagh + Depth3D) ─────────── */

    #[derive(Clone, Debug)]
    struct CladdaghGlyphItem {
        text: String,
        start: f64,
        end: f64,
        nominal: f64,
        arc_scale: f64,
    }

    #[derive(Clone, Copy, Debug)]
    struct CladdaghPose {
        x: f32,
        y: f32,
        depth: f32,
        opacity: f32,
        scale: f32,
        rotation: f32,
        focus: f32,
        curve_sin: f32,
    }

    struct CladdaghDrawGlyph {
        text: gpui::SharedString,
        pose: CladdaghPose,
        sung: f32,
        flash: f32,
        is_chorus: bool,
    }

    fn claddagh_spring(start: f64, target: f64, dt: f64) -> f64 {
        if dt <= 0.0 || !dt.is_finite() {
            return start;
        }
        const K: f64 = 55.0 / 0.9;
        const C: f64 = 14.0 / 0.9;
        let x0 = start - target;
        let disc = C * C - 4.0 * K;
        if disc < 0.0 {
            let alpha = C * 0.5;
            let omega = (-disc).sqrt() * 0.5;
            let decay = (-alpha * dt).exp();
            target + decay * (x0 * (omega * dt).cos() + (alpha * x0 / omega) * (omega * dt).sin())
        } else {
            let root = disc.sqrt();
            let r1 = (-C + root) * 0.5;
            let r2 = (-C - root) * 0.5;
            let c1 = (-r2 * x0) / (r1 - r2).max(1e-6);
            let c2 = x0 - c1;
            target + c1 * (r1 * dt).exp() + c2 * (r2 * dt).exp()
        }
    }

    fn claddagh_ring_angle(lines: &[LoadedLine], center: usize, time: f64) -> f64 {
        let start_fold = center.saturating_sub(8).max(1);
        let mut angle = (start_fold - 1) as f64 * std::f64::consts::PI;
        for idx in start_fold..=center {
            let target = idx as f64 * std::f64::consts::PI;
            let boundary = lines[idx].start;
            if lines[idx - 1].start >= boundary {
                angle = target;
                continue;
            }
            let until = if idx == center {
                time
            } else {
                lines[idx + 1].start
            };
            angle = claddagh_spring(angle, target, (until - boundary).max(0.0));
        }
        angle
    }

    fn place_claddagh_line(line: &LoadedLine, font_px: f32, rx: f32) -> Vec<CladdaghGlyphItem> {
        const MAX_ARC: f64 = 2.35;
        let timed = folia_core::Line {
            text: line.text.clone(),
            start: line.start,
            end: line.end,
            words: line
                .words
                .iter()
                .map(|(s, e, t)| folia_core::Word {
                    start: *s,
                    end: *e,
                    text: t.clone(),
                })
                .collect(),
            ..Default::default()
        };
        let ranges = folia_lyrics::graphemes(&timed.text);
        let timings = folia_lyrics::grapheme_timeline(&timed);
        if ranges.is_empty() {
            return Vec::new();
        }
        let mut offsets = Vec::with_capacity(ranges.len() + 1);
        offsets.push(0.0_f64);
        for range in &ranges {
            let g = &timed.text[range.clone()];
            let adv = if g.chars().all(char::is_whitespace) {
                f64::from(font_px) * 0.36
            } else if g.is_ascii() {
                f64::from(font_px) * 0.64
            } else {
                f64::from(font_px) * 1.04
            };
            let prev = *offsets.last().unwrap_or(&0.0);
            offsets.push(prev + adv + f64::from(font_px) * 0.14);
        }
        let safe_r = f64::from(rx).max(f64::from(font_px) * 2.2);
        let total = *offsets.last().unwrap_or(&0.0);
        let span = total / safe_r;
        let arc_scale = if span > MAX_ARC { MAX_ARC / span } else { 1.0 };
        ranges
            .into_iter()
            .zip(timings)
            .enumerate()
            .map(|(i, (range, timing))| {
                let mid = (offsets[i] + offsets[i + 1]) * 0.5;
                let nominal = (mid / safe_r - span * 0.5) * arc_scale;
                CladdaghGlyphItem {
                    text: timed.text[range].to_string(),
                    start: timing.start,
                    end: timing.end,
                    nominal,
                    arc_scale,
                }
            })
            .collect()
    }

    fn claddagh_sung_offset(items: &[CladdaghGlyphItem], time: f64, render_end: f64) -> f64 {
        if items.is_empty() {
            return 0.0;
        }
        if time <= items[0].start {
            return items[0].nominal;
        }
        for (i, item) in items.iter().enumerate() {
            let next_start = items.get(i + 1).map_or(render_end, |n| n.start);
            let seg_end = item.end.max(next_start).max(item.start + 0.02);
            if time <= seg_end {
                let frac = ((time - item.start) / (seg_end - item.start)).clamp(0.0, 1.0);
                let next_nom = items.get(i + 1).map_or(item.nominal, |n| n.nominal);
                return item.nominal + (next_nom - item.nominal) * frac;
            }
        }
        items.last().map_or(0.0, |i| i.nominal)
    }

    fn claddagh_line_progress(items: &[CladdaghGlyphItem], time: f64, render_end: f64) -> f64 {
        let Some(first) = items.first() else {
            return 0.0;
        };
        let end = render_end.max(first.start + 0.05);
        ((time - first.start) / (end - first.start)).clamp(0.0, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn project_claddagh_glyph(
        item: &CladdaghGlyphItem,
        index: usize,
        line_index: usize,
        center: usize,
        ring: f64,
        word_offset: f64,
        rx: f32,
        tilt_deg: f32,
        power: f32,
        chorus: bool,
        upcoming: f32,
        font_px: f32,
    ) -> CladdaghPose {
        let line_diff = (ring - line_index as f64 * std::f64::consts::PI).abs() / std::f64::consts::PI;
        let theta = line_index as f64 * std::f64::consts::PI + item.nominal;
        let curve = theta - ring - word_offset;
        let local_cos = curve.cos();
        let local_sin = curve.sin();
        let depth = (local_cos + 1.0) * 0.5;
        let spacing = 0.36 + 0.64 * depth.powf(1.2);
        let raw_x = local_sin * f64::from(rx) * spacing;
        let mut raw_y = local_cos * f64::from(rx) * 0.21;
        if chorus {
            let stagger = f64::from(font_px) * (0.055 + f64::from(power) * 0.11);
            raw_y += if index % 2 == 0 { stagger } else { -stagger };
        }
        let tilt = -f64::from(tilt_deg).to_radians();
        let (cos_t, sin_t) = (tilt.cos(), tilt.sin());
        let x = raw_x * cos_t - raw_y * sin_t;
        let y = raw_x * sin_t + raw_y * cos_t;

        let tx = local_cos * f64::from(rx);
        let ty = -local_sin * f64::from(rx) * 0.21;
        let rot_tx = tx * cos_t - ty * sin_t;
        let rot_ty = tx * sin_t + ty * cos_t;
        let mut tangent = rot_ty.atan2(rot_tx).to_degrees();
        while tangent > 90.0 { tangent -= 180.0; }
        while tangent < -90.0 { tangent += 180.0; }

        let wrapped_curve = (curve + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let active = (1.0 - line_diff).max(0.0);
        let dist = (wrapped_curve.abs() / 0.56).min(1.0);
        let focus = active * (1.0 - dist).powf(1.8);
        let back_attenuation = if depth < 0.48 { 0.28 + 0.72 * (depth / 0.48).powf(1.6) } else { 1.0 };
        let dist_op = (0.58 + 0.42 * depth.powf(1.6)) * back_attenuation;
        let mut opacity = (0.24 + 0.76 * depth.powf(1.5) * (0.35 + 0.65 * focus)) * dist_op;
        opacity *= (1.42 - line_diff).clamp(0.0, 1.0);
        if line_index < center {
            opacity *= (1.0 - line_diff).max(0.0);
        }
        if line_index > center {
            opacity *= 0.18 + 0.82 * f64::from(upcoming);
        }
        let scale = (0.26 + 0.96 * depth.powf(1.5)) * (1.0 + 0.28 * focus) * item.arc_scale;
        let rotation = (tangent * (0.4 + 0.6 * depth)).clamp(-38.0, 38.0);
        CladdaghPose {
            x: x as f32,
            y: y as f32,
            depth: depth as f32,
            opacity: opacity.clamp(0.0, 1.0) as f32,
            scale: scale as f32,
            rotation: rotation as f32,
            focus: focus as f32,
            curve_sin: local_sin as f32,
        }
    }

    #[derive(Clone, Copy, Debug)]
    struct DepthPlaneProj {
        z: f32,
        persp: f32,
        y_norm: f32,
        pitch_squash: f32,
        shear: f32,
        opacity: f32,
        focus: f32,
        blur: f32,
    }

    struct DepthLinePlane {
        index: usize,
        text: gpui::SharedString,
        translation: Option<gpui::SharedString>,
        proj: DepthPlaneProj,
        progress: f32,
        is_chorus: bool,
    }

    struct DepthEchoFragment {
        text: gpui::SharedString,
        nx: f32,
        ny: f32,
        scale: f32,
        rotation: f32,
        shear: f32,
        alpha: f32,
    }

    fn project_depth_plane(delta: f32) -> DepthPlaneProj {
        const FOCAL: f32 = 2.55;
        let z = if delta >= 0.0 {
            delta * 0.96
        } else {
            delta * 0.72
        };
        let persp = (FOCAL / (FOCAL + z).max(0.55)).clamp(0.32, 1.46);
        let focus = (1.0 - delta.abs().min(1.0)).powi(2);
        let y_norm = delta * 0.22 * persp;
        let pitch_squash = (1.0 - delta.abs().min(2.2) * 0.13).clamp(0.62, 1.0);
        let shear = -delta * 0.038;
        let opacity = if delta < 0.0 {
            (1.0 - (-delta / 1.45).powf(1.5)).clamp(0.0, 1.0) * 0.78 + focus * 0.22
        } else {
            (1.0 / (1.0 + z * z * 0.65)).clamp(0.0, 1.0)
        };
        let blur = (delta.abs() - 0.18).max(0.0) * 2.1;
        DepthPlaneProj {
            z,
            persp,
            y_norm,
            pitch_squash,
            shear,
            opacity: opacity.clamp(0.0, 1.0),
            focus,
            blur,
        }
    }

fn semantic_rows(units: &[(Range<usize>, f32)], limit: f32) -> Vec<Range<usize>> {
    let mut rows: Vec<Range<usize>> = Vec::new();
    let mut weight = 0.0;
    for (unit, width) in units {
        if let Some(row) = rows.last_mut().filter(|_| weight + width <= limit) {
            row.end = unit.end;
            weight += width;
        } else {
            rows.push(unit.clone());
            weight = *width;
        }
    }
    rows
}

fn floating_word(
    text: gpui::SharedString,
    font: f32,
    ink: gpui::Hsla,
    scale: f32,
    angle: f32,
    shift: f32,
    glow: f32,
    shear_x: f32,
    cache: &WordShapeCache,
) -> gpui::Canvas<ShapedWord> {
    let cache = cache.clone();
    gpui::canvas(
        move |bounds, window, _| {
            let mut style = window.text_style();
            style.font_weight = FontWeight::SEMIBOLD;
            let width = bounds.size.width;
            let run = style.to_run(text.len());
            let key = WordShapeKey {
                text: text.clone(),
                face: run.font.clone(),
                font_bits: font.to_bits(),
                width_bits: f32::from(width).to_bits(),
            };
            let mut cache = cache.borrow_mut();
            if let Some(hit) = cache.get(&key) {
                return hit.clone();
            }
            let shaped = Arc::new(
                window.text_system()
                    .shape_text(text.clone(), px(font), &[run], Some(width), None)
                    .unwrap_or_default(),
            );
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(key, shaped.clone());
            shaped
        },
        move |bounds, lines, window, cx| {
            use gpui::{Radians, TextAlign, TransformationMatrix, point, size};
            let dpi = window.scale_factor();
            let center = bounds.center();
            let mut transform = TransformationMatrix::unit()
                .translate(point(center.x + px(shift), center.y).scale(dpi))
                .rotate(Radians(angle))
                .scale(size(scale, scale));
            if shear_x.abs() > 1e-4 {
                transform = transform.compose(TransformationMatrix {
                    rotation_scale: [[1.0, shear_x], [0.0, 1.0]],
                    translation: [0.0, 0.0],
                });
            }
            transform = transform.translate(point(-center.x, -center.y).scale(dpi));
            let line_height = px(font * 1.16);
            window.with_sprite_transform(transform, |window| {
                if glow > 0.1 {
                    let glow_ink = ink.opacity((glow * 0.16).min(0.45));
                    let r = px(font * 0.05);
                    let d = r * 0.72;
                    for (x, y) in [
                        (-r, px(0.0)), (r, px(0.0)), (px(0.0), -r), (px(0.0), r),
                        (-d, -d), (d, -d), (-d, d), (d, d),
                    ] {
                        let mut origin = bounds.origin + point(x, y);
                        for line in lines.iter() {
                            let _ = line.paint_colored(origin, line_height, TextAlign::Left, None, glow_ink, window, cx);
                            origin.y += line.size(line_height).height;
                        }
                    }
                }
                let mut origin = bounds.origin;
                for line in lines.iter() {
                    let _ = line.paint_colored(origin, line_height, TextAlign::Left, None, ink, window, cx);
                    origin.y += line.size(line_height).height;
                }
            });
        },
    )
}

// Unit-mass spring used by Folia's GlowWord entrance (stiffness 200, damping 20).
fn spring_offset(elapsed: f32) -> f32 {
    let phase = elapsed * 10.0;
    (-phase).exp() * (phase.cos() + phase.sin())
}

fn ease(value: f64) -> f32 {
    let value = value.clamp(0.0, 1.0) as f32;
    value * value * (3.0 - 2.0 * value)
}

/// Maximum half-width and half-height of a scaled and rotated word box across
/// its active peak and passed-drift angles (matching Folia's `glow::word_reach`).
fn word_reach(width: f32, font_size: f32, peak_scale: f32, rest_deg: f32, passed_deg: f32) -> [f32; 2] {
    let bounds = |scale: f32, deg: f32| {
        let rad = deg.to_radians();
        let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
        [
            scale * (width * cos + font_size * sin) * 0.5,
            scale * (font_size * cos + width * sin) * 0.5,
        ]
    };
    let mut reach = bounds(peak_scale, rest_deg);
    for step in 0..=4 {
        let passed = bounds(1.0, rest_deg + passed_deg * (step as f32 / 4.0));
        reach[0] = reach[0].max(passed[0]);
        reach[1] = reach[1].max(passed[1]);
    }
    reach
}

/// Extra horizontal padding between two adjacent words so scaled/rotated glyphs never collide.
fn word_pair_extra_gap(w0: f32, w1: f32, font_size: f32, peak_scale: f32, max_deg: f32) -> f32 {
    let r0 = word_reach(w0, font_size, peak_scale, max_deg, 5.0);
    let r1 = word_reach(w1, font_size, peak_scale, -max_deg, -5.0);
    ((r0[0] - w0 * 0.5) + (r1[0] - w1 * 0.5))
        .max(0.0)
        .min(font_size * 0.55)
}

fn reveal_glow(reveal: folia_lyrics::Reveal, elapsed: f64, duration: f64) -> f32 {
    if elapsed <= 0.0 || duration <= 0.0 {
        return 0.0;
    }
    match reveal {
        folia_lyrics::Reveal::Instant => {
            let span = duration.min(0.12).max(0.03);
            let t = (elapsed / span).clamp(0.0, 1.0) as f32;
            if t < 0.35 {
                ease((t / 0.35) as f64)
            } else {
                1.0 - ease(((t - 0.35) / 0.65) as f64)
            }
        }
        folia_lyrics::Reveal::Fast => {
            let span = duration.clamp(0.12, 0.20);
            let t = (elapsed / span).clamp(0.0, 1.0) as f32;
            if t < 0.40 {
                ease((t / 0.40) as f64)
            } else {
                1.0 - ease(((t - 0.40) / 0.60) as f64)
            }
        }
        folia_lyrics::Reveal::Normal => {
            let rise = (duration * 0.90).max(0.08);
            ease((elapsed / rise).clamp(0.0, 1.0))
        }
    }
}

fn line_breathing(time: f64, bass_energy: f32) -> f32 {
    ((time as f32 * 1.15).sin() * 2.6 + (time as f32 * 0.52).cos() * 1.4)
        * (1.0 + bass_energy.clamp(0.0, 1.0) * 0.35)
}

fn lyric_edge_opacity(top: f32, main_height: f32, height: f32, font: f32) -> f32 {
    // Use the visible text bounds. Optional subtitle space must not leave
    // the bottom half of an already clipped line hanging under the toolbar.
    let margin = top.min(height - top - main_height);
    ((margin + font * 0.12) / (font * 0.56)).clamp(0., 1.)
}

/// Monotone cubic interpolation in screen space. The harmonic tangent at
/// a row boundary is shared by both sides, including wrapped translations.
fn scroll_distance(rows: &[(f32,f32,usize)], index: usize, gap: f32, t: f32) -> f32 {
    let Some(row) = rows.get(index) else { return 0. };
    let h = row.1 + gap;
    let tangent = |other: Option<&(f32,f32,usize)>| {
        let adjacent = other.map_or(h, |r| r.1 + gap);
        2. * h * adjacent / (h + adjacent).max(1.)
    };
    let start = tangent(index.checked_sub(1).and_then(|i|rows.get(i)));
    let end = tangent(rows.get(index+1));
    let t = t.clamp(0.,1.);
    h * t * t * (3. - 2.*t) + t * (1.-t) * ((1.-t)*start - t*end)
}

fn scroll_depth(distance: f32) -> (f32, f32) {
    let focus_mix = 1.0 - ease((distance.min(1.0)) as f64);
    // The next line remains readable before it takes focus. Avoid an
    // abrupt brightness change while the previous row leaves the centre.
    let opacity = 0.12 + 0.34 * (1. - ease((distance - 1.).clamp(0.,1.) as f64)) + 0.54 * focus_mix;
    (opacity, focus_mix)
}

fn line_scroll(lines: &[LoadedLine], index: usize, time: f64) -> f32 {
    let Some(current) = lines.get(index) else {
        return 0.0;
    };
    let start = current.start;
    let Some(previous) = lines[..index].iter().rposition(|line| line.start < start) else {
        return index as f32;
    };
    let duration = lines
        .get(index + 1)
        .map_or(0.32, |next| (next.start - start).clamp(f64::EPSILON, 0.32));
    let t = ((time - start) / duration).clamp(0.0, 1.0) as f32;
    previous as f32 + (index - previous) as f32 * t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, Debug)]
struct CadenzaItem {
    word_idx: usize,
    x: f32,
    y: f32,
    scale: f32,
    half_w: f32,
    half_h: f32,
    is_hero: bool,
}

fn cadenza_layout(words: &[folia_core::Word], width: f32, height: f32, font: f32) -> Vec<CadenzaItem> {
    if words.is_empty() {
        return Vec::new();
    }
    let hero_idx = words
        .iter()
        .enumerate()
        .max_by_key(|(idx, w)| {
            let clean: usize = w
                .text
                .trim()
                .chars()
                .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
                .count();
            (clean, usize::MAX - idx)
        })
        .map(|(idx, _)| idx)
        .unwrap_or(0);

    let est_size = |text: &str, scale: f32| -> (f32, f32) {
        let f = font * scale;
        let units: f32 = text
            .chars()
            .map(|c| if c.is_ascii() { 0.60 } else { 1.02 })
            .sum();
        let w = (units.max(0.8) * f).min(width * 0.78);
        (w * 0.5, f * 0.62)
    };

    let mut placed: Vec<CadenzaItem> = Vec::with_capacity(words.len());
    let hero_word = &words[hero_idx];
    let hero_len = hero_word.text.trim().chars().count().max(1) as f32;
    let hero_scale = if hero_len <= 4.0 { 1.68 } else { 1.44 };
    let (hero_hw, hero_hh) = est_size(&hero_word.text, hero_scale);
    placed.push(CadenzaItem {
        word_idx: hero_idx,
        x: 0.0,
        y: 0.0,
        scale: hero_scale,
        half_w: hero_hw,
        half_h: hero_hh,
        is_hero: true,
    });

    let max_x = (width * 0.44).max(40.0);
    let max_y = (height * 0.34).max(36.0);
    let aspect_y = (height / width.max(1.0)).clamp(0.45, 0.85);
    let pad = (font * 0.30).max(8.0);
    let mut ring_idx = 0usize;
    for (idx, word) in words.iter().enumerate() {
        if idx == hero_idx || word.text.trim().is_empty() {
            continue;
        }
        ring_idx += 1;
        let scale = if ring_idx % 3 == 0 { 1.06 } else { 0.88 };
        let (hw, hh) = est_size(&word.text, scale);
        let limit_x = (max_x - hw).max(0.0);
        let limit_y = (max_y - hh).max(0.0);

        let mut chosen = (0.0f32, 0.0f32);
        let base_angle = ring_idx as f32 * 2.399_963_1;
        let mut found = false;
        'search: for step in 0..96 {
            let s = step as f32;
            let radius = hero_hw * 0.65 + hw + font * 0.45 + s * (font * 0.24);
            let angle = base_angle + s * 0.39;
            let cx = (angle.cos() * radius).clamp(-limit_x, limit_x);
            let cy = (angle.sin() * radius * aspect_y).clamp(-limit_y, limit_y);
            let collides = placed.iter().any(|other| {
                (cx - other.x).abs() < (hw + other.half_w + pad)
                    && (cy - other.y).abs() < (hh + other.half_h + pad)
            });
            if !collides {
                chosen = (cx, cy);
                found = true;
                break 'search;
            }
        }
        if !found {
            let side = if ring_idx % 2 == 0 { 1.0 } else { -1.0 };
            chosen = (
                (side * limit_x * 0.65).clamp(-limit_x, limit_x),
                ((ring_idx as f32 * 0.35 - 0.5) * hh * 2.2).clamp(-limit_y, limit_y),
            );
        }
        placed.push(CadenzaItem {
            word_idx: idx,
            x: chosen.0,
            y: chosen.1,
            scale,
            half_w: hw,
            half_h: hh,
            is_hero: false,
        });
    }
    placed
}

#[cfg(test)]
fn timed_ranges(line: &LoadedLine) -> impl Iterator<Item = (Range<usize>, f64, f64)> + '_ {
    let mut offset = 0;
    line.words.iter().filter_map(move |(start, end, word)| {
        if word.is_empty() {
            return None;
        }
        let begin = line.text[offset..].find(word)? + offset;
        offset = begin + word.len();
        Some((begin..offset, *start, *end))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(content: &str) -> LyricSource {
        LyricSource {
            extension: "lrc".into(),
            content: content.into(),
            translation: String::new(),
        }
    }

    #[test]
    fn load_lrc_and_word_progress() {
        let l = load(&src("[00:00.00]慢速城\n[00:10.00]下一句\n"));
        assert_eq!(l.lines[0].text, "慢速城");
        assert_eq!(l.lines[0].start, 0.0);
        assert!(!l.lines[0].words.is_empty());
        assert_eq!(l.active(0.5), Some(0));
        let i = l.active(10.0).unwrap();
        assert_eq!(l.lines[i].text, "下一句");
        let p = l.progress(0, 5.0);
        assert!(p > 0.0 && p <= 1.0, "p={p}");
        assert_eq!(l.progress(0, 100.0), 1.0);
    }

    #[test]
    fn enhanced_lrc_word_tags_survive() {
        let l = load(&src(
            "[00:00.00]<00:00.00>慢<00:02.00>速<00:04.00>城\n[00:10.00]下一句\n",
        ));
        assert_eq!(l.lines[0].words.len(), 3);
        assert!((l.lines[0].words[1].0 - 2.0).abs() < 1e-6);
    }

    #[test]
    fn grapheme_clock_uses_line_estimates_and_respects_word_boundaries() {
        let basic = LyricStage::new(load(&src("[00:00.00]慢速城\n[00:06.00]下一句")));
        let motion = LineMotion::new(&basic.lyrics.lines[0]);
        let glyphs = &motion.glyphs;
        assert_eq!(glyphs.len(), 3);
        assert!(glyphs[0].1.end <= glyphs[1].1.start);
        let line = LoadedLine { text: "á夜空".into(), start: 0.0, end: 7.0,
            words: vec![(1.0, 2.0, "á".into()), (4.0, 6.0, "夜空".into())], ..Default::default() };
        let motion = LineMotion::new(&line);
        assert_eq!(&line.text[motion.glyphs[0].0.clone()], "á");
        assert_eq!(motion.glyphs[1].1.start, 4.0);
        assert_eq!(motion.glyphs[2].1.start, 5.0);
    }

    #[test]
    fn lyric_sweep_stops_inside_current_grapheme_and_holds_during_gaps() {
        use folia_lyrics::GraphemeTiming;
        let glyphs = [(0..3, GraphemeTiming { start: 1.0, end: 2.0 }),
            (3..6, GraphemeTiming { start: 3.0, end: 4.0 })];
        assert_eq!(highlight_front(&glyphs, 0.0, 6), (0, 3, 0.0));
        assert_eq!(highlight_front(&glyphs, 1.5, 6), (0, 3, 0.5));
        assert_eq!(highlight_front(&glyphs, 2.5, 6), (3, 6, 0.0));
        assert_eq!(highlight_front(&glyphs, 5.0, 6), (6, 6, 0.0));
        assert_eq!(highlight_front(&glyphs, 1.5, 6), (0, 3, 0.5));
    }

    #[test]
    fn semantic_rows_keep_multigrapheme_units_together() {
        let units = [(0..2, 2.0), (2..5, 3.0), (5..6, 1.0)];
        assert_eq!(semantic_rows(&units, 4.0), vec![0..2, 2..6]);
        assert_eq!(semantic_rows(&units, 1.0), vec![0..2, 2..5, 5..6]);
    }

    #[test]
    fn reduced_motion_keeps_the_engraved_wall_clear_of_cover_art() {
        for reduced in [false, true] {
            assert!(LyricStyle::Doom.hides_card_cover(reduced));
            assert!(LyricStyle::Monet.hides_card_cover(reduced));
            assert!(!LyricStyle::Scroll.hides_card_cover(reduced));
        }
        assert!(LyricStyle::Nebbia.hides_card_cover(false));
        assert!(!LyricStyle::Nebbia.hides_card_cover(true));
    }

    #[test]
    fn kinetic_lyrics_are_selectable_full_stage_scenes() {
        for (id, name, backdrop) in [
            ("roma", "罗马", "travertine"),
            ("monet", "莫奈", "garden"),
            ("album-color", "专辑取色", "spectrum"),
            ("mad", "MAD", "duotone"),
            ("coast", "海风电车", "coast"),
            #[cfg(all(windows, feature = "cinema-preview"))]
            ("orbit", "星轨纸页", "midnight"),
            #[cfg(all(windows, feature = "cinema-preview"))]
            ("journal", "构筑手稿", "newsprint"),
        ] {
            let style = LyricStyle::from_id(id);
            assert_eq!(style.name_zh(), name);
            assert_eq!(style.id(), id);
            assert!(LyricStyle::CURATED.contains(&style));
            assert!(style.hides_side_cover());
            assert_eq!(style.paired_backdrop().id(), backdrop);
            assert!(style.paired_backdrop().is_static(), "re-use the painted background across frames");
        }
    }

    #[test]
    fn scene_picker_keeps_reading_and_handwriting_alongside_art_themes() {
        let choices: Vec<_> = LyricStyle::CURATED.into_iter().map(LyricStyle::id).collect();
        assert_eq!(choices, [
            "roma", "monet", "album-color", "mad", "coast",
            #[cfg(all(windows, feature = "cinema-preview"))]
            "orbit",
            #[cfg(all(windows, feature = "cinema-preview"))]
            "journal",
            #[cfg(windows)]
            "doom",
            "nebbia", "scroll",
        ]);
        for s in LyricStyle::ALL {
            assert_eq!(LyricStyle::from_id(s.id()), s);
            assert!(LyricStyle::CURATED.contains(&s.current_scene()));
            if choices.contains(&s.id()) { assert_eq!(s.current_scene(), s); }
        }
    }

    #[test]
    fn styles_expose_distinct_scenes_and_restore_monet() {
        assert_eq!(LyricStyle::ALL.len(), 24);
        assert_eq!(LyricStyle::Scroll.id(), "scroll");
        assert_eq!(LyricStyle::Cadenza.id(), "cadenza");
        assert_eq!(LyricStyle::Classic.name_zh(), "流光");
        assert_eq!(LyricStyle::Still.id(), "still");
        assert_eq!(LyricStyle::Still.name_zh(), "留白");
        assert_eq!(LyricStyle::Editorial.id(), "editorial");
        assert_eq!(LyricStyle::Editorial.name_zh(), "黑胶典藏杂志");
        assert_eq!(LyricStyle::NeonEcho.id(), "neon-echo");
        assert_eq!(LyricStyle::NeonEcho.name_zh(), "柔光重影");
        assert_eq!(LyricStyle::Claddagh3D.id(), "claddagh-3d");
        assert_eq!(LyricStyle::Claddagh3D.name_zh(), "3D 环幕星轨");
        assert_eq!(LyricStyle::Depth3D.id(), "depth-3d");
        assert_eq!(LyricStyle::Depth3D.name_zh(), "3D 空间纵深");
        assert_eq!(LyricStyle::Nebbia.id(), "nebbia");
        assert_eq!(LyricStyle::Nebbia.name_zh(), "雾笺手写");
        assert!(LyricStyle::Scroll.is_scrolling());
        assert!(!LyricStyle::Cadenza.is_scrolling());
        assert!(!LyricStyle::Editorial.is_scrolling());
        assert!(!LyricStyle::NeonEcho.is_scrolling());
        assert!(!LyricStyle::Claddagh3D.is_scrolling());
        assert!(!LyricStyle::Depth3D.is_scrolling());
        assert!(!LyricStyle::Nebbia.is_scrolling());
        for style in LyricStyle::ALL {
            assert!(!style.id().is_empty());
            assert!(!style.name_zh().is_empty());
            assert!(!style.scene_label_zh().is_empty());
        }
        // Curated unified scenes map 1-to-1 to distinct companion backdrops.
        let has_cinema = cfg!(all(windows, feature = "cinema-preview"));
        assert_eq!(LyricStyle::CURATED.len(), 7 + cfg!(windows) as usize + 2 * has_cinema as usize);
        for (id, style) in [("orbit", LyricStyle::Orbit), ("journal", LyricStyle::Journal)] {
            assert_eq!(LyricStyle::from_id(id), style);
            assert_eq!(style.current_scene(), if has_cinema { style } else { LyricStyle::Coast });
            assert!(style.has_performance() && style.directed() && style.uses_rhythm());
        }
        assert_eq!(LyricStyle::from_id("monet"), LyricStyle::Monet);
        assert!(LyricStyle::CURATED.iter().any(|style| style.id() == "monet"));
        let mut paired = std::collections::HashSet::new();
        for style in LyricStyle::CURATED {
            assert!(
                paired.insert(style.paired_backdrop().id()),
                "curated scene {:?} must pair with a unique backdrop",
                style
            );
        }
    }

    #[test]
    fn three_d_lyric_projections_are_monotonic_and_finite() {
        // Depth3D: deeper positive z lines shrink monotonically and dim cleanly
        let near = project_depth_plane(0.0);
        let mid = project_depth_plane(1.0);
        let far = project_depth_plane(2.0);
        assert!(near.persp > mid.persp && mid.persp > far.persp);
        assert!(near.opacity > mid.opacity && mid.opacity > far.opacity);
        assert!(near.blur < mid.blur && mid.blur < far.blur);

        // Claddagh3D: front glyph has strictly greater depth and scale than back horizon glyph
        let item_front = CladdaghGlyphItem {
            text: "星".into(),
            start: 0.0,
            end: 1.0,
            nominal: 0.0,
            arc_scale: 1.0,
        };
        let item_back = CladdaghGlyphItem {
            text: "轨".into(),
            start: 0.0,
            end: 1.0,
            nominal: std::f64::consts::PI,
            arc_scale: 1.0,
        };
        let p_front = project_claddagh_glyph(&item_front, 0, 0, 0, 0.0, 0.0, 280.0, -11.5, 0.2, false, 1.0, 32.0);
        let p_back = project_claddagh_glyph(&item_back, 1, 0, 0, 0.0, 0.0, 280.0, -11.5, 0.2, false, 1.0, 32.0);
        assert!(p_front.x.is_finite() && p_front.y.is_finite());
        assert!(p_front.depth > p_back.depth);
        assert!(p_front.scale > p_back.scale);
        assert!(p_front.opacity > p_back.opacity);
    }

    #[test]
    fn cadenza_layout_centers_hero_without_nans() {
        let words = vec![
            folia_core::Word { start: 0.0, end: 0.4, text: "在".into() },
            folia_core::Word { start: 0.4, end: 1.1, text: "无尽星海".into() },
            folia_core::Word { start: 1.1, end: 1.6, text: "里".into() },
            folia_core::Word { start: 1.6, end: 2.2, text: "重逢".into() },
        ];
        let items = cadenza_layout(&words, 640.0, 420.0, 32.0);
        assert_eq!(items.len(), 4);
        assert!(items[0].is_hero);
        assert_eq!(items[0].word_idx, 1);
        assert_eq!(items[0].x, 0.0);
        assert_eq!(items[0].y, 0.0);
        for item in &items {
            assert!(item.x.is_finite() && item.y.is_finite());
        }
    }

    #[test]
    fn ttml_metadata_survives_loading_and_cache_roundtrip() {
        let raw = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div songPart="Chorus"><p begin="1s" end="4s" ttm:agent="v1"><span begin="1s" end="3s">天光</span><span ttm:role="x-bg" ttm:agent="v2"><span begin="2s" end="3s">回响</span></span></p></div></body></tt>"#;
        let parsed = from_parsed(folia_lyrics::parse_file("ttml", raw, ""));
        let line = parsed.lines.iter().find(|l| l.is_chorus).unwrap();
        assert_eq!(line.song_part.as_deref(), Some("Chorus"));
        assert_eq!(line.block_index, Some(1));
        assert_eq!(line.agent_id.as_deref(), Some("v1"));
        assert_eq!(line.background_vocals[0].agent_id.as_deref(), Some("v2"));
        assert_eq!(line.background[0].2, "回响");
        let mut value = serde_json::to_value(line).unwrap();
        let cached: LoadedLine = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(cached.background_vocals, line.background_vocals);
        for key in ["background_vocals", "agent_id", "block_index", "song_part"] {
            value.as_object_mut().unwrap().remove(key);
        }
        let old: LoadedLine = serde_json::from_value(value).unwrap();
        assert!(old.background_vocals.is_empty() && old.song_part.is_none());
    }

    #[test]
    fn active_harmony_matches_time_window() {
        let lines = vec![LoadedLine {
            start: 1.0,
            end: 5.0,
            text: "主唱".into(),
            background: vec![(2.0, 3.0, "(和声)".into())],
            ..Default::default()
        }];
        let stage = LyricStage::new(LoadedLyrics { word_timed: true, lines });
        let voices = stage.responses();
        assert!(voices.visible(1.5, 0.).is_empty());
        assert_eq!(voices.next_boundary(1.5), Some(2.));
        assert_eq!(voices.next_boundary(2.4), Some(3.));
        assert_eq!(voices.visible(2.4, 0.).len(), 1);
        assert!(voices.visible(3.6, 0.).is_empty());
        assert!(voices.overlaps(2.2, 2.4));
        assert!(!voices.overlaps(3.0, 4.));
    }

    #[test]
    fn lyric_anchor_is_continuous_at_a_line_boundary() {
        let lyrics = load(&src(
            "[00:00.00]第一句\n[00:01.00]第二句\n[00:01.20]第三句\n",
        ));
        assert_eq!(line_scroll(&lyrics.lines, 1, 1.0), 0.0);
        assert_eq!(line_scroll(&lyrics.lines, 1, 1.1), 0.5);
        assert_eq!(line_scroll(&lyrics.lines, 1, 1.2), 1.0);
        assert_eq!(line_scroll(&lyrics.lines, 2, 1.2), 1.0);
    }

    #[test]
    fn timed_ranges_preserve_lyric_spacing_and_utf8_boundaries() {
        let line = LoadedLine {
            text: "夜 へ・夜".into(),
            words: vec![
                (0.0, 1.0, "夜".into()),
                (1.0, 2.0, "へ".into()),
                (2.0, 3.0, "夜".into()),
            ],
            ..Default::default()
        };
        let ranges: Vec<_> = timed_ranges(&line).map(|(range, _, _)| range).collect();
        assert_eq!(ranges, vec![0..3, 4..7, 10..13]);
    }

    #[test]
    fn word_reach_expands_for_scale_and_rotation() {
        let base = word_reach(40.0, 24.0, 1.0, 0.0, 0.0);
        let active = word_reach(40.0, 24.0, 1.25, 10.0, 5.0);
        assert!(active[0] > base[0]);
        assert!(active[1] > base[1]);
        assert!(word_pair_extra_gap(40.0, 40.0, 24.0, 1.25, 7.0) > 0.0);
    }

    #[test]
    fn reveal_glow_respects_instant_fast_normal_profiles() {
        use folia_lyrics::Reveal;
        // Normal stays lit across the word duration, while Instant flashes and fades early.
        let instant_end = reveal_glow(Reveal::Instant, 0.30, 0.40);
        let normal_end = reveal_glow(Reveal::Normal, 0.30, 0.40);
        assert!(instant_end < 0.05);
        assert!(normal_end > 0.85);
        assert!(reveal_glow(Reveal::Fast, 0.06, 0.16) > 0.5);
    }

    #[test]
    fn short_stage_fades_clipped_lyrics_and_preserves_the_active_line() {
        for font in [19., 25., 40.] {
            let line = font * 1.13;
            let height = font * 6.6;
            assert_eq!(lyric_edge_opacity(-line * 0.25, line, height, font), 0.);
            assert_eq!(lyric_edge_opacity(height - line * 0.75, line, height, font), 0.);
            assert_eq!(lyric_edge_opacity(height * 0.36, 2. * line, height, font), 1.);
            let edge = |t: f32| lyric_edge_opacity(t * font, line, height, font);
            assert!(edge(-0.1) < edge(0.) && edge(0.) < edge(0.24) && edge(0.24) < edge(0.5));
        }
    }

    #[test]
    fn translated_rows_cross_an_anchor_without_a_speed_jump() {
        let rows = [(32.,32.,0), (64.,103.,2), (32.,55.,1)];
        let gap = 10.;
        let last = |i, t| scroll_distance(&rows, i, gap, t);
        let speed_left = (last(0,1.)-last(0,0.999))*1000.;
        let speed_right = last(1,0.001)*1000.;
        assert!((speed_left-speed_right).abs() < 0.25);
        for i in 0..3 {
            assert_eq!(last(i,0.),0.);
            assert_eq!(last(i,1.),rows[i].1+gap);
            assert!((1..=100).all(|n| last(i,n as f32*0.01) >= last(i,(n-1) as f32*0.01)));
        }
    }

    #[test]
    fn rapid_chorus_settles_and_a_seek_skips_intermediate_lines() {
        let lyrics = load(&src("[00:00.00]A\n[00:00.20]B\n[00:00.38]C\n[00:02.00]D\n[00:04.00]E"));
        for hz in [30,60,120,240] {
            let mut motion = forma_ui::MotionValue::new(0.,forma_ui::MotionPreset::Natural).with_bounded_spring();
            for _ in 0..hz/6 {
                lyrics.follow(&mut motion,0.21,None,false,1./hz as f32);
            }
            assert!(motion.value()>0.9 && motion.value()<=1.);
            assert!(!lyrics.follow(&mut motion,4.2,None,false,1./hz as f32));
            assert_eq!(motion.value(),4.);
            assert!(!lyrics.follow(&mut motion,0.21,None,true,1./hz as f32));
            assert_eq!(motion.value(),1.);
        }
    }

    #[test]
    fn scroll_depth_attenuates_monotonically_with_distance() {
        let (o0, f0) = scroll_depth(0.0);
        let (o1, f1) = scroll_depth(0.5);
        let (o2, f2) = scroll_depth(1.5);
        assert_eq!(o0, 1.0);
        assert_eq!(f0, 1.0);
        assert!(o0 > o1 && o1 > o2);
        assert!(f0 > f1 && f1 > f2);
        assert_eq!(f2, 0.0);
    }
}

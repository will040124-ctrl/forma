//! Synchronized lyrics for the playback stage.
use std::{cell::RefCell, collections::{HashMap, VecDeque}, ops::Range, rc::Rc, sync::Arc};

use forma_library::LyricSource;
use forma_ui::ControlPalette;
use gpui::{AnyElement, FontWeight, HighlightStyle, StyledText, TextRun, WrappedLine, div, prelude::*, px, rgb};

/* ─────────── styles ─────────── */

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricStyle {
    #[default]
    Scroll,
    Monet,
    Classic,
    Partita,
    Tilt,
    Cadenza,
    Still,
    Editorial,
    NeonEcho,
}

impl LyricStyle {
    pub const ALL: [Self; 9] = [
        Self::Scroll,
        Self::Monet,
        Self::Classic,
        Self::Partita,
        Self::Tilt,
        Self::Cadenza,
        Self::Still,
        Self::Editorial,
        Self::NeonEcho,
    ];

    pub fn is_scrolling(self) -> bool {
        matches!(self, Self::Scroll | Self::Monet)
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Scroll => "scroll",
            Self::Monet => "monet",
            Self::Classic => "classic",
            Self::Partita => "partita",
            Self::Tilt => "tilt",
            Self::Cadenza => "cadenza",
            Self::Still => "still",
            Self::Editorial => "editorial",
            Self::NeonEcho => "neon-echo",
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::Scroll => "经典滚动",
            Self::Monet => "莫奈",
            Self::Classic => "流光",
            Self::Partita => "云阶",
            Self::Tilt => "倾诉",
            Self::Cadenza => "心象",
            Self::Still => "留白",
            Self::Editorial => "杂志大字报",
            Self::NeonEcho => "柔光重影",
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
    pub background: Vec<(f64, f64, String)>,
    pub is_chorus: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LoadedLyrics {
    pub word_timed: bool,
    pub lines: Vec<LoadedLine>,
}

impl LoadedLyrics {
    pub fn has_translation(&self) -> bool {
        self.lines.iter().any(|l| l.translation.is_some())
    }

    pub fn has_romanization(&self) -> bool {
        self.lines.iter().any(|l| l.romanization.is_some())
    }

    pub fn active(&self, t: f64) -> Option<usize> {
        self.lines.partition_point(|line| line.start <= t).checked_sub(1)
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
                    is_chorus: l.is_chorus,
                }
            })
            .collect(),
    }
}

/* ─────────── stage ─────────── */

#[derive(Clone, Copy)]
pub struct LyricDisplay {
    pub style: LyricStyle,
    pub translation: bool,
    pub romanization: bool,
    pub word_reveal: bool,
    pub reduced: bool,
    pub browse_line: Option<f32>,
    pub scroll_pos: Option<f32>,
    pub audio_energy: (f32, f32),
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

impl LineMotion {
    fn new(line: &LoadedLine) -> Self {
        let timed = folia_core::Line {
            text: line.text.clone(), start: line.start, end: line.end,
            words: line.words.iter().map(|(start,end,text)| folia_core::Word {
                start: *start, end: *end, text: text.clone()
            }).collect(),
            ..Default::default()
        };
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
    active_motion: RefCell<[Option<(usize, LineMotion)>; 2]>,
    player_sweep: SweepCache,
    desktop_sweep: SweepCache,
    word_cache: WordShapeCache,
    classic_wrap: RefCell<ClassicWrap>,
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
            lyrics,
            active_motion: RefCell::new([None, None]),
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
        if !display.style.is_scrolling() && !display.reduced {
            return self.render_folia(palette, width, height, time, active, display, seek);
        }
        let is_monet = display.style == LyricStyle::Monet;
        let mut cache = self.active_motion.borrow_mut();
        let cached = &mut cache[0];
        if let Some(index) = active.filter(|_| display.word_reveal) {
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
        let font = (width * if is_monet { 0.078 } else { 0.072 })
            .clamp(19.0, if is_monet { 44.0 } else { 40.0 });
        let line_height = font * if is_monet { 1.18 } else { 1.13 };
        let subtitle_font = (font * 0.43).clamp(11.0, 17.0);
        let subtitle_height = subtitle_font * 1.2;
        let row_gap = (font * if is_monet { 0.70 } else { 0.58 })
            .clamp(11.0, if is_monet { 28.0 } else { 23.0 });
        let origin = (height * if is_monet { 0.38 } else { 0.36 } - font * 0.45).max(10.0);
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
            let count = [
                line.translation.as_ref().filter(|_| display.translation),
                line.romanization.as_ref().filter(|_| display.romanization),
            ].into_iter().flatten().filter(|text| !text.trim().is_empty()).count()
                + usize::from(!self.background_text[index].is_empty());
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
        let movement = rows.get(focus_row).map_or(0.0, |row| stride(row) * fraction);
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
            let fade_distance = font * 0.95;
            let edge_opacity = ((row_top + row_height * 0.45) / fade_distance).clamp(0.0, 1.0)
                * ((height - row_top - row_height * 0.45) / fade_distance).clamp(0.0, 1.0);
            let opacity = depth_opacity
                * if active.is_none() { 0.72 } else { 1.0 }
                * if is_monet && distance > 0.55 { 0.76 } else { 1.0 }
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
                let colors = SweepColors { sung: ink_color, waiting: ink_color.opacity(0.30), outline: None };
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
            if weight > 0.0 && !line.background.is_empty() {
                subtitles = subtitles.child(div().truncate().child(self.background_text[index].clone()));
            }
            let seek_line = seek.clone();
            let start = line.start;
            let hover_tint = gpui::Hsla::from(rgb(palette.text)).opacity(0.06);
            let lift = if display.reduced || active.is_none() { 0.0 } else { -3.0 * focus_mix };
            let accent_bar = (!display.reduced && focus_mix > 0.05 && active.is_some()).then(|| {
                div()
                    .absolute()
                    .left(px(2.0))
                    .top(px(main_height * 0.16))
                    .w(px(3.0))
                    .h(px(main_height * 0.68))
                    .rounded_full()
                    .bg(rgb(palette.accent))
                    .opacity(focus_mix * (0.60 + 0.40 * display.audio_energy.1))
            });
            let monet_halo = (is_monet && focus_mix > 0.15 && (line.is_chorus || display.audio_energy.1 > 0.08)).then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(12.0))
                    .bg(gpui::Hsla::from(rgb(palette.accent)).opacity(
                        focus_mix * (if line.is_chorus { 0.08 } else { 0.03 } + display.audio_energy.1 * 0.06),
                    ))
            });
            stage = stage.child(
                div().id(gpui::ElementId::named_usize("lyric", index))
                    .cursor_pointer()
                    .rounded(px(if is_monet { 12.0 } else { 8.0 }))
                    .px(px(if is_monet { 18.0 } else { 10.0 }))
                    .py(px(if is_monet { 4.0 } else { 0.0 }))
                    .hover(move |s| s.bg(hover_tint))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        seek_line(start, window, cx);
                    })
                    .absolute()
                    .top(px(row_top + lift))
                    .left_0()
                    .right_0()
                    .opacity(opacity)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .min_w_0()
                    .children(monet_halo)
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
                    .when(subtitle_count > 0, |row| row.child(subtitles)),
            );
        }
        if !display.reduced
            && let Some(progress) = interlude_progress(lines, active, time)
        {
            stage = stage.child(interlude_dots(palette.accent, progress, time,
                display.audio_energy.0, (origin - 22.0).max(6.0)));
        }
        if !display.reduced
            && let Some(harmony) = active_harmony(lines, active, time)
        {
            stage = stage.child(render_harmony_pill(harmony, time, palette));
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
            && let Some(harmony) = active_harmony(&self.lyrics.lines, active, time)
        {
            stage = stage.child(render_harmony_pill(harmony, time, palette));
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
                    rows.id(gpui::ElementId::named_usize("lyric", key))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            seek_line(start, window, cx);
                        })
                        .into_any_element()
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
                    cloud_layer
                        .child(sub_stack)
                        .id(gpui::ElementId::named_usize("lyric", key))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            seek_line(start, window, cx);
                        })
                        .into_any_element()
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
                let base_font = (width * 0.072 * chorus_scale).clamp(21.0, 48.0);
                motion.ensure_rows((width / base_font * 0.72).max(4.0));
                let (layout, featured_row) = motion
                    .rows_cache
                    .as_ref()
                    .map(|(_, rows, featured)| (rows.as_slice(), *featured))
                    .unwrap();
                let ed_font = base_font
                    .min((height * 0.56 / layout.len().max(1) as f32 / 1.48).max(16.0));
                let line_dur = (line.end - line.start).max(0.25);
                let line_prog = ((word_time - line.start) / line_dur).clamp(0.0, 1.0) as f32;
                let total_secs = line.start.max(0.0).floor() as u64;
                let stamp = format!(
                    "{:02} / {:02}  ·  {:02}:{:02}",
                    key + 1,
                    self.lyrics.lines.len().max(1),
                    total_secs / 60,
                    total_secs % 60
                );
                let accent_hsla: gpui::Hsla = rgb(palette.accent).into();
                let ink_hsla: gpui::Hsla = rgb(palette.text).into();
                let muted_hsla: gpui::Hsla = rgb(palette.text_muted).into();

                let mut masthead = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(muted_hsla.opacity(0.85))
                            .child(stamp),
                    );
                if line.is_chorus {
                    masthead = masthead.child(
                        div()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(4.0))
                            .bg(accent_hsla.opacity(0.18))
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(accent_hsla)
                            .child("CHORUS"),
                    );
                }
                let rule_w = (width * 0.84).clamp(160.0, 680.0);
                let progress_rule = div()
                    .w(px(rule_w))
                    .h(px(2.0))
                    .rounded(px(1.0))
                    .bg(muted_hsla.opacity(0.22))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(px((rule_w * line_prog).max(2.0)))
                            .bg(accent_hsla.opacity(0.92)),
                    );

                let mut body = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px((ed_font * 0.18).clamp(4.0, 12.0)));
                for (row, range) in layout.iter().enumerate() {
                    let words = &motion.words[range.clone()];
                    let is_hero = featured_row == Some(row) || (layout.len() == 1 && line.is_chorus);
                    let row_font = ed_font * if is_hero { 1.32 } else { 0.88 };
                    let mut band = div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap_x(px((ed_font * 0.14).clamp(3.0, 10.0)))
                        .gap_y(px(4.0))
                        .line_height(px(row_font * 1.14))
                        .font_weight(if is_hero || line.is_chorus {
                            FontWeight::BOLD
                        } else {
                            FontWeight::SEMIBOLD
                        });
                    for word in words {
                        let dur = (word.end - word.start).max(0.06);
                        let p = ((word_time - word.start) / dur).clamp(0.0, 1.0) as f32;
                        let active_now = display.word_reveal && word_time >= word.start && word_time <= word.end;
                        let kick = if !display.reduced && active_now {
                            -(std::f32::consts::PI * p).sin() * 3.5
                        } else {
                            0.0
                        };
                        let col = if !display.word_reveal {
                            if is_hero { ink_hsla } else { ink_hsla.opacity(0.90) }
                        } else if word_time < word.start {
                            ink_hsla.opacity(0.32)
                        } else if word_time <= word.end {
                            let mix = (0.35 + 0.65 * p).min(1.0);
                            ink_hsla.blend(accent_hsla.opacity(if is_hero { 0.55 * mix } else { 0.35 * mix }))
                        } else {
                            ink_hsla.opacity(if is_hero { 0.98 } else { 0.88 })
                        };
                        band = band.child(
                            div()
                                .relative()
                                .top(px(kick))
                                .text_size(px(row_font))
                                .when(is_hero && line.is_chorus, |w| w.italic())
                                .text_color(col)
                                .child(word.text.clone()),
                        );
                    }
                    body = body.child(band);
                }

                let mut col_stack = div()
                    .w_full()
                    .max_w(px((width * 0.90).clamp(220.0, 760.0)))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(12.0))
                    .child(masthead)
                    .child(progress_rule)
                    .child(body);

                let subs: Vec<String> = [
                    line.translation.as_ref().filter(|_| display.translation),
                    line.romanization.as_ref().filter(|_| display.romanization),
                ]
                .into_iter()
                .flatten()
                .cloned()
                .collect();
                if !subs.is_empty() {
                    let mut foot = div()
                        .w_full()
                        .pl(px(12.0))
                        .border_l_2()
                        .border_color(accent_hsla.opacity(0.48))
                        .flex()
                        .flex_col()
                        .gap(px(3.0));
                    for sub in subs {
                        foot = foot.child(
                            div()
                                .text_size(px(13.5))
                                .text_color(muted_hsla.opacity(0.92))
                                .child(sub),
                        );
                    }
                    col_stack = col_stack.child(foot);
                }
                if !self.background_text[key].is_empty() {
                    col_stack = col_stack.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(muted_hsla.opacity(0.76))
                            .child(self.background_text[key].clone()),
                    );
                }

                let start = line.start;
                let seek_line = seek.clone();
                let card = if leaving {
                    col_stack.into_any_element()
                } else {
                    col_stack
                        .id(gpui::ElementId::named_usize("lyric", key))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            seek_line(start, window, cx);
                        })
                        .into_any_element()
                };
                let slide = if display.reduced {
                    0.0
                } else if leaving {
                    -transition * 20.0
                } else {
                    (1.0 - transition) * 22.0
                };
                stage = stage.child(
                    div()
                        .absolute()
                        .size_full()
                        .px(px(24.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .top(px(slide))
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
                    stack
                        .id(gpui::ElementId::named_usize("lyric", key))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            seek_line(start, window, cx);
                        })
                        .into_any_element()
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
                | LyricStyle::Monet
                | LyricStyle::Cadenza
                | LyricStyle::Still
                | LyricStyle::Editorial
                | LyricStyle::NeonEcho => unreachable!(),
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
                        | LyricStyle::Monet
                        | LyricStyle::Cadenza
                        | LyricStyle::Still
                        | LyricStyle::Editorial
                        | LyricStyle::NeonEcho => unreachable!(),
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
                rows.id(gpui::ElementId::named_usize("lyric", key))
                    .cursor_pointer().on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        seek_line(start, window, cx);
                    }).into_any_element()
            };
            let (dx, dy) = match style {
                LyricStyle::Classic => (0.0, (height * 0.06).clamp(8.0, 24.0)),
                LyricStyle::Partita => ((width * 0.045).clamp(10.0, 34.0), 5.0),
                LyricStyle::Tilt => ((width * 0.025).clamp(5.0, 18.0), (height * 0.055).clamp(8.0, 22.0)),
                LyricStyle::Scroll
                | LyricStyle::Monet
                | LyricStyle::Cadenza
                | LyricStyle::Still
                | LyricStyle::Editorial
                | LyricStyle::NeonEcho => unreachable!(),
            };
            let offset = if leaving { -transition } else { 1.0 - transition };
            let breath = if leaving { 0.0 } else { line_breathing(time, display.audio_energy.0) };
            stage = stage.child(div().absolute().size_full().px(px(12.0)).flex().items_center()
                .left(px(dx * offset)).top(px(dy * offset + breath))
                .opacity(alpha * tail).child(rows));
        }
        stage.into_any_element()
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
            window.with_paint_transform(transform, |window| {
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

fn scroll_depth(distance: f32) -> (f32, f32) {
    let focus_mix = 1.0 - ease((distance.min(1.0)) as f64);
    let opacity = (1.0 - 0.70 * distance.min(1.0) - 0.24 * (distance - 1.0).clamp(0.0, 1.0)).max(0.0);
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

fn active_harmony(lines: &[LoadedLine], active: Option<usize>, time: f64) -> Option<(&[(f64, f64, String)], f64, f64)> {
    let candidates = [
        active,
        active.and_then(|i| i.checked_sub(1)),
    ];
    for idx in candidates.into_iter().flatten() {
        let Some(line) = lines.get(idx) else { continue; };
        if line.background.is_empty() {
            continue;
        }
        let bg_start = line.background.iter().map(|w| w.0).fold(f64::INFINITY, f64::min);
        let bg_end = line.background.iter().map(|w| w.1).fold(f64::NEG_INFINITY, f64::max);
        if time >= bg_start - 0.15 && time <= bg_end + 0.35 {
            return Some((&line.background, bg_start, bg_end));
        }
    }
    None
}

fn render_harmony_pill(
    (words, bg_start, bg_end): (&[(f64, f64, String)], f64, f64),
    time: f64,
    palette: ControlPalette,
) -> AnyElement {
    let enter = ease((time - (bg_start - 0.15)) / 0.22);
    let exit = if time > bg_end {
        1.0 - ease((time - bg_end) / 0.35)
    } else {
        1.0
    };
    let opacity = (enter * exit).clamp(0.0, 1.0);
    let slide = (1.0 - enter) * -6.0;
    let base_ink: gpui::Hsla = rgb(palette.text_muted).into();
    let accent_ink: gpui::Hsla = rgb(palette.accent).into();
    let mut row = div().flex().items_center().gap(px(2.0)).text_size(px(13.0)).font_weight(FontWeight::MEDIUM);
    for (start, end, text) in words {
        let p = ((time - *start) / (*end - *start).max(0.06)).clamp(0.0, 1.0) as f32;
        let lit = if time < *start { 0.0 } else { ease(f64::from(p)) };
        let color = base_ink.blend(accent_ink.opacity(lit));
        row = row.child(div().text_color(color).child(text.clone()));
    }
    div()
        .absolute()
        .top(px(8.0 + slide))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .opacity(opacity)
        .child(
            div()
                .px(px(14.0))
                .py(px(4.0))
                .rounded_full()
                .border_1()
                .border_color(gpui::Hsla::from(rgb(palette.text)).opacity(0.14))
                .bg(gpui::Hsla::from(rgb(palette.text)).opacity(0.07))
                .child(row),
        )
        .into_any_element()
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
    fn styles_expose_all_nine_ids() {
        assert_eq!(LyricStyle::ALL.len(), 9);
        assert_eq!(LyricStyle::Scroll.id(), "scroll");
        assert_eq!(LyricStyle::Monet.id(), "monet");
        assert_eq!(LyricStyle::Cadenza.id(), "cadenza");
        assert_eq!(LyricStyle::Classic.name_zh(), "流光");
        assert_eq!(LyricStyle::Still.id(), "still");
        assert_eq!(LyricStyle::Still.name_zh(), "留白");
        assert_eq!(LyricStyle::Editorial.id(), "editorial");
        assert_eq!(LyricStyle::Editorial.name_zh(), "杂志大字报");
        assert_eq!(LyricStyle::NeonEcho.id(), "neon-echo");
        assert_eq!(LyricStyle::NeonEcho.name_zh(), "柔光重影");
        assert!(LyricStyle::Scroll.is_scrolling());
        assert!(LyricStyle::Monet.is_scrolling());
        assert!(!LyricStyle::Cadenza.is_scrolling());
        assert!(!LyricStyle::Editorial.is_scrolling());
        assert!(!LyricStyle::NeonEcho.is_scrolling());
        for style in LyricStyle::ALL {
            assert!(!style.id().is_empty());
            assert!(!style.name_zh().is_empty());
        }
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
    fn active_harmony_matches_time_window() {
        let lines = vec![LoadedLine {
            start: 1.0,
            end: 5.0,
            text: "主唱".into(),
            background: vec![(2.0, 3.0, "(和声)".into())],
            ..Default::default()
        }];
        assert!(active_harmony(&lines, Some(0), 1.5).is_none());
        assert!(active_harmony(&lines, Some(0), 2.4).is_some());
        assert!(active_harmony(&lines, Some(0), 3.6).is_none());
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

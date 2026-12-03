//! Synchronized lyrics for the playback stage.
use std::{cell::RefCell, ops::Range};

use forma_library::LyricSource;
use forma_ui::ControlPalette;
use gpui::{AnyElement, FontWeight, HighlightStyle, StyledText, div, prelude::*, px, rgb};

/* ─────────── styles ─────────── */

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LyricStyle {
    #[default]
    Scroll,
    Classic,
    Partita,
    Tilt,
}

impl LyricStyle {
    pub const ALL: [Self; 4] = [Self::Scroll, Self::Classic, Self::Partita, Self::Tilt];

    pub fn id(self) -> &'static str {
        match self {
            Self::Scroll => "scroll",
            Self::Classic => "classic",
            Self::Partita => "partita",
            Self::Tilt => "tilt",
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::Scroll => "经典滚动",
            Self::Classic => "流光",
            Self::Partita => "组曲",
            Self::Tilt => "倾诉",
        }
    }
}

/* ─────────── lyrics data ─────────── */

#[derive(Clone, Debug, Default)]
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

#[derive(Clone, Debug)]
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
    let p = folia_lyrics::parse_file(&src.extension, &src.content, &src.translation);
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
}

struct LineMotion {
    glyphs: Vec<(Range<usize>, folia_lyrics::GraphemeTiming)>,
    enter: f64,
    render_end: f64,
    words: Vec<folia_core::Word>,
    word_glyphs: Vec<Vec<Range<usize>>>,
    units: Vec<(Range<usize>, f32)>,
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
        let enter = hints.phases(&timed).enter;
        let mut words = Vec::new();
        let mut units = Vec::new();
        for unit in folia_lyrics::layout_units(&timed, true) {
            let start = words.len();
            let weight = unit.text.chars().map(|c| if c.is_ascii() { 0.57 } else { 1.0 }).sum::<f32>();
            words.extend(folia_lyrics::display_words(&timed, std::slice::from_ref(&unit)));
            if start < words.len() { units.push((start..words.len(), weight + 0.3)); }
        }
        let word_glyphs = words.iter().map(|word| folia_lyrics::graphemes(&word.text)).collect();
        Self { glyphs, enter, render_end: hints.render_end, words, word_glyphs, units }
    }
}

pub struct LyricStage {
    active_motion: RefCell<[Option<(usize, LineMotion)>; 2]>,
    text: Vec<gpui::SharedString>,
    background_text: Vec<gpui::SharedString>,
    pub lyrics: LoadedLyrics,
}

impl LyricStage {
    pub fn new(lyrics: LoadedLyrics) -> Self {
        let text = lyrics.lines.iter().map(|line| line.text.clone().into()).collect();
        let background_text = lyrics.lines.iter().map(|line| line.background.iter()
            .map(|(_, _, text)| text.as_str()).collect::<String>().into()).collect();
        Self { lyrics, active_motion: RefCell::new([None, None]), text, background_text }
    }

    pub fn render(
        &self,
        palette: ControlPalette,
        width: f32,
        height: f32,
        time: f64,
        display: LyricDisplay,
        seek: impl Fn(f64, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    ) -> AnyElement {
        let lines = &self.lyrics.lines;
        let active = self.lyrics.active(time);
        if display.style != LyricStyle::Scroll && !display.reduced {
            return self.render_folia(palette, width, height, time, active, display);
        }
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
        let scroll = display.browse_line.unwrap_or_else(|| {
            if display.reduced { focus as f32 } else { line_scroll(lines, focus, time) }
        });
        let visible = scroll.floor().max(0.0) as usize;
        let font = (width * 0.072).clamp(19.0, 40.0);
        let slot = font * 2.4 + 45.0;
        let origin = (height * 0.36 - font * 0.45).max(10.0);
        let mut stage = div().relative().size_full().overflow_hidden();

        for index in visible.saturating_sub(2)..lines.len().min(visible + 4) {
            let line = &lines[index];
            let position = index as f32 - scroll;
            let distance = position.abs();
            let weight = if active == Some(index) { 1.0 } else { (1.0 - distance).clamp(0.0, 1.0) };
            let top = origin + position * slot;
            let fade_distance = font * 0.95;
            let edge_opacity = (top / fade_distance).clamp(0.0, 1.0)
                * ((height - top - font * 0.85) / fade_distance).clamp(0.0, 1.0);
            let opacity =
                (1.0 - 0.71 * distance.min(1.0) - 0.24 * (distance - 1.0).clamp(0.0, 1.0))
                    * if active.is_none() { 0.72 } else { 1.0 }
                    * edge_opacity;
            if opacity <= 0.0 {
                continue;
            }
            let motion = cached.as_ref().filter(|(line, _)| *line == index).map(|(_, motion)| motion);
            let text = self.text[index].clone();
            let foreground = if let Some(motion) = motion {
                let sweep = highlight_front(&motion.glyphs, time, text.len());
                let ink: gpui::Hsla = rgb(palette.text).into();
                let dim = ink.opacity(0.30);
                div().relative().w_full()
                    .child(div().opacity(0.0).line_clamp(2).child(StyledText::new(text.clone())))
                    .child(sweep_text(text, font, dim, ink, sweep).absolute().inset_0())
            } else {
                div().w_full().line_clamp(2).child(StyledText::new(text))
            };
            let subtitled = display.translation || display.romanization;
            let mut subtitles = div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .text_size(px((font * 0.43).clamp(11.0, 17.0)))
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
            stage = stage.child(
                div().id(gpui::ElementId::Name(format!("lyric:{index}").into()))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        seek_line(start, window, cx);
                    })
                    .absolute()
                    .top(px(top))
                    .left_0()
                    .right_0()
                    .opacity(opacity)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .min_w_0()
                    .child(
                        div()
                            .text_color(rgb(palette.text))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(font))
                            .line_height(px(font * 1.13))
                            .child(foreground),
                    )
                    .child(subtitles),
            );
        }
        stage.into_any_element()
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

fn sweep_text(
    text: gpui::SharedString, font: f32, dim: gpui::Hsla, ink: gpui::Hsla, front: (usize, usize, f32),
) -> gpui::Canvas<impl Sized> {
    let line_height = px(font * 1.13);
    gpui::canvas(
        move |bounds, window, _| {
            let mut style = window.text_style();
            style.font_weight = FontWeight::SEMIBOLD;
            let shape = |color| {
                let mut run = style.to_run(text.len());
                run.color = color;
                window.text_system().shape_text(text.clone(), px(font), &[run], Some(bounds.size.width), Some(2))
                    .unwrap_or_default()
            };
            (shape(dim), shape(ink))
        },
        move |bounds, (dimmed, bright), window, cx| {
            use gpui::{ContentMask, TextAlign, bounds as rect, point, size};
            let mut byte = 0;
            let mut y = bounds.origin.y;
            for (base, light) in dimmed.iter().zip(&bright) {
                let origin = point(bounds.origin.x, y);
                let _ = base.paint(origin, line_height, TextAlign::Left, None, window, cx);
                let layout = &light.unwrapped_layout;
                let ends = light.wrap_boundaries().iter().map(|boundary|
                    layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index)
                    .chain([light.len()]);
                let mut begin = 0;
                for (row, end) in ends.enumerate() {
                    let (from, to, progress) = front;
                    let start_x = layout.x_for_index(begin);
                    let x = if from >= byte + end {
                        bounds.size.width
                    } else if from >= byte + begin {
                        let left = layout.x_for_index(from - byte);
                        let right = layout.x_for_index((to - byte).min(end));
                        (left - start_x + (right - left) * progress).max(px(0.0))
                    } else {
                        px(0.0)
                    };
                    if x > px(0.0) {
                        let mask = ContentMask { bounds: rect(point(origin.x, y + row as f32 * line_height),
                            size(x.min(bounds.size.width), line_height)) };
                        window.with_content_mask(Some(mask), |window| {
                            let _ = light.paint(origin, line_height, TextAlign::Left, None, window, cx);
                        });
                    }
                    begin = end;
                }
                y += light.size(line_height).height;
                byte += light.len() + 1; // shape_text separates explicit newline characters
            }
        },
    )
}

impl LyricStage {
    fn render_folia(
        &self, palette: ControlPalette, width: f32, height: f32, time: f64,
        active: Option<usize>, display: LyricDisplay,
    ) -> AnyElement {
        let mut stage = div().relative().size_full().overflow_hidden();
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
        let enter = cache[0].as_ref().map_or(0.28, |(_, motion)| motion.enter.max(0.08));
        let transition = ease((time - self.lyrics.lines[index].start) / enter);
        for (key, alpha, leaving) in [
            (index.checked_sub(1), 1.0 - transition, true), (Some(index), transition, false),
        ] {
            let Some(key) = key.filter(|_| alpha > 0.0) else { continue; };
            let line = &self.lyrics.lines[key];
            if leaving && time > line.end + 0.45 { continue; }
            let slot = usize::from(leaving);
            if cache[slot].as_ref().map(|(key, _)| *key) != Some(key) {
                cache[slot] = Some((key, LineMotion::new(line)));
            }
            let motion = &cache[slot].as_ref().unwrap().1;
            let tail = if leaving { 1.0 } else { 1.0 - ease((time - motion.render_end) / 0.30) };
            if tail == 0.0 { continue; }
            let style = display.style;
            let font = (width * if style == LyricStyle::Classic { 0.096 } else { 0.083 }).clamp(22.0, 58.0);
            let row_limit = width / font * match style {
                LyricStyle::Classic => 0.88,
                LyricStyle::Partita => 0.49,
                LyricStyle::Tilt => 0.66,
                LyricStyle::Scroll => unreachable!(),
            };
            let layout = semantic_rows(&motion.units, row_limit);
            let font = font.min((height * 0.62 / layout.len().max(1) as f32 / 1.5).max(15.0));
            let featured_row = layout.iter().enumerate()
                .filter(|(_, range)| !range.is_empty())
                .max_by(|(_, a), (_, b)| {
                    let duration = |range: &Range<usize>| motion.words[range.end - 1].end - motion.words[range.start].start;
                    duration(a).total_cmp(&duration(b))
                }).map(|(row, _)| row);
            let elapsed = time - line.start;
            let mut rows = div().w_full().flex().flex_col().items_center().gap(px(font * 0.25));
            for (row, range) in layout.iter().enumerate() {
                let words = &motion.words[range.clone()];
                let from = words[0].start;
                let entry = match style {
                    LyricStyle::Classic => 1.0,
                    LyricStyle::Partita => ease((time - (from - 0.46).max(line.start + row as f64 * 0.09).min(from)) / 0.35),
                    LyricStyle::Tilt => ease((time - (from - 0.29).max(line.start)) / 0.52),
                    LyricStyle::Scroll => unreachable!(),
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
                    let guide = div().absolute().top_0().w(px((18.0 + row_font * 0.63) * entry)).h(px(row_font * 0.24))
                        .border_t_1().border_color(rgb(palette.accent)).opacity(0.54);
                    band = band.child(if row % 2 == 0 { guide.left_0().border_l_1() }
                        else { guide.right_0().border_r_1() });
                }
                for (index, word) in words.iter().enumerate() {
                    let duration = (word.end - word.start).max(0.05);
                    let p = ((time - word.start) / duration).clamp(0.0, 1.0) as f32;
                    let envelope = if display.word_reveal { (std::f32::consts::PI * p).sin() } else { 0.0 };
                    let arrive = ease((time - word.start + 0.15) / 0.26);
                    let settled = ease((time - word.end) / 0.65);
                    let spring = spring_offset((time - word.start + 0.15).max(0.0) as f32);
                    let offset = (elapsed as f32 * 0.7 + index as f32 * 0.76).sin() * row_font * 0.029 + if style == LyricStyle::Tilt {
                        (1.0 - arrive) * 14.0 - envelope * 3.0
                    } else {
                        spring * 8.0 - envelope * row_font * 0.18
                            + settled * (1.5 + (index % 3) as f32)
                    };
                    let ink: gpui::Hsla = rgb(if featured { palette.accent } else { palette.text }).into();
                    let accent: gpui::Hsla = rgb(palette.accent).into();
                    let mut word_view = div().relative().top(px(offset)).min_w_0().max_w_full()
                        .text_size(px(row_font)).when(featured, |word| word.italic());
                    if style == LyricStyle::Tilt && display.word_reveal {
                        let glyphs = &motion.word_glyphs[range.start + index];
                        let count = glyphs.len() as f32;
                        let since = time - (from - 0.25).max(line.start);
                        let highlights = glyphs.iter().enumerate().map(|(glyph, bytes)| {
                            let reveal = ease((since - glyph as f64 * 0.045) / 0.50);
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
                                .child(floating_word(text.into(), row_font, ink, 0.96 + envelope * 0.16,
                                    (stagger * 2.4 - (1.0 - entry) * 8.0).to_radians(), 0.0, 0.0)
                                    .absolute().inset_0());
                        } else {
                            word_view = word_view.text_color(ink).child(glyph_style);
                        }
                    } else if style != LyricStyle::Tilt {
                        let seed = (key as f32 * 7.31 + row as f32 * 2.63 + index as f32 * 1.91).sin();
                        let scale = 1.0 - spring * 0.41 + envelope * if style == LyricStyle::Partita { 0.31 } else { 0.22 };
                        let rotation = (seed * 7.0 + 14.0 * spring - 5.0 * settled).to_radians();
                        let alpha = if display.word_reveal { arrive * (1.0 - 0.18 * settled) } else { 1.0 };
                        let shift = seed * spring * row_font * 0.34;
                        let color = ink.blend(accent.opacity(envelope * 0.85)).opacity(alpha);
                        word_view = word_view
                            .child(div().opacity(0.0).child(word.text.clone()))
                            .child(floating_word(word.text.clone().into(), row_font, color, scale, rotation, shift, envelope)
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
            stage = stage.child(div().absolute().inset_0().px(px(12.0)).flex().items_center()
                .top(px(if leaving { -height * 0.10 * transition } else { height * 0.06 * (1.0 - transition) }))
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
    text: gpui::SharedString, font: f32, ink: gpui::Hsla, scale: f32, angle: f32, shift: f32, glow: f32,
) -> gpui::Canvas<impl Sized> {
    gpui::canvas(
        move |bounds, window, _| {
            let mut style = window.text_style();
            style.font_weight = FontWeight::SEMIBOLD;
            let shape = |color| {
                let mut run = style.to_run(text.len());
                run.color = color;
                window.text_system().shape_text(text.clone(), px(font), &[run], Some(bounds.size.width), None)
                    .unwrap_or_default()
            };
            (shape(ink), (glow > 0.1).then(|| shape(ink.opacity(glow * 0.19))))
        },
        move |bounds, (lines, glow_lines), window, cx| {
            use gpui::{Radians, TextAlign, TransformationMatrix, point, size};
            let dpi = window.scale_factor();
            let center = bounds.center();
            let transform = TransformationMatrix::unit().translate(point(center.x + px(shift), center.y).scale(dpi))
                .rotate(Radians(angle)).scale(size(scale, scale))
                .translate(point(-center.x, -center.y).scale(dpi));
            let line_height = px(font * 1.16);
            window.with_paint_transform(transform, |window| {
                if let Some(glow_lines) = glow_lines {
                    let radius = px(font * 0.045);
                    for (x, y) in [(-radius, px(0.0)), (radius, px(0.0)), (px(0.0), -radius), (px(0.0), radius)] {
                        let mut origin = bounds.origin + point(x, y);
                        for line in &glow_lines {
                            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
                            origin.y += line.size(line_height).height;
                        }
                    }
                }
                let mut origin = bounds.origin;
                for line in &lines {
                    let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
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
    fn styles_expose_four_ids() {
        assert_eq!(LyricStyle::ALL.len(), 4);
        assert_eq!(LyricStyle::Scroll.id(), "scroll");
        assert_eq!(LyricStyle::Classic.name_zh(), "流光");
        for style in LyricStyle::ALL {
            assert!(!style.id().is_empty());
            assert!(!style.name_zh().is_empty());
        }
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
}

//! Kinetic type for the player. A song has one reproducible cut list. Word
//! segmentation, timing and layout are cached independently of frame rate.
use super::{LoadedLine, LyricFont, LyricStyle};
use folia_lyrics::{GraphemeTiming, graphemes, word_spans};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
struct Shot {
    lines: Range<usize>,
    motif: usize,
}

fn duration(line: &LoadedLine) -> f64 {
    (line.end - line.start).max(0.03)
}

fn score(lines: &[LoadedLine]) -> Vec<Shot> {
    let mut shots = Vec::with_capacity(lines.len());
    let mut number = 0;
    // Each short phrase gets a separate position in a shared composition.
    // Never group across a breath or a change between verse and chorus.
    let mut motif = lines.first().map_or(0, |line| line.text.len() % 8);
    while number < lines.len() {
        let first = &lines[number];
        let short = |l: &LoadedLine| duration(l) <= 2.65 && l.text.chars().count() <= 14;
        let mut end = number + 1;
        if short(first) {
            while end < lines.len() && end - number < 3 {
                let line = &lines[end];
                if !short(line)
                    || line.is_chorus != first.is_chorus
                    || line.framing != first.framing
                    || line.end - first.start > 5.5
                    || line.start - lines[end - 1].end > 0.58
                {
                    break;
                }
                end += 1;
            }
        }
        let next = Shot {
            lines: number..end,
            motif,
        };
        shots.resize(end, next);
        let rhythm = if first.is_chorus {
            5
        } else if duration(first) > 4.2 {
            3
        } else {
            1
        };
        motif = (motif + rhythm) % 8;
        number = end;
    }
    shots
}

#[derive(Debug, PartialEq)]
struct Phrase {
    bytes: Range<usize>,
    glyphs: Vec<GraphemeTiming>,
}

impl Phrase {
    fn start(&self) -> f64 {
        self.glyphs[0].start
    }
    fn end(&self) -> f64 {
        self.glyphs.last().unwrap().end
    }
}

// The segmenter returns grapheme indices while the text renderer uses
// UTF-8 byte offsets. Keep the original lyric as the only source of text.
fn split(line: &LoadedLine, style: LyricStyle) -> Vec<Phrase> {
    let text = &line.text;
    let chars = graphemes(text);
    if chars.is_empty() {
        return Vec::new();
    }
    let times = timing::timeline(line, &chars);
    let bytes = |r: Range<usize>| chars[r.start].start..chars[r.end - 1].end;
    let blank = |i: usize| text[chars[i].clone()].trim().is_empty();
    let mut words: Vec<Range<usize>> = Vec::new();
    let mut pending = None;
    for span in timing::word_ranges(text, &chars) {
        let mut r = span.start..span.end;
        if r.end > chars.len() || r.is_empty() {
            continue;
        }
        let fragment = &text[bytes(r.clone())];
        if fragment.trim().is_empty() {
            continue;
        }
        if fragment.chars().all(timing::punctuation) {
            if fragment.starts_with(['《', '「', '『', '【', '“', '‘', '（', '(', '['])
                || words.is_empty()
            {
                pending.get_or_insert(r.start);
            } else if let Some(last) = words.last_mut() {
                last.end = r.end;
            }
            continue;
        }
        if let Some(start) = pending.take() {
            r.start = start;
        }
        words.push(r);
    }
    if let Some(start) = pending {
        words.push(start..chars.len());
    }
    if words.is_empty() && !text.trim().is_empty() {
        words.push(0..chars.len());
    }

    // Respect a multi-character word explicitly timed as one unit. The
    // segmenter remains authoritative for single-character karaoke tracks.
    if line.words.len() > 1 && line.words.iter().any(|w| graphemes(w.2.trim()).len() > 1) {
        let mut source = Vec::new();
        let mut cursor = 0;
        for (_, _, word) in &line.words {
            let clean = word.trim();
            if clean.is_empty() {
                continue;
            }
            while cursor < chars.len() && blank(cursor) {
                cursor += 1;
            }
            let end = cursor + graphemes(clean).len();
            if end > chars.len() || &text[bytes(cursor..end)] != clean {
                break;
            }
            // Punctuation sometimes has a dedicated, silent time tag. In
            // that case preserve the segmenter's attached quote/comma.
            if clean.chars().all(timing::punctuation) {
                source.clear();
                break;
            }
            source.push(cursor..end);
            cursor = end;
        }
        if source.len() >= 2 && (cursor..chars.len()).all(blank) {
            words = source;
        }
    }
    if style != LyricStyle::Scatter {
        // Keep Japanese particles with the preceding word. A run of kana
        // after a verb stem should not become the oversized focal word.
        let mut joined: Vec<Range<usize>> = Vec::new();
        for word in words {
            let part = &text[bytes(word.clone())];
            let suffix = matches!(
                part,
                "の" | "は" | "も" | "に" | "を" | "と" | "が" | "へ" | "で" | "的" | "了" | "吗"
            ) || (part.chars().all(|ch| ('ぁ'..='ゟ').contains(&ch))
                && joined.last().is_some_and(|prev| {
                    !text[bytes(prev.clone())].ends_with(['の', 'は', 'に', 'が', 'と', 'を', 'も'])
                        && prev.len() <= 3
                }));
            if suffix
                && let Some(prev) = joined.last_mut()
                && prev.end == word.start
            {
                prev.end = word.end;
            } else {
                joined.push(word);
            }
        }
        words = joined;
    }
    // The two printed beats of a short sleeve title can be set at
    // different sizes when the source gives each its own timestamp.
    if style == LyricStyle::Album
        && chars.len() == 2
        && line.words.len() == 2
        && chars.iter().all(|r| {
            text[r.clone()]
                .chars()
                .all(|ch| matches!(ch,'一'..='鿿'|'ぁ'..='ヿ'))
        })
    {
        words = vec![0..1, 1..2];
    }
    let max_groups = match style {
        LyricStyle::Monet if chars.len() <= 3 => 1,
        LyricStyle::Monet if chars.len() <= 7 => 2,
        LyricStyle::Roma | LyricStyle::Album | LyricStyle::Mad | LyricStyle::Coast | LyricStyle::Orbit | LyricStyle::Journal if chars.len() <= 9 => 2,
        LyricStyle::Scatter => 8,
        LyricStyle::Inversion => 4,
        _ => {
            if chars.len() < 13 {
                3
            } else {
                4
            }
        }
    };
    // Prefer a pause or punctuation. Joining by the combined length keeps a
    // one-character particle with its neighbour while retaining sung times.
    // Bound joining work for malformed lyrics with a whole chapter on one line.
    if words.len() > 96 {
        words = words
            .chunks(words.len().div_ceil(max_groups))
            .map(|chunk| chunk[0].start..chunk[chunk.len() - 1].end)
            .collect();
    }
    while words.len() > max_groups {
        let mut join = 0;
        let mut cost = f64::INFINITY;
        for (i, pair) in words.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let pause = (times[b.start].start - times[a.end - 1].end).clamp(0., 0.65);
            let stop = if text[bytes(a.clone())].ends_with(['、', '，', ',', '。', '…', '！', '？'])
            {
                3.
            } else {
                0.
            };
            // A five-character line reads naturally as two plus three when
            // the segmenter permits it. Never split an explicitly timed word.
            let caesura = if style == LyricStyle::Monet && chars.len() == 5 && a.end == 2 {
                1.75
            } else {
                0.
            };
            let size = (b.end - a.start) as f64 + 5.5 * pause + stop + caesura;
            if size < cost {
                cost = size;
                join = i;
            }
        }
        words[join].end = words.remove(join + 1).end;
    }
    words
        .into_iter()
        .filter_map(|mut r| {
            while !r.is_empty() && blank(r.start) {
                r.start += 1;
            }
            while !r.is_empty() && blank(r.end - 1) {
                r.end -= 1;
            }
            (!r.is_empty()).then(|| Phrase {
                bytes: bytes(r.clone()),
                glyphs: times[r].to_vec(),
            })
        })
        .collect()
}

fn emphasis(phrases: &[Phrase], text: &str) -> usize {
    // Long vowels, a held final syllable or a deliberate pause carry more
    // weight than the raw character count of an English word.
    let score = |p: &Phrase| {
        let n = p.glyphs.len() as f64;
        let sustain = p.glyphs.iter().map(|g| g.end - g.start).fold(0., f64::max);
        let weak = matches!(
            &text[p.bytes.clone()],
            "的" | "了" | "和" | "と" | "の" | "は" | "を" | "a" | "the" | "and" | "to"
        );
        let weight = if weak {
            0.38
        } else if n > 7. {
            0.72
        } else {
            1.
        };
        (sustain + (p.end() - p.start()).max(0.) / n.sqrt()) * weight
    };
    phrases
        .iter()
        .enumerate()
        .max_by(|a, b| score(a.1).total_cmp(&score(b.1)))
        .map_or(0, |p| p.0)
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn center(self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
    #[cfg(test)]
    fn overlaps(self, b: Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }
}

fn zone(style: LyricStyle, shot: &Shot, line: usize, w: f32, h: f32) -> Rect {
    let count = shot.lines.len();
    let i = line - shot.lines.start;
    let flip = shot.motif % 2 == 1;
    if count == 1 {
        let offset: f32 = match shot.motif % 4 {
            0 => 0.03,
            1 => 0.20,
            2 => 0.115,
            _ => 0.06,
        };
        let wide = if style == LyricStyle::Scatter {
            0.825
        } else {
            0.76
        };
        return Rect {
            x: w * offset.min(0.98 - wide),
            y: h * 0.035,
            w: w * wide,
            h: h * 0.93,
        };
    }
    if count == 2 && w > h * 1.48 {
        let side = if flip { 1 - i } else { i };
        return Rect {
            x: w * (0.012 + 0.505 * side as f32),
            y: h * (0.017 + 0.32 * i as f32),
            w: w * 0.466,
            h: h * 0.65,
        };
    }
    let u = i as f32 / (count - 1) as f32;
    let lane = if flip { 1. - u } else { u };
    Rect {
        x: w * (0.028 + 0.288 * lane),
        y: h * ((i as f32 + 0.018) / count as f32),
        w: 0.656 * w,
        h: 0.964 * h / count as f32,
    }
}

#[derive(Clone, Copy, Debug)]
struct Placement {
    area: Rect,
    font: f32,
    angle: f32,
}

/// Positions are solved in type units. Fit one enclosing rectangle after the
/// layout pass so an unusually wide word cannot squeeze or cover its sibling.
fn arrange(
    style: LyricStyle,
    target: Rect,
    motif: usize,
    widths: &[f32],
    hero: usize,
) -> Vec<Placement> {
    let mut result: Vec<Placement> = Vec::with_capacity(widths.len());
    let n = widths.len();
    if n == 0 {
        return result;
    }
    let scattered = style == LyricStyle::Scatter;
    let bars = style == LyricStyle::Inversion;
    let compact = target.w > target.h * 2.65;
    let alternating = !scattered && n >= 2 && (compact || motif % 4 == 2 || motif % 4 == 3);
    let across = scattered || alternating;
    let flip = if motif % 2 == 0 { 1. } else { -1. };
    let phase = (motif as f32) * 1.65;
    let max = widths.iter().copied().fold(1., f32::max);
    for (i, &width) in widths.iter().enumerate() {
        let u = if n == 1 {
            0.5
        } else {
            i as f32 / (n - 1) as f32
        };
        let font = if i == hero {
            if scattered {
                1.29
            } else if bars {
                1.38
            } else {
                1.57
            }
        } else {
            0.94 + 0.09 * (phase + i as f32 * 2.17).cos()
        };
        let angle = if scattered {
            (phase + i as f32 * 1.49).sin() * 0.046
        } else if bars {
            flip * -0.066
        } else {
            0.
        };
        // Include stroke overshoot, entrance overscale and the outer corners
        // of the rotated glyph/label in collision checks.
        let tw = font * (width.max(0.42) + if bars { 0.54 } else { 0.14 });
        let th = font * if bars { 1.36 } else { 1.19 };
        let w = tw + angle.abs() * th;
        let h = th + angle.abs() * tw;
        let mut area = Rect { x: 0., y: 0., w, h };
        if across {
            let wave = match motif % 4 {
                0 => (i as f32 * 2.39 + 0.91).sin(),
                1 => (u * std::f32::consts::PI).sin() * 2. - 1.,
                2 => (u - 0.5) * 1.4 + if i % 2 == 0 { -0.30 } else { 0.30 },
                _ => ((u * 1.42 - 0.34) * std::f32::consts::PI).sin(),
            };
            area.y = wave * flip * (if scattered { 0.86 } else { 0.76 }) - h * 0.5;
            if let Some(last) = result.last() {
                area.x = last.area.x + last.area.w * 0.94 - w * 0.045;
                area.x = area.x.max(last.area.center()[0] + 0.24);
            }
            for prev in &result {
                if area.y < prev.area.y + prev.area.h + 0.09 && prev.area.y < area.y + h + 0.09 {
                    area.x = area.x.max(prev.area.x + prev.area.w + 0.14);
                }
            }
        } else {
            let shift = match motif % 4 {
                0 => u - 0.5,
                1 => {
                    if i % 2 == 0 {
                        -0.34
                    } else {
                        0.33
                    }
                }
                _ => 0.,
            };
            area.x = shift * flip * (1.46 + max * 0.56) - w * 0.5;
            area.y = result.last().map_or(0., |p| {
                p.area.y + p.area.h + if bars { 0.06 } else { 0.035 }
            });
        }
        result.push(Placement { area, font, angle });
    }
    let mut min = [f32::INFINITY; 2];
    let mut end = [f32::NEG_INFINITY; 2];
    for item in &result {
        let r = item.area;
        min[0] = min[0].min(r.x);
        min[1] = min[1].min(r.y);
        end[0] = end[0].max(r.x + r.w);
        end[1] = end[1].max(r.y + r.h);
    }
    let bw = end[0] - min[0];
    let bh = end[1] - min[1];
    let scale = (target.w / bw)
        .min(target.h / bh)
        .min(if scattered { 106. } else { 112. })
        * if bars { 0.968 } else { 0.89 };
    let x = target.x + (target.w - scale * bw) * if motif % 2 == 0 { 0.34 } else { 0.66 };
    let y = target.y + (target.h - scale * bh) * if motif % 3 == 0 { 0.34 } else { 0.57 };
    for item in &mut result {
        item.font *= scale;
        let r = &mut item.area;
        r.x = x + (r.x - min[0]) * scale;
        r.y = y + (r.y - min[1]) * scale;
        r.w *= scale;
        r.h *= scale;
    }
    let smallest = result.iter().map(|p| p.font).fold(f32::INFINITY, f32::min);
    if (2..=8).contains(&n) && smallest < (target.h * 0.10).clamp(14., 26.) {
        let rows = fit_rows(style, target, motif, widths, hero);
        if rows.iter().all(|p| p.font > smallest * 1.12) {
            return rows;
        }
    }
    result
}

/// A long verse may turn a single diagonal into unreadable type. With at
/// most eight phrases, the best 2–4 baselines can be found in <=128 trials.
/// The objective is to maximize the smallest face, keeping phrase order.
fn fit_rows(
    style: LyricStyle,
    target: Rect,
    motif: usize,
    widths: &[f32],
    hero: usize,
) -> Vec<Placement> {
    let n = widths.len();
    debug_assert!((2..=8).contains(&n));
    let bars = style == LyricStyle::Inversion;
    let gap = if bars { 0.32 } else { 0.36 };
    let pitch = if bars { 2.22 } else { 1.94 };
    let mut row_widths = [0.; 8];
    for (i, &w) in widths.iter().enumerate() {
        let em = if i == hero { 1.24 } else { 1. };
        row_widths[i] = em * (w.max(0.5) + if bars { 0.58 } else { 0.18 });
    }
    let extent = |row: Range<usize>| {
        gap * row.len().saturating_sub(1) as f32 + row_widths[row].iter().sum::<f32>()
    };
    // Mark the last word in each row. Do not split through a shaped word.
    let mut best_fit = 0_f32;
    let mut best_scale = 0_f32;
    let mut best = 0;
    for bits in 1usize..(1 << (n - 1)) {
        let rows = bits.count_ones() + 1;
        if rows > 4 {
            continue;
        }
        let mut start = 0;
        let mut longest = 0_f32;
        let mut shortest = f32::INFINITY;
        for end in 1..=n {
            if end == n || bits & (1 << (end - 1)) != 0 {
                let width = extent(start..end);
                longest = longest.max(width);
                shortest = shortest.min(width);
                start = end;
            }
        }
        let scale = (target.w / longest).min(target.h / (rows as f32 * pitch));
        let fit = scale * (0.92 + 0.08 * shortest / longest);
        if fit > best_fit {
            best_fit = fit;
            best_scale = scale;
            best = bits;
        }
    }
    let scale = best_scale.min(116.);
    let mut top = target.y + (target.h - (best.count_ones() + 1) as f32 * pitch * scale) * 0.50;
    let mut output = Vec::with_capacity(n);
    let mut start = 0;
    let mut shift = if motif % 2 == 0 { 0.17 } else { 0.83 };
    for end in 1..=n {
        if end != n && best & (1 << (end - 1)) == 0 {
            continue;
        }
        let mut left = target.x + (target.w - extent(start..end) * scale) * shift;
        for (index, &rw) in row_widths.iter().enumerate().take(end).skip(start) {
            let em = if index == hero { 1.24 } else { 1. };
            let w = scale * rw;
            let font = scale * em;
            let angle = if style == LyricStyle::Cut {
                0.
            } else {
                (0.21 / rw).min(0.054) * if (index + motif) % 2 == 0 { 1. } else { -1. }
            };
            let h = font * if bars { 1.37 } else { 1.18 } + w * angle.abs();
            let wiggle = if style == LyricStyle::Scatter {
                (index as f32 * 3.1 + 0.9).sin() * 0.11 * scale
            } else {
                0.
            };
            let area = Rect {
                x: left,
                y: top + (pitch * scale - h) * 0.5 + wiggle,
                w,
                h,
            };
            output.push(Placement { area, font, angle });
            left += w + gap * scale;
        }
        shift = 1. - shift;
        top += pitch * scale;
        start = end;
    }
    output
}

use super::{LyricDisplay, LyricStage, ease};
use gpui::{AnyElement, App, SharedString, Window, WrappedLine, div, prelude::*, px, rgb};
use std::{
    cell::{OnceCell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

mod director;
pub(crate) mod fonts;
mod monet;
#[cfg(windows)]
pub(crate) use monet::native::warm_monet_preview;
mod paint;
mod reels;
#[cfg(windows)]
pub(crate) use reels::native::reel_prepared;
mod timing;
mod letter_motion;
use timing::Letter;
#[cfg(all(test, windows))]
mod preview;

#[derive(Clone, Copy, PartialEq, Eq)]
struct PageKey {
    reduced: bool,
    song: u64,
    shot: usize,
    style: LyricStyle,
    font: LyricFont,
    plate: Option<u8>,
    width: u32,
    height: u32,
    dpi: u32,
}

struct Piece {
    line: usize,
    line_end: f64,
    vertical: bool,
    ordinal: usize,
    hero: bool,
    place: Placement,
    text: SharedString,
    letters: Vec<Letter>,
    width: f32,
    start: f64,
    end: f64,
}

impl Piece {
    fn letters(&self) -> &[Letter] {
        &self.letters
    }

    fn width(&self) -> f32 {
        self.width
    }

    fn front(&self, t: f64) -> f32 {
        let Some(letter) = self.letters.iter().find(|l| t < l.end) else {
            return 1.;
        };
        if t < self.start {
            return 0.;
        }
        let f = ((t - letter.start) / (letter.end - letter.start).max(0.001)).clamp(0., 1.);
        (0.5 + (letter.x + letter.width * (f as f32 - 0.5)) / self.width.max(0.01)).clamp(0., 1.)
    }
}

struct Page {
    #[cfg(all(windows, feature = "cinema-preview"))]
    inscription: OnceCell<paint::typespace::Verse>,
    #[cfg(feature = "cinema-preview")]
    cue: Option<reels::staging::Cue>,
    cuts: Vec<director::Cut>,
    lines: Range<usize>,
    pieces: Vec<Piece>,
    motif: usize,
    start: f64,
    end: f64,
}

// Framing is evaluated after typography so a long bilingual verse keeps its
// safe area. The same transform feeds the type, its hitboxes and shader mask.
fn frame_line(frame: &mut director::Frame, page: &Page, shot: crate::lyric_workshop::Framing, w: f32, h: f32) {
    use crate::lyric_workshop::Framing;
    let Some(mut bounds) = page.pieces.first().map(|p| p.place.area) else { return; };
    for item in &page.pieces[1..] {
        let r = item.place.area;
        let x1 = (bounds.x + bounds.w).max(r.x + r.w);
        let y1 = (bounds.y + bounds.h).max(r.y + r.h);
        bounds.x = bounds.x.min(r.x);
        bounds.y = bounds.y.min(r.y);
        bounds.w = x1 - bounds.x;
        bounds.h = y1 - bounds.y;
    }
    let (x, scale) = match shot {
        Framing::Wide => (0.5, 0.75),
        Framing::Close => (0.5, 1.25),
        Framing::Left => (0.31, 0.92),
        Framing::Right => (0.69, 0.92),
    };
    let body = (frame.bottom - frame.top).max(1.);
    let mid_y = bounds.y + bounds.h * 0.5;
    let y = frame.point(bounds.x, mid_y)[1];
    frame.zoom = (frame.zoom * scale)
        .min(0.88 * w / bounds.w.max(1.))
        .min(0.90 * body / bounds.h.max(1.));
    let half = bounds.w * frame.zoom * 0.5;
    let height = bounds.h * frame.zoom * 0.5;
    let cx = (w*x).clamp(half + 0.04*w, 0.96*w - half);
    let cy = y.clamp(frame.top + height, frame.top + body - height);
    frame.left = cx - frame.zoom * (bounds.x + bounds.w * 0.5);
    frame.water = cy - frame.zoom * (mid_y - frame.baseline);
    if let Some(take) = frame.take.as_mut() {
        let pos = cx/w;
        take.words = [if take.flip {1.-pos} else {pos}, cy/h, half/w, height/h];
        take.glint = [pos, cy/h];
    }
}

#[derive(Default)]
pub(super) struct Cache {
    #[cfg(all(windows, feature = "cinema-preview"))]
    orbit: OnceCell<paint::typespace::score::Arrangement>,
    music: Option<crate::music_map::SyncMap>,
    transport: reels::Transport,
    shots: OnceCell<Vec<Shot>>,
    direction: RefCell<Option<Rc<director::Score>>>,
    wrap: RefCell<super::ClassicWrap>,
    pages: RefCell<VecDeque<(PageKey, Rc<Page>)>>,
}

/// Vertical composition suits short, unpunctuated CJK; Latin runs need their
/// own horizontal baselines, and horizontal punctuation needs vertical forms.
fn stacked(style: LyricStyle, shot: &Shot, text: &str) -> bool {
    matches!(style,LyricStyle::Cut|LyricStyle::Monet)
        && shot.lines.len() == 1
        && ((style == LyricStyle::Monet && (2..=7).contains(&text.chars().count()))
            || (matches!(shot.motif, 3 | 6) && (4..=16).contains(&text.chars().count())))
        && text.chars().all(|c| matches!(c, '々'|'ぁ'..='ゟ'|'ァ'..='ヺ'|'一'..='鿿'|'\u{3400}'..='\u{4dbf}'|'\u{20000}'..='\u{2fa1f}'))
}

/// Staggered columns run top to bottom, advancing from the right edge. A
/// fixed pitch makes each character upright, including kana and combining marks.
fn columns(r: Rect, lengths: &[f32], hero: usize, motif: usize) -> Vec<Placement> {
    let n = lengths.len();
    let mut placed = Vec::with_capacity(n);
    let mut widest = 0_f32;
    let mut total = 0_f32;
    for (i, &length) in lengths.iter().enumerate() {
        let font = if i == hero {
            1.52
        } else if i % 2 == 0 {
            1.
        } else {
            0.84
        };
        let w = 1.3 * font;
        let h = length * font * 1.205;
        let area = Rect {
            x: total,
            y: 0.,
            w,
            h,
        };
        total += w + if i + 1 < n { 0.39 } else { 0. };
        widest = widest.max(h);
        placed.push(Placement {
            area,
            font,
            angle: 0.,
        });
    }
    let scale = (r.h / widest.max(1.)).min(r.w / total.max(1.)).min(130.);
    let right = r.x + r.w - (r.w - total * scale) * if motif % 2 == 1 { 0.22 } else { 0.67 };
    for (i, p) in placed.iter_mut().enumerate() {
        let current = &mut p.area;
        p.font *= scale;
        current.w *= scale;
        current.h *= scale;
        current.x = right - current.x * scale - current.w;
        let offset = if n == 1 {
            0.5
        } else {
            i as f32 / (n - 1) as f32
        };
        current.y = r.y + (r.h - current.h) * (0.06 + offset * 0.88);
    }
    placed
}

const WATERLINE: f32 = 0.586;
const BRIDGE: f32 = 0.54;

/// The mirror shares one waterline, the string scene one bridge. Long verses
/// break between words, never inside a lyric or a shaped glyph cluster.
fn on_line(
    style: LyricStyle,
    w: f32,
    h: f32,
    widths: &[f32],
    hero: usize,
    motif: usize,
) -> Vec<Placement> {
    if widths.is_empty() {
        return vec![];
    }
    let mirror = style == LyricStyle::Mirror;
    let gap = if mirror { 0.24 } else { 0.48 };
    let max_width = w * 0.79;
    let mut batch = Vec::with_capacity(widths.len());
    for (i, &width) in widths.iter().enumerate() {
        let f = if i == hero {
            if mirror { 1.28 } else { 1.21 }
        } else {
            1.
        };
        let area = Rect {
            x: 0.,
            y: 0.,
            w: (width.max(0.5) + 0.10) * f,
            h: 1.2 * f,
        };
        batch.push(Placement {
            area,
            font: f,
            angle: 0.,
        });
    }
    let row_w = |slice: &[Placement]| {
        slice.iter().map(|p| p.area.w).sum::<f32>() + gap * slice.len().saturating_sub(1) as f32
    };
    let len = row_w(&batch);
    let mut split = batch.len();
    let mut longest = len;
    if len > 16. && max_width / len < (h * 0.12).min(44.) {
        for k in 1..batch.len() {
            let candidate = row_w(&batch[..k]).max(row_w(&batch[k..]));
            if candidate < longest {
                longest = candidate;
                split = k;
            }
        }
    }
    let two = split < batch.len();
    let scale = (max_width / longest)
        .min(h * if two { 0.151 } else { 0.221 })
        .min(142.);
    let phase = match motif % 4 {
        0 => 0.2,
        1 => 0.84,
        2 => 0.46,
        _ => 0.63,
    };
    let (one, two_rows) = batch.split_at_mut(split);
    let base = if mirror { WATERLINE } else { BRIDGE };
    for (row, items) in [one, two_rows].into_iter().enumerate() {
        let bottom = base * h - if two && row == 0 { 1.62 * scale } else { 0. };
        let mut left = w * 0.105
            + (max_width - row_w(items) * scale) * if row == 0 { phase } else { 1. - phase };
        for p in items {
            p.font *= scale;
            let r = &mut p.area;
            r.w *= scale;
            r.h *= scale;
            r.x = left;
            r.y = bottom - r.h;
            left += r.w + gap * scale;
        }
    }
    batch
}

impl Cache {
    #[cfg(all(windows, feature = "cinema-preview"))]
    fn arrangement(&self, lines: &[LoadedLine]) -> &paint::typespace::score::Arrangement {
        self.orbit.get_or_init(|| paint::typespace::score::Arrangement::compile(lines, self.music.as_ref()))
    }

    fn shot(&self, lines: &[LoadedLine], index: usize, style: LyricStyle, song: u64) -> Shot {
        #[cfg(all(windows, feature = "cinema-preview"))]
        if paint::typespace::enabled(style) {
            return Shot { lines: index..index+1, motif: 0 };
        }
        let shots = self.shots.get_or_init(|| score(lines));
        let pattern = |i: usize| ((song.rotate_right((i % 64) as u32) ^ (song >> 32)) & 7) as usize;
        if style.directed() || style == LyricStyle::Strings {
            Shot {
                lines: index..index + 1,
                motif: (shots[0].motif
                    + index * 3
                    + pattern(index)
                    + match style {
                        LyricStyle::Monet => 3,
                        LyricStyle::Album => 5,
                        _ => 0,
                    })
                    % 8,
            }
        } else {
            let mut shot = shots[index].clone();
            shot.motif = (shot.motif + pattern(shot.lines.start)) % 8;
            shot
        }
    }

    // Keep the same safe area across all the lines in a shared shot.
    // Reuse GPUI's real line breaks instead of counting bytes or characters.
    fn caption_space(
        &self,
        window: &Window,
        lines: &[LoadedLine],
        shot: &Shot,
        display: LyricDisplay,
        w: f32,
        h: f32,
        minimum: usize,
    ) -> (f32, f32, f32) {
        let size = (w * 0.021).min(h * 0.072).clamp(11., 19.);
        let mut rows = minimum;
        let mut harmony = false;
        let mut wrap = self.wrap.borrow_mut();
        let mut measure = shot.lines.clone();
        #[cfg(all(windows, feature = "cinema-preview"))]
        if display.style == LyricStyle::Journal {
            // A moving view can cross several sheets. Keep the page pitch
            // constant even when the next line drops a translation. Each
            // subtitle field below is clamped to two lines.
            rows = minimum * 2;
            harmony = self.arrangement(lines).journal_harmony(lines);
            measure = 0..0;
        }
        for i in measure {
            let line = &lines[i];
            harmony |= !line.background.is_empty();
            let fields = [
                line.translation.as_deref().filter(|_| display.translation),
                line.romanization
                    .as_deref()
                    .filter(|_| display.romanization),
            ];
            let mut count = 0;
            for (k, text) in fields.into_iter().enumerate() {
                let Some(text) = text.filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                let run = window.text_style().to_run(text.len());
                count += wrap.rows(
                    i * 2 + k,
                    &text.to_owned().into(),
                    run,
                    px(size),
                    px(w),
                    window,
                ) as usize;
            }
            rows = rows.max(count);
        }
        let top = if harmony && !display.reduced {
            (h * 0.27).min(39.)
        } else {
            0.
        };
        let size = size.min((h * 0.34 / (1.33 * rows.max(1) as f32)).max(10.));
        let margin = (rows as f32 * size * 1.38 + h * 0.043).min(h * 0.48);
        (size, top, (h - margin - top).max(1.))
    }
    fn page(
        &self,
        window: &Window,
        lines: &[LoadedLine],
        index: usize,
        style: LyricStyle,
        font: LyricFont,
        reduced: bool,
        w: f32,
        h: f32,
        song: u64,
        score: Option<&director::Score>,
    ) -> Rc<Page> {
        let shot = self.shot(lines, index, style, song);
        let film = if reels::enabled(style) {
            let slot = reels::cache_slot(style);
            score.map(|s| s.films[slot].get_or_init(|| {
                reels::Sequence::with_transport(lines, style, s.seed, self.music.as_ref(), self.transport)
            }))
        } else {
            None
        };
        let plate = if style.uses_rhythm() || (style == LyricStyle::Roma && !reduced) {
            film.and_then(|film| film.plate(lines[index].start))
        } else {
            None
        };
        let plate = if style == LyricStyle::Coast {
            reels::Sequence::coastal_plate(plate)
        } else {
            plate
        };
        let requested_font = font;
        let font = if style == LyricStyle::Mad && font == LyricFont::Auto
            && reels::Sequence::handwritten_plate(plate)
        {
            LyricFont::Marker
        } else {
            font
        };
        let shared_line = matches!(style, LyricStyle::Mirror | LyricStyle::Strings);
        let key = PageKey {
            reduced,
            song,
            shot: shot.lines.start,
            style,
            font: requested_font,
            plate,
            width: w.to_bits(),
            height: h.to_bits(),
            dpi: window.scale_factor().to_bits(),
        };
        let mut cache = self.pages.borrow_mut();
        if let Some((_, page)) = cache.iter().find(|(k, _)| *k == key) {
            return page.clone();
        }
        // Typography scenes share measurement and shaping with the other
        // stages, but have their own score and never need painted plates.
        #[cfg(all(windows, feature = "cinema-preview"))]
        let font = if paint::typespace::enabled(style) && font == LyricFont::Auto
            && self.arrangement(lines).cues[index].day
        {
            LyricFont::Display
        } else {
            font
        };
        #[cfg(feature = "cinema-preview")]
        let cue = film.and_then(|film| film.blocking(shot.lines.start))
            .or_else(|| reels::staging::Cue::for_line(style, &lines[shot.lines.start]))
            .map(|c| c.fit(&lines[shot.lines.start], w / h.max(1.), reduced,
                || timing::advances(window, &lines[shot.lines.start].text, style, font)));
        let mut pieces = Vec::new();
        for line_ix in shot.lines.clone() {
            let line = &lines[line_ix];
            // Folia inserts a six-dot line in long gaps. An art scene uses
            // this interval for the unlettered instrumental shot.
            if style.has_performance() && line.text == folia_core::INTERLUDE_TEXT {
                continue;
            }
            #[cfg(feature = "cinema-preview")]
            let phrases = cue.map_or_else(|| split(line, style), |c| c.phrases(line));
            #[cfg(not(feature = "cinema-preview"))]
            let phrases = split(line, style);
            let focus = if reels::Sequence::final_phrase(style, plate) && phrases.len() == 2 {
                1
            } else {
                emphasis(&phrases, &line.text)
            };
            let zone = zone(style, &shot, line_ix, w, h);
            let on_wind = cfg!(windows)
                && style == LyricStyle::Monet
                && phrases.len() <= 2
                && line.text.chars().count() <= 9
                && score.is_some_and(|s| {
                    let garden = s
                        .garden
                        .get_or_init(|| monet::Sequence::compile(lines, s.seed));
                    garden.wind_at(line.start, s.seed)
                });
            let standing = cfg!(feature="mad-studies") && style == LyricStyle::Mad && plate==Some(9)
                && line.text.chars().count()<=12 && line.text.chars().all(timing::cjk);
            let vertical = standing || (!on_wind && stacked(style, &shot, &line.text) && zone.h * 3.85 >= zone.w);
            #[cfg(feature = "cinema-preview")]
            let vertical = cue.map_or(vertical, |c| c.vertical());
            let probe = fonts::probe(&line.text);
            let palette: [OnceCell<gpui::TextStyle>; 4] = std::array::from_fn(|_| OnceCell::new());
            let texts: Vec<SharedString> = phrases
                .iter()
                .map(|p| line.text[p.bytes.clone()].replace(['\r', '\n'], " ").into())
                .collect();
            let faces = texts
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    let latin = text.is_ascii();
                    let hero = i == focus;
                    let slot = usize::from(hero) + 2 * usize::from(latin);
                    palette[slot]
                        .get_or_init(|| fonts::typeface(window, style, font, hero, &probe, latin))
                })
                .collect::<Vec<_>>();
            let mut plans: Vec<_> = texts
                .iter()
                .enumerate()
                .map(|(i, text)| timing::tracked(text, style, i == focus))
                .collect();
            for (i, plan) in plans.iter_mut().enumerate() {
                // The line itself carries the gesture in these two films.
                // Keep the shaped text on a stable baseline throughout.
                #[cfg(feature = "cinema-preview")]
                if cue.is_some_and(|c| !c.solo()) {
                    continue;
                }
                #[cfg(all(windows, feature = "cinema-preview"))]
                if paint::typespace::enabled(style) {
                    continue;
                }
                let automatic = requested_font == LyricFont::Auto;
                if style == LyricStyle::Roma {
                    timing::carve(&texts[i], plan, &phrases[i].glyphs, i == focus);
                } else if style.has_performance() {
                    let direction = timing::Direction {
                        style, plate, automatic, vertical, reduced, hero: i == focus,
                        long_line: phrases.len() >= 3,
                        seed: song.rotate_left(17) ^ (line_ix as u64 * 37 + i as u64),
                    };
                    direction.apply(window, &texts[i], plan, &phrases[i].glyphs, &probe);
                }
            }
            let widths = texts
                .iter()
                .enumerate()
                .map(|(i, text)| {
                    if vertical {
                        return phrases[i].glyphs.len() as f32;
                    }
                    timing::measure(window, text, &plans[i], faces[i])
                })
                .collect::<Vec<_>>();
            let layout = if vertical {
                columns(zone, &widths, focus, shot.motif)
            } else if reels::enabled(style) {
                let normal = || reels::layout(style, zone, &widths, focus, shot.motif, plate);
                #[cfg(feature = "cinema-preview")]
                let placed = cue.and_then(|c| c.pair(zone, &widths)).unwrap_or_else(normal);
                #[cfg(not(feature = "cinema-preview"))]
                let placed = normal();
                placed
            } else if on_wind {
                monet::on_wind(zone, &widths)
            } else if shared_line {
                on_line(style, w, h, &widths, focus, shot.motif)
            } else {
                arrange(style, zone, shot.motif, &widths, focus)
            };
            for (i, ((phrase, text), place)) in
                phrases.into_iter().zip(texts).zip(layout).enumerate()
            {
                let mut add = |text: SharedString,
                               place: Placement,
                               times: &[GraphemeTiming],
                               plan: &[timing::Unit]| {
                    if let Some((letters, width)) = timing::shape(
                        window,
                        &text,
                        plan,
                        faces[i],
                        place.font,
                        times,
                        style.directed(),
                    ) {
                        pieces.push(Piece {
                            line: line_ix,
                            line_end: line.end,
                            ordinal: i,
                            vertical,
                            hero: i == focus,
                            place,
                            text,
                            width,
                            start: letters[0].start,
                            end: letters.last().unwrap().end,
                            letters,
                        });
                    }
                };
                if vertical {
                    let pitch = place.area.h / phrase.glyphs.len() as f32;
                    for (j, r) in graphemes(&text).into_iter().enumerate() {
                        let mut cell = place;
                        cell.area.y += pitch * j as f32;
                        cell.area.h = pitch;
                        let unit = plans[i].get_mut(j)
                            .map(|u| u.vertical_cell(r.len()))
                            .unwrap_or_else(|| timing::Unit::single(r.len()));
                        add(
                            text[r].to_owned().into(),
                            cell,
                            &phrase.glyphs[j..=j],
                            &[unit],
                        );
                    }
                } else {
                    add(text, place, &phrase.glyphs, &plans[i]);
                }
            }
        }
        let page = Rc::new(Page {
            #[cfg(all(windows, feature = "cinema-preview"))]
            inscription: OnceCell::new(),
            #[cfg(feature = "cinema-preview")]
            cue,
            cuts: score.map_or_else(Vec::new, |s| s.edit(index, &pieces, style)),
            lines: shot.lines.clone(),
            pieces,
            motif: shot.motif,
            start: lines[shot.lines.start].start,
            end: lines
                .get(shot.lines.end)
                .map_or(lines[shot.lines.end - 1].end, |l| l.start),
        });
        // The outgoing frame stays resident during a cut, never the entire song.
        #[cfg(all(windows, feature = "cinema-preview"))]
        let keep = if paint::typespace::enabled(style) { 6 } else { 2 };
        #[cfg(not(all(windows, feature = "cinema-preview")))]
        let keep = 2;
        cache.truncate(keep);
        cache.push_front((key, page.clone()));
        page
    }
}

/// Section changes are evaluated from song time, even after a seek. The
/// edit straddles the first syllable, so a 100 ms word is still readable.
fn crossing(
    lines: &[LoadedLine],
    shot: &Range<usize>,
    t: f64,
    style: LyricStyle,
) -> Option<(usize, f32)> {
    let seconds: f64 = match style {
        LyricStyle::Cut => 0.175,
        LyricStyle::Inversion => 0.15,
        LyricStyle::Mirror => 0.36,
        _ => 0.27,
    };
    for at in [shot.start, shot.end] {
        if at == 0 || at >= lines.len() {
            continue;
        }
        let start = lines[at].start;
        let earlier = start - lines[at - 1].start;
        let later = lines
            .get(at + 1)
            .map_or(duration(&lines[at]), |l| l.start - start);
        if earlier <= 0. || later <= 0. || start - lines[at - 1].end > 2.8 {
            continue;
        }
        let span = seconds.min(0.47 * earlier.min(later));
        let p = (t - start) / span + 0.68;
        if p > 0. && p < 1. {
            return Some((at, p as f32));
        }
    }
    None
}

fn vocal_visibility(lines: &[LoadedLine], range: &Range<usize>, now: f64) -> f32 {
    let first = &lines[range.start];
    let last = &lines[range.end - 1];
    let intro = range.start == 0 || first.start - lines[range.start - 1].end > 2.8;
    let long_gap = lines
        .get(range.end)
        .is_none_or(|next| next.start - last.end > 2.8);
    let a = if intro {
        ease((now - first.start + 0.79) / 0.56)
    } else {
        1.
    };
    let b = if long_gap {
        1. - ease((now - last.end - 0.48) / 0.54)
    } else {
        1.
    };
    a * b
}

impl LyricDisplay {
    pub(crate) fn instrumental(self, w: f32, h: f32, now: f64, duration: f64, music: Option<&crate::music_map::MusicMap>) -> AnyElement {
        self.for_performance().render_instrumental(w, h, now, duration, music)
    }

    fn render_instrumental(self, w: f32, h: f32, now: f64, duration: f64, music: Option<&crate::music_map::MusicMap>) -> AnyElement {
        debug_assert!(self.style.has_performance());
        #[cfg(all(windows, feature = "cinema-preview"))]
        if paint::typespace::enabled(self.style) {
            return paint::typespace::instrumental(self, w, h, now, music);
        }
        let mut frame = director::Frame::instrumental(self.song_id, now, h, self.reduced);
        if reels::enabled(self.style) {
            frame.shot.bridge = None;
            frame.take = Some(reels::Take::instrumental(
                self.style, frame.shot.seed, now, self.reduced, duration, music,
            ));
        }
        if cfg!(windows) && self.style == LyricStyle::Monet {
            frame.shot.bridge = None;
            frame.garden = Some(monet::Garden::instrumental(self.song_id, now, self.reduced));
        }
        let inks =
            paint::Inks::new(self.style, self.album[2]).album(self.style, self.album, self.song_id);
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let mut scene =
                    paint::Canvas::new(bounds.origin, w, h, window, cx, inks, now, self);
                scene.gallery(&[], frame);
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

impl LyricStage {
    pub(crate) fn attach_transport(&mut self, duration: f64, offset_ms: i32) {
        // A pending decoder/seek may temporarily report zero. Keep the
        // known length of this stage until an actual replacement arrives.
        let transport = reels::Transport {
            duration: if duration.is_finite() && duration > 0. {
                duration
            } else {
                self.studio.transport.duration
            },
            offset: f64::from(offset_ms) / 1000.,
        };
        if self.studio.transport == transport {
            return;
        }
        self.studio.transport = transport;
        self.studio.direction.get_mut().take();
        self.studio.pages.get_mut().retain(|(key, _)| {
            !matches!(key.style, LyricStyle::Coast | LyricStyle::Roma)
        });
    }

    pub(crate) fn attach_music(&mut self, map: &std::sync::Arc<crate::music_map::MusicMap>, offset_ms: i32) {
        let offset = f64::from(offset_ms) / 1000.;
        if self.studio.music.as_ref().is_some_and(|m|
            std::sync::Arc::ptr_eq(&m.map, map) && m.offset == offset) {
            return;
        }
        self.studio.music = Some(crate::music_map::SyncMap { map: map.clone(), offset });
        #[cfg(all(windows, feature = "cinema-preview"))]
        self.studio.orbit.take();
        self.studio.direction.get_mut().take();
        self.studio.pages.get_mut().retain(|(key, _)| !key.style.uses_rhythm() && key.style != LyricStyle::Roma);
    }

    pub(super) fn render_kinetic(
        &self,
        window: &Window,
        accent: u32,
        w: f32,
        h: f32,
        time: f64,
        display: LyricDisplay,
        seek: impl Fn(f64, &mut Window, &mut App) + Clone + 'static,
    ) -> AnyElement {
        let mut stage = div().relative().size_full().overflow_hidden();
        let lines = &self.lyrics.lines;
        if lines.is_empty() || w <= 1. || h <= 1. {
            return stage.into_any_element();
        }
        let active = self.lyrics.active(time).unwrap_or(0);
        let line = &lines[active];
        let captions = [
            line.translation.as_deref().filter(|_| display.translation),
            line.romanization
                .as_deref()
                .filter(|_| display.romanization),
        ];
        let mut display = display;
        if display.style.has_performance() && display.style != LyricStyle::Journal {
            display.translation &= captions[0].is_some_and(|s| !s.trim().is_empty());
            display.romanization &= captions[1].is_some_and(|s| !s.trim().is_empty());
        }
        let caption_rows = usize::from(display.translation && self.has_translation)
            + usize::from(display.romanization && self.has_romanization);
        let style = display.style;
        let directed = style.directed();
        #[cfg(all(windows, feature = "cinema-preview"))]
        let use_film_score = directed && !paint::typespace::enabled(style);
        #[cfg(not(all(windows, feature = "cinema-preview")))]
        let use_film_score = directed;
        let direction = use_film_score.then(|| {
            let mut cached = self.studio.direction.borrow_mut();
            if let Some(score) = cached.as_ref().filter(|s| s.id == display.song_id) {
                return score.clone();
            }
            let score = Rc::new(director::Score::compile(lines, display.song_id));
            *cached = Some(score.clone());
            score
        });
        let (north, south) = if directed {
            (
                display.safe_edges.0.min(h * 0.25),
                display.safe_edges.1.min(h * 0.27),
            )
        } else {
            (0., 0.)
        };
        let shot = self.studio.shot(lines, active, style, display.song_id);
        let (sub, top, body) = self.studio.caption_space(
            window,
            lines,
            &shot,
            display,
            w,
            h - north - south,
            caption_rows,
        );
        let top = top + north;
        let page_at = |idx| {
            self.studio.page(
                window,
                lines,
                idx,
                style,
                display.font,
                display.reduced,
                w,
                body,
                display.song_id,
                direction.as_deref(),
            )
        };
        #[cfg(all(windows, feature = "cinema-preview"))]
        if paint::typespace::enabled(style) {
            let start = active.saturating_sub(2);
            let pages = (start..(active + 3).min(lines.len())).map(page_at).collect();
            let view = paint::typespace::View::new(
                pages, start, active, lines, [w, h, top, body], time, display,
                self.studio.arrangement(lines), self.studio.music.as_ref(),
            );
            let visibility = view.caption_alpha();
            let mut screen = view.render(display, seek);
            if !display.reduced
                && let Some(harmony) = super::active_harmony(lines, Some(active), time)
            {
                let palette = style.paired_backdrop().lyric_palette(forma_ui::ControlPalette::DARK);
                screen = screen.child(
                    div().absolute().top(px(north)).left_0().right_0()
                        .child(super::render_harmony_pill(harmony, time, palette)),
                );
            }
            if caption_rows > 0 && visibility > 0. {
                screen = screen.child(
                    div().absolute().left_0().right_0().bottom(px(south + h * 0.017))
                        .opacity(visibility).text_center().text_color(rgb(if style == LyricStyle::Journal { 0x36495c } else { 0xe1f1fc })).text_size(px(sub))
                        .line_height(px(sub * 1.29))
                        .children(captions.into_iter().flatten().map(|text| div().line_clamp(2).child(text.to_owned()))),
                );
            }
            return screen.into_any_element();
        }
        let page = page_at(active);
        let mut camera = direction.as_ref().map(|score| {
            let mut shot = score.sample(active, &page, time, display.reduced, display.word_reveal);
            if reels::enabled(style) {
                let i = reels::cache_slot(style);
                let sequence = score.films[i].get_or_init(|| {
                    reels::Sequence::with_transport(
                        lines, style, shot.seed, self.studio.music.as_ref(), self.studio.transport,
                    )
                });
                let mut frame =
                    sequence.frame(style, shot, &page, time, display.visual.amplitude(display.reduced), w, h, top, body);
                if caption_rows > 0
                    && let Some(take) = frame.take.as_mut()
                {
                    let light =
                        take.light_ground(style, reels::Pigments::from_cover(display.album));
                    take.caption = (top + body) / h * if light { 1. } else { -1. };
                }
                return frame;
            }
            if cfg!(windows) && style == LyricStyle::Monet {
                let garden = score
                    .garden
                    .get_or_init(|| monet::Sequence::compile(lines, shot.seed));
                let mut frame = garden.frame(shot, &page, time, display.reduced, w, top, body);
                if caption_rows > 0
                    && let Some(ref mut art) = frame.garden
                {
                    let width = captions
                        .iter()
                        .flatten()
                        .map(|s| {
                            s.chars()
                                .map(|c| if c.is_ascii() { 0.57 } else { 1. })
                                .sum::<f32>()
                                * sub
                        })
                        .fold(0., f32::max)
                        .min(w);
                    let height = (h - south - top - body - 0.032 * h).max(sub * 1.29);
                    art.caption = [
                        1. - (south + h * 0.017 + height * 0.5) / h,
                        (width * 0.54 + sub) / h,
                        height / h,
                        frame.shot.vocal,
                    ];
                }
                return frame;
            }
            if !display.reduced && style != LyricStyle::Mirror {
                shot.bridge = score.bridge(lines, active, time, style).or(shot.bridge);
            }
            if style == LyricStyle::Mirror {
                director::Frame::compose(shot, &page, w, top, body)
            } else {
                director::Frame::gallery(shot, &page, w, top, body, style)
            }
        });
        if !display.reduced && let Some(frame) = camera.as_mut()
            && let Some(shot) = lines[active].framing
        {
            frame_line(frame, &page, shot, w, h);
        }
        let edit = if directed || display.reduced {
            None
        } else {
            crossing(lines, &page.lines, time, style).map(|(i, t)| (page_at(i - 1), page_at(i), t))
        };
        let visible = if let Some(frame) = camera {
            frame.shot.vocal
        } else if display.reduced {
            1.
        } else {
            vocal_visibility(lines, &page.lines, time)
        };
        let paint_h = if directed { h } else { body };
        let current = page.clone();
        let inks = paint::Inks::new(style, accent).album(style, display.album, display.song_id);
        stage = stage.child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let mut scene = paint::Canvas::new(
                        bounds.origin,
                        w,
                        paint_h,
                        window,
                        cx,
                        inks,
                        time,
                        display,
                    );
                    if let Some(frame) = camera {
                        if style == LyricStyle::Mirror {
                            scene.tide(&current, frame);
                        } else {
                            scene.gallery(&current.pieces, frame);
                        }
                    } else if let Some((outgoing, incoming, p)) = edit.as_ref() {
                        scene.transition(outgoing, incoming, *p);
                    } else {
                        scene.page(&current, active, visible, false);
                    }
                },
            )
            .absolute()
            .left_0()
            .top(px(if directed { 0. } else { top }))
            .w(px(w))
            .h(px(paint_h)),
        );
        if !directed && visible < 1. && !display.reduced {
            let t = super::interlude_progress(lines, self.lyrics.active(time), time).unwrap_or(0.5);
            stage = stage.child(
                super::interlude_dots(style.inks().2, t, time, display.audio_energy.0, body * 0.49)
                    .left(px(w * 0.5 - 19.))
                    .opacity(1. - visible),
            );
        }
        let mut skip = camera
            .filter(|_| style.has_performance())
            .and_then(|f| f.shot.focus)
            .unwrap_or(0);
        for (k, item) in page.pieces.iter().enumerate() {
            let first = skip.min(item.letters.len());
            skip -= first;
            if first == item.letters.len() || visible <= 0.4
                || camera.is_some_and(|f| f.shot.bridge.is_some_and(|b| !b.incoming && b.coverage() >= 0.65))
                || (!display.reduced && display.word_reveal && item.letters[first].enter(time) <= 0.1)
            { continue; }
            // For film scenes use each painted cluster, including the moving
            // carriage and the inclined baseline on the Roman steps. Invisible
            // syllables must not intercept a click intended for the player.
            if let Some(frame) = camera.filter(|f| f.take.is_some() || style == LyricStyle::Monet) {
                for (i,g) in item.letters().iter().enumerate().skip(first) {
                    let pose = letter_motion::Pose::at(item, g, frame, display, time);
                    let Some(r) = pose.target(item, g, frame, w) else { continue; };
                    #[cfg(feature = "cinema-preview")]
                    let r = if let Some(take) = frame.take.filter(|s| s.scene.is_some()) {
                        if frame.shot.vocal <= 0.10 { continue; }
                        let Some(active) = reels::veil::target(style, take, w, h, r) else { continue; };
                        active
                    } else { r };
                    let target = g.start;
                    let seek = seek.clone();
                    stage = stage.child(
                        div().id(gpui::ElementId::named_usize("kinetic-letter", k * 65536 + i))
                            .absolute().left(px(r.x)).top(px(r.y)).w(px(r.w)).h(px(r.h))
                            .role(gpui::Role::Button).aria_label(g.shape.text.clone())
                            .cursor_pointer()
                            .on_mouse_down(gpui::MouseButton::Left, |_,_,cx| cx.stop_propagation())
                            .on_click(move |_, win, cx| {
                                cx.stop_propagation();
                                seek(target, win, cx);
                            }),
                    );
                }
                continue;
            }
            let mut r = item.place.area;
            if let Some(frame) = camera {
                let Some(projected) = frame.target(r, w) else {
                    continue;
                };
                r = projected;
            } else {
                r.y += top;
            }
            let label = item.text.clone();
            let seek = seek.clone();
            let target = item.start;
            stage = stage.child(
                div()
                    .id(gpui::ElementId::named_usize("kinetic-word", k))
                    .absolute()
                    .left(px(r.x))
                    .top(px(r.y))
                    .w(px(r.w))
                    .h(px(r.h))
                    .role(gpui::Role::Button)
                    .aria_label(label)
                    .cursor_pointer()
                    .on_click(move |_, win, cx| {
                        cx.stop_propagation();
                        seek(target, win, cx);
                    }),
            );
        }
        let mut footer = div()
            .opacity(visible)
            .absolute()
            .bottom(px(south + h * 0.017))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.));
        for text in captions
            .into_iter()
            .flatten()
            .filter(|s| !s.trim().is_empty())
        {
            let typeset = |tone| {
                div()
                    .w_full()
                    .text_center()
                    .text_color(tone)
                    .line_clamp(2)
                    .line_height(px(sub * 1.29))
                    .text_size(px(sub))
                    .child(text.to_owned())
            };
            if let Some(take) = camera.and_then(|f| f.take) {
                footer = footer.child(typeset(gpui::Hsla::from(rgb(if take.caption > 0. {
                    0x111114
                } else {
                    0xfff9e9
                }))));
            } else if camera.is_some_and(|f| f.garden.is_some()) {
                let shadow = gpui::Hsla::from(rgb(0x111628));
                footer = footer.child(
                    div()
                        .relative()
                        .w_full()
                        .child(typeset(shadow.opacity(0.85)).absolute().top(px(1.15)))
                        .child(
                            typeset(shadow.opacity(0.38))
                                .absolute()
                                .left(px(0.72))
                                .top(px(0.42)),
                        )
                        .child(typeset(gpui::Hsla::from(rgb(0xfff9e9))).relative()),
                );
            } else {
                footer = footer.child(typeset(inks.foreground.opacity(if directed {
                    0.95
                } else {
                    0.79
                })));
            }
        }
        if !display.reduced
            && let Some(harmony) = super::active_harmony(lines, Some(active), time)
        {
            let palette = style
                .paired_backdrop()
                .lyric_palette(forma_ui::ControlPalette::DARK);
            stage = stage.child(
                div()
                    .absolute()
                    .top(px(north))
                    .left_0()
                    .right_0()
                    .child(super::render_harmony_pill(harmony, time, palette)),
            );
        }
        stage.child(footer).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: f64, duration: f64, text: &str) -> LoadedLine {
        LoadedLine {
            text: text.into(),
            start,
            end: start + duration,
            ..Default::default()
        }
    }

    #[test]
    fn transport_reuses_the_edit_across_ticks_and_transient_unknown_lengths() {
        let mut stage = LyricStage::new(crate::lyrics_page::LoadedLyrics {
            lines: vec![line(1., 3., "歌声结束以后")],
            word_timed: false,
        });
        stage.attach_transport(174.2, -240);
        let score = Rc::new(director::Score::compile(&stage.lyrics.lines, 4));
        *stage.studio.direction.get_mut() = Some(score.clone());
        for duration in [174.2, 0., f64::NAN, f64::INFINITY] {
            stage.attach_transport(duration, -240);
            assert_eq!(stage.studio.transport.duration, 174.2);
            assert!(Rc::ptr_eq(stage.studio.direction.get_mut().as_ref().unwrap(), &score));
        }
        stage.attach_transport(178., -240);
        assert!(stage.studio.direction.get_mut().is_none());
        *stage.studio.direction.get_mut() = Some(score);
        stage.attach_transport(178., 150);
        assert!(stage.studio.direction.get_mut().is_none());
        assert_eq!(stage.studio.transport.offset, 0.15);
    }

    #[test]
    fn consecutive_short_lyrics_share_a_frame_but_not_a_position() {
        let lines = [
            line(1., 1.5, "雨だ"),
            line(2.5, 1.2, "晴れた"),
            line(3.7, 1.5, "走吧"),
            line(9., 4., "一句有间隔的歌词"),
        ];
        let shots = score(&lines);
        assert_eq!(shots.len(), lines.len());
        assert_eq!(shots[0].lines, 0..3);
        assert_eq!(shots[1].lines, shots[0].lines);
        assert_ne!(shots[3].motif, shots[0].motif);
        assert_eq!(shots[3].lines, 3..4);
        assert_eq!(score(&lines), shots);
        for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
            let zones: Vec<_> = (0..3)
                .map(|i| zone(style, &shots[0], i, 880., 326.))
                .collect();
            assert!(zones[0].x != zones[1].x && zones[1].x != zones[2].x);
            assert!(!zones[0].overlaps(zones[1]) && !zones[1].overlaps(zones[2]));
        }
    }
    #[test]
    fn timed_words_keep_their_intended_breaks() {
        let mut l = line(0., 4., "在记忆的那一头与你不期而遇");
        l.words = vec![
            (0., 0.9, "在记忆的".into()),
            (0.9, 2., "那一头".into()),
            (2., 2.55, "与你".into()),
            (2.55, 4., "不期而遇".into()),
        ];
        for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
            let groups = split(&l, style);
            assert!(
                groups
                    .iter()
                    .any(|p| l.text[p.bytes.clone()].contains("那一头"))
            );
        }
        let japanese = line(0., 1.82, "夜風が吹いた");
        let parts = split(&japanese, LyricStyle::Cut);
        assert!(
            parts
                .iter()
                .any(|p| japanese.text[p.bytes.clone()].contains("吹いた"))
        );
    }

    #[test]
    fn vertical_cuts_keep_columns_in_reading_order_and_latin_phrases_horizontal() {
        let shot = Shot {
            lines: 0..1,
            motif: 3,
        };
        for text in ["风把整座城市吹亮", "夜風が吹いた"] {
            assert!(stacked(LyricStyle::Cut, &shot, text));
        }
        for text in ["radio", "沿着 Route 66", "风和雨，和你。", "🎶"] {
            assert!(!stacked(LyricStyle::Cut, &shot, text));
        }
        let target = Rect {
            x: 10.,
            y: 20.,
            w: 650.,
            h: 280.,
        };
        let cols = columns(target, &[2., 4., 2.], 1, 3);
        for (i, c) in cols.iter().enumerate() {
            let r = c.area;
            assert!(r.x >= 9.99 && r.y >= 19.99 && r.x + r.w <= 660.01 && r.y + r.h <= 300.01);
            if i > 0 {
                assert!(r.x + r.w <= cols[i - 1].area.x);
            }
        }
    }

    #[test]
    fn a_word_holds_during_silence_and_replays_at_the_same_time() {
        let mut l = line(1., 4., "声と 光");
        l.words = vec![
            (1., 1.4, "声".into()),
            (1.5, 1.9, "と".into()),
            (4., 5., "光".into()),
        ];
        let parts = split(&l, LyricStyle::Scatter);
        let g: Vec<_> = parts
            .iter()
            .flat_map(|p| p.glyphs.iter().copied())
            .collect();
        assert_eq!(g.first().unwrap().start, 1.);
        assert_eq!(g.last().unwrap().start, 4.);
        assert_eq!(g.last().unwrap().end, 5.);
        assert_eq!(parts, split(&l, LyricStyle::Scatter));
    }
    #[test]
    fn chunks_never_lose_a_grapheme_or_cut_a_latin_word() {
        for text in [
            "雨に濡れた君が笑っている",
            "悠悠，天地之间。",
            "风吹过 Cafe\u{301} 👩‍🚀 车窗",
            "Turn on the radio",
            "   ",
            "良い天気「こんにちは」",
        ] {
            for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
                let parts = split(&line(0., 4., text), style);
                let words = parts
                    .iter()
                    .map(|p| &text[p.bytes.clone()])
                    .collect::<String>();
                let compact =
                    |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
                assert_eq!(compact(&words), compact(text));
                if text.contains("Cafe") {
                    assert!(
                        parts
                            .iter()
                            .any(|p| text[p.bytes.clone()].contains("Cafe\u{301}"))
                    );
                }
                if text.contains("radio") {
                    assert!(
                        parts
                            .iter()
                            .any(|p| text[p.bytes.clone()].contains("radio"))
                    );
                }
                for p in parts {
                    assert_eq!(
                        p.glyphs.len(),
                        folia_lyrics::graphemes(&text[p.bytes]).len()
                    );
                }
            }
        }
    }
    #[test]
    fn both_sides_of_the_cut_use_the_same_clock_and_skip_long_pauses() {
        let lines = [line(0., 2., "空"), line(2., 2., "海"), line(9., 2., "夜")];
        for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
            assert_eq!(
                crossing(&lines, &(0..1), 2., style),
                crossing(&lines, &(1..2), 2., style)
            );
            let (before, prev) = crossing(&lines, &(0..1), 1.98, style).unwrap();
            let (after, next) = crossing(&lines, &(1..2), 2.02, style).unwrap();
            assert_eq!(before, after);
            assert!(prev < next);
            assert!(crossing(&lines, &(1..2), 8.99, style).is_none());
        }
        assert_eq!(vocal_visibility(&lines, &(1..2), 6.), 0.);
        assert_eq!(vocal_visibility(&lines, &(2..3), 9.), 1.);
        assert_eq!(vocal_visibility(&lines, &(2..3), 15.), 0.);
    }
    #[test]
    fn shared_baselines_keep_text_above_the_water_and_strings() {
        for (w, h) in [(320., 102.), (240., 405.), (1240., 480.)] {
            for style in [LyricStyle::Mirror, LyricStyle::Strings] {
                for motif in 0..8 {
                    for lengths in [&[1., 2., 9., 4.][..], &[15., 7., 10., 17.][..], &[3.][..]] {
                        let layout = on_line(style, w, h, lengths, 0, motif);
                        assert_eq!(layout.len(), lengths.len());
                        for (i, p) in layout.iter().enumerate() {
                            let r = p.area;
                            assert!(
                                r.x >= 0.
                                    && r.y >= 0.
                                    && r.x + r.w <= w + 0.01
                                    && r.y + r.h <= h * WATERLINE + 0.01,
                                "{r:?}"
                            );
                            assert!(layout[..i].iter().all(|o| !o.area.overlaps(r)));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn long_words_do_not_shrink_the_entire_line_to_microtype() {
        let r = Rect {
            x: 0.,
            y: 0.,
            w: 370.,
            h: 135.,
        };
        for style in [LyricStyle::Cut, LyricStyle::Inversion, LyricStyle::Scatter] {
            let placed = arrange(style, r, 2, &[6., 6.4, 7., 12.], 3);
            let min = placed.iter().map(|p| p.font).fold(f32::INFINITY, f32::min);
            assert!(min >= 12.0, "{style:?} minimum = {min}");
        }
    }
    #[test]
    fn varied_shots_stay_inside_the_safe_area_and_do_not_collide() {
        for (w, h) in [(910., 418.), (470., 123.), (225., 360.), (256., 98.)] {
            for count in 1..=8 {
                let words: Vec<_> = (0..count)
                    .map(|i| 1. + ((i * 3 + count) % 5) as f32)
                    .collect();
                for style in LyricStyle::CURATED.into_iter().filter(|s| s.is_kinetic()) {
                    for motif in 0..8 {
                        let layout =
                            arrange(style, Rect { x: 0., y: 0., w, h }, motif, &words, count / 2);
                        assert_eq!(layout.len(), count);
                        for (i, placed) in layout.iter().enumerate() {
                            let r = placed.area;
                            assert!(
                                r.x >= -0.1
                                    && r.y >= -0.1
                                    && r.x + r.w <= w + 0.1
                                    && r.y + r.h <= h + 0.1,
                                "{w}x{h} {r:?}"
                            );
                            assert!(placed.font > 0. && placed.font.is_finite());
                            assert!(
                                layout[..i].iter().all(|p| !p.area.overlaps(r)),
                                "{style:?} {motif}: {layout:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

//! The two writing surfaces read one score. Text segmentation, word anchors,
//! line breaking and backing voices have no dependency on a GPU or a font.
use crate::lyrics_page::{LoadedLine, LoadedLyrics};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) mod cursive;
pub(crate) mod shapes;
pub(crate) mod strokes;
mod timing;
pub(crate) use timing::timing_gap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Reveal {
    #[default]
    Auto,
    Stroke,
    Character,
    Word,
    Line,
}
impl Reveal {
    pub const ALL: [Self; 5] = [
        Self::Auto,
        Self::Stroke,
        Self::Character,
        Self::Word,
        Self::Line,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::text("跟随主题", "Auto"),
            Self::Stroke => crate::i18n::text("逐笔", "Stroke"),
            Self::Character => crate::i18n::text("逐字", "Letter"),
            Self::Word => crate::i18n::text("逐词", "Word"),
            Self::Line => crate::i18n::text("整句", "Line"),
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Stroke => "stroke",
            Self::Character => "character",
            Self::Word => "word",
            Self::Line => "line",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == s)
    }
    pub fn stamped(self) -> bool {
        matches!(self, Self::Character | Self::Word | Self::Line)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WritingPreferences {
    pub wall: Reveal,
    pub glass: Reveal,
}
impl WritingPreferences {
    pub fn get(self, style: crate::lyrics_page::LyricStyle) -> Reveal {
        if style == crate::lyrics_page::LyricStyle::Doom {
            self.wall
        } else {
            self.glass
        }
    }
    pub fn set(&mut self, style: crate::lyrics_page::LyricStyle, mode: Reveal) {
        match style {
            crate::lyrics_page::LyricStyle::Doom => self.wall = mode,
            crate::lyrics_page::LyricStyle::Nebbia => self.glass = mode,
            _ => {}
        }
    }
    pub fn write_settings(self, text: &mut String) {
        text.push_str(&format!(
            "lyric_ink.doom={}\nlyric_ink.nebbia={}\n",
            self.wall.id(),
            self.glass.id()
        ));
    }
}

impl From<bool> for Reveal {
    fn from(on: bool) -> Self {
        if on { Self::Auto } else { Self::Line }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    Lead(usize),
    Answer(usize),
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Coverage {
    pub lead: bool,
    pub answers: [bool; 2],
}
impl Coverage {
    pub const FULL: Self = Self {
        lead: true,
        answers: [true; 2],
    };
}

// The stage and card both paint ink in the 14–80% vertical band. Keep a
// stable two-line reading area above the dock even while it is auto-hidden.
// Only the writing scales in a short window. The wall and glass stay put.
pub(crate) fn writing_scale(height: f32, bottom: f32) -> f32 {
    let reading = (height * 0.105).clamp(64., 84.);
    ((1. - (bottom + reading) / height.max(1.) - 0.14) / 0.66).clamp(0.65, 1.)
}

pub(crate) fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (matches!(c, '\u{00c0}'..='\u{024f}' | '\u{1e00}'..='\u{1eff}' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ')
            && c.is_alphabetic())
}
pub(crate) fn is_east_asian(c: char) -> bool {
    matches!(c,'\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{2fff}' | '\u{3040}'..='\u{31ff}'
        | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}'
        | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{323af}')
}

fn is_hangul(c: char) -> bool {
    matches!(c,'\u{1100}'..='\u{11ff}'|'\u{3130}'..='\u{318f}'|'\u{ac00}'..='\u{d7af}')
}

fn advance(c: char) -> f32 {
    match c {
        '\u{200b}' | '\u{2060}' | '\u{feff}' => 0.,
        '\u{3000}' => 1.,
        _ if c.is_whitespace() => 0.43,
        'i' | 'l' | 'I' | '1' | 'j' | 't' | 'f' => 0.46,
        'm' | 'w' | 'M' | 'W' => 0.84,
        _ if is_latin(c) || c.is_ascii_digit() => {
            if c.is_uppercase() {
                0.72
            } else {
                0.62
            }
        }
        '…' | '—' | '～' => 0.83,
        '’' | '\'' | '‘' | '.' | ',' | '，' | '、' | '·' | ':' | ';' => 0.37,
        _ if c.is_ascii() || crate::lyric_ink::timing::punct(c) => 0.50,
        _ => 0.96,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Cell<'a> {
    pub text: &'a str,
    pub ch: char,
    pub utf16: usize,
    pub at: f64,
    pub duration: f64,
    pub width: f32,
    // Cells in a word share the first index, even when a TTML file times
    // syllables separately. Glass can still follow the individual syllables.
    pub word: Option<usize>,
    // Derived from the original syllable cues before word/line stamping.
    // A breath or a real break in the lyric lifts the pen.
    pub links_left: bool,
}

pub(crate) struct Phrase<'a> {
    pub cells: Vec<Cell<'a>>,
}
impl<'a> Phrase<'a> {
    pub fn for_mode(line: &'a LoadedLine, mode: Reveal) -> Self {
        let timing = timing::cues(line);
        let mut result = Self::measured(line, &timing);
        let cells = &mut result.cells;
        if mode == Reveal::Line {
            for cell in cells {
                cell.at = line.start;
            }
        } else if mode == Reveal::Word {
            let mut onset = line.start;
            for i in 0..cells.len() {
                let c = cells[i].ch;
                if timing_gap(c) {
                    continue;
                }
                let continuation = i > 0
                    && !timing_gap(cells[i - 1].ch)
                    && ((timing[i].word.is_some() && timing[i].word == timing[i - 1].word)
                        || (is_hangul(c)
                            && is_hangul(cells[i - 1].ch)
                            && timing[i].word.is_none())
                        || timing::punct(c) && !opening(c));
                if let Some(first) = cells[i].word.filter(|&j| j < i) {
                    onset = cells[first].at;
                } else if !continuation {
                    onset = cells[i].at;
                }
                cells[i].at = onset;
            }
        }
        result
    }
    #[cfg(test)]
    pub fn new(line: &'a LoadedLine) -> Self {
        Self::for_mode(line, Reveal::Auto)
    }
    fn measured(line: &'a LoadedLine, timing: &[timing::Cue]) -> Self {
        let mut cells = Vec::with_capacity(timing.len());
        let mut utf16 = 0;
        for (text, cue) in line.text.graphemes(true).zip(timing) {
            let ch = text.chars().next().unwrap();
            cells.push(Cell {
                text,
                ch,
                utf16,
                at: cue.at,
                duration: cue.span,
                width: advance(ch),
                word: None,
                links_left: false,
            });
            utf16 += text.encode_utf16().count();
        }
        let letter = |ch| is_latin(ch) || ch.is_ascii_digit();
        let mut first = None;
        for i in 0..cells.len() {
            let ch = cells[i].ch;
            let internal = (matches!(ch, '\'' | '’' | '-' | '‐' | '‑')
                && cells.get(i + 1).is_some_and(|c| letter(c.ch)))
                || (matches!(ch, '.' | ',' | ':')
                    && i > 0
                    && cells[i - 1].ch.is_ascii_digit()
                    && cells.get(i + 1).is_some_and(|c| c.ch.is_ascii_digit()));
            if letter(ch) {
                cells[i].word = Some(*first.get_or_insert(i));
            } else if first.is_some() && internal {
                cells[i].word = first;
            } else {
                if first.is_some() && (closing(ch) || matches!(ch, '—' | '–' | '"')) {
                    cells[i].word = first;
                }
                first = None;
            }
            if i > 0 {
                let prev = &cells[i - 1];
                let here = &cells[i];
                let connected = here.word.is_some()
                    && here.word == prev.word
                    && prev.text.len() == 1
                    && here.text.len() == 1
                    && cursive::compatible(prev.ch, here.ch)
                    && here.at >= prev.at
                    && here.at - (prev.at + prev.duration) <= 0.095;
                cells[i].links_left = connected;
            }
        }
        Self { cells }
    }

    pub fn word_end(&self, at: usize) -> usize {
        let Some(first) = self.cells[at].word else {
            return at + 1;
        };
        let mut end = at + 1;
        while self.cells.get(end).is_some_and(|c| c.word == Some(first)) {
            end += 1
        }
        end
    }

    // Solve the full phrase first. There is no reflow when only part of a
    // word has appeared. A long unbroken word shrinks instead of tearing.
    pub fn wrap(&self, rows: usize) -> Vec<Range<usize>> {
        let cells = &self.cells;
        let Some(first) = cells.iter().position(|c| !timing_gap(c.ch)) else {
            return Vec::new();
        };
        let last = cells.iter().rposition(|c| !timing_gap(c.ch)).unwrap() + 1;
        let mut widths = Vec::with_capacity(cells.len() + 1);
        widths.push(0.);
        for c in cells {
            widths.push(widths.last().unwrap() + c.width);
        }
        let mut start = first;
        let mut ranges = Vec::new();
        for remain in (2..=rows).rev() {
            let total = widths[last] - widths[start];
            let goal = total / remain as f32;
            let mut best = None;
            for j in start + 1..last {
                let next = &cells[j];
                if timing_gap(next.ch) || next.word.is_some_and(|w| w < j) {
                    continue;
                }
                let mut end = j;
                while end > start && timing_gap(cells[end - 1].ch) {
                    end -= 1;
                }
                if start == end {
                    continue;
                }
                let prev = &cells[end - 1];
                if opening(prev.ch)
                    || closing(next.ch)
                    || cells[end..j]
                        .iter()
                        .any(|cell| matches!(cell.ch, '\u{00a0}' | '\u{202f}' | '\u{2060}'))
                {
                    continue;
                }
                let left = widths[end] - widths[start];
                let right = widths[last] - widths[j];
                let mut score = (left - goal).abs();
                if end < j || "，。！？、：；,!?;".contains(prev.ch) {
                    score -= 1.75;
                }
                if end < j && prev.word.is_some() && next.word.is_some() {
                    // Keep a single initial, platform number or short unit together.
                    let len = self.word_end(j) - j;
                    if len == 1 || next.ch.is_ascii_digit() && len <= 2 {
                        score += 4.;
                    }
                }
                if left.min(right) < (goal * 0.5).min(2.3) {
                    score += 4.;
                }
                if best.is_none_or(|(cost, _, _)| score < cost) {
                    best = Some((score, end, j));
                }
            }
            if let Some((_, end, j)) = best {
                ranges.push(start..end);
                start = j;
            } else {
                break;
            }
        }
        ranges.push(start..last);
        ranges
    }
    pub fn glass_rows(&self) -> Vec<Range<usize>> {
        let em: f32 = self.cells.iter().map(|c| c.width).sum();
        self.wrap(if em > 18. {
            3
        } else if em > 9.5 {
            2
        } else {
            1
        })
    }

    pub fn glass_rows_for(&self, aspect: f32) -> Vec<Range<usize>> {
        let em: f32 = self.cells.iter().map(|c| c.width).sum();
        let aspect = aspect.clamp(0.6, 3.);
        let rows = if em > (31. * aspect).max(32.) {
            self.wrap(4)
        } else {
            self.glass_rows()
        };
        // A single unusually long compound can force the entire block below
        // reading size. Prefer existing hyphens or camel-case boundaries,
        // leaving ordinary words and the wall's shaped runs completely intact.
        let mut result = Vec::new();
        let mut extra = 4usize.saturating_sub(rows.len());
        let limit = (14. * aspect).clamp(14., 30.);
        for row in rows {
            let width = self.cells[row.clone()].iter().map(|c| c.width).sum::<f32>();
            let one_word =
                self.cells[row.start].word.is_some() && self.word_end(row.start) >= row.end;
            if extra == 0 || !one_word || width <= limit {
                result.push(row);
                continue;
            }
            let mut first = row.start;
            let mut remaining = width;
            let parts = ((width / limit).ceil() as usize).min(extra + 1);
            for parts in (2..=parts).rev() {
                let goal = remaining / parts as f32;
                let mut left = 0.;
                let mut best = None;
                for i in first + 1..row.end {
                    let prev = &self.cells[i - 1];
                    let next = &self.cells[i];
                    left += prev.width;
                    if !(is_latin(next.ch) && (is_latin(prev.ch) || matches!(prev.ch, '-' | '‐')))
                    {
                        continue;
                    }
                    let penalty = if matches!(prev.ch, '-' | '‐') {
                        0.
                    } else if next.ch.is_uppercase() && prev.ch.is_lowercase() {
                        1.1
                    } else {
                        2.6
                    };
                    let cost = (goal - left).abs() + penalty;
                    if best.is_none_or(|(value, _, _)| cost < value) {
                        best = Some((cost, i, left));
                    }
                }
                let Some((_, split, used)) = best else {
                    break;
                };
                result.push(first..split);
                extra -= 1;
                remaining -= used;
                first = split;
            }
            result.push(first..row.end);
        }
        result
    }
}

fn opening(ch: char) -> bool {
    "（【〈《「『“‘([{〔〖«‹".contains(ch)
}

fn closing(ch: char) -> bool {
    "，。！？、：；,!?;:.…）】〉》」』”’)]}〕〗»›%％".contains(ch)
}

#[cfg(test)]
pub(crate) fn split_line_chunks(chars: &[char]) -> Vec<Range<usize>> {
    let l = LoadedLine {
        text: chars.iter().collect(),
        ..Default::default()
    };
    Phrase::new(&l).glass_rows_for(1.6)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pen_word_mode_obeys_ttml_groups_and_keeps_latin_syllables_connected() {
        let l = LoadedLine {
            start: 1.,
            end: 7.,
            text: "回声，Echo 以北".into(),
            words: vec![
                (1., 1.9, "回声".into()),
                (2.6, 3., "E".into()),
                (3.3, 4., "cho".into()),
                (5., 6.8, "以北".into()),
            ],
            ..Default::default()
        };
        let word = Phrase::for_mode(&l, Reveal::Word);
        let at = |i: usize| word.cells[i].at;
        assert_eq!((at(0), at(1), at(2)), (1., 1., 1.));
        assert_eq!((at(3), at(4), at(6)), (2.6, 2.6, 2.6));
        assert_eq!((at(8), at(9)), (5., 5.));
        let chars = Phrase::for_mode(&l, Reveal::Character);
        assert_eq!(chars.cells[4].at, 3.3);
        assert!(chars.cells[1].at > chars.cells[0].at);
        let line = Phrase::for_mode(&l, Reveal::Line);
        assert!(
            line.cells
                .iter()
                .filter(|g| !timing_gap(g.ch))
                .all(|g| g.at == 1.)
        );
    }

    #[test]
    fn pen_word_mode_finds_boundaries_when_only_a_line_time_exists() {
        let l = LoadedLine {
            text: "Don't turn back. 차가운 바람".into(),
            start: 2.,
            end: 8.,
            ..Default::default()
        };
        let w = Phrase::for_mode(&l, Reveal::Word);
        assert_eq!(w.cells[0].at, w.cells[4].at);
        assert!(w.cells[6].at > w.cells[4].at);
        assert_eq!(w.cells[17].at, w.cells[19].at);
        assert!(w.cells[21].at > w.cells[19].at);
    }

    #[test]
    fn pen_reading_aids_never_cover_the_lower_singer_at_short_window_heights() {
        let dock = crate::immersive::LINE_CLEARANCE + 3.;
        for h in (420..=1080).step_by(9) {
            let height = h as f32;
            let scale = writing_scale(height, dock);
            let lowest = (0.14 + 0.66 * scale) * height;
            let caption_space = height - dock - lowest;
            assert!(
                caption_space >= 58.0 - 0.01,
                "{height}: only {caption_space}px"
            );
            assert!(scale >= 0.70 && scale <= 1.);
        }
        assert_eq!(writing_scale(860., dock), 1.);
        assert_eq!(writing_scale(480., 13.), 1.);
    }

    #[test]
    fn pen_real_ttml_retains_the_response_and_overlapping_second_singer() {
        let source = include_str!("../../../tools/cinema65/Lines.ttml");
        let song = crate::lyrics_page::from_parsed(folia_lyrics::parse_file("ttml", source, ""));
        let replies = Responses::new(&song);
        assert_eq!(replies.lines.len(), 2);
        let sung = |time| {
            replies
                .visible(time, 0.)
                .into_iter()
                .map(|i| replies.lines[i].text.clone())
                .collect::<Vec<_>>()
        };
        assert!(sung(4.19).is_empty());
        assert_eq!(sung(4.2), ["雾未散"]);
        assert_eq!(sung(6.61), ["雾未散"]);
        assert!(sung(6.8).is_empty());
        assert_eq!(
            replies.lines[0].translation.as_deref(),
            Some("Still in fog")
        );
        assert_eq!(sung(25.57), ["Where is home?"]);
        assert!(sung(25.9).is_empty());
        let lead = &song.lines[song.active(24.4).unwrap()];
        assert_eq!(lead.text, "玻璃上还有昨天的温度");
        assert!(lead.romanization.is_some());
    }

    #[test]
    fn pen_preserves_reading_aids_even_when_only_the_answer_supplies_them() {
        let song = LoadedLyrics {
            word_timed: false,
            lines: vec![LoadedLine {
                start: 1.,
                end: 2.,
                text: "山".into(),
                background_vocals: vec![folia_core::BackgroundVocal {
                    start: 1.5,
                    end: 4.,
                    text: "川".into(),
                    translation: Some("River".into()),
                    romanization: Some("chuān".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        };
        assert!(song.has_translation());
        assert!(song.has_romanization());
    }
}

// A response can continue beyond its parent or begin before it. Keep its
// own absolute times. Old saved lyrics may contain only the flattened track.
#[derive(Default)]
pub(crate) struct Responses {
    pub lines: Vec<LoadedLine>,
    end_prefix: Vec<f64>,
    lanes: Vec<u32>,
}
impl Responses {
    pub fn new(song: &LoadedLyrics) -> Self {
        let mut lines = Vec::new();
        for l in &song.lines {
            for v in &l.background_vocals {
                if v.text.trim().is_empty()
                    || !v.start.is_finite()
                    || !v.end.is_finite()
                    || v.end <= v.start
                {
                    continue;
                }
                lines.push(LoadedLine {
                    text: v.text.clone(),
                    start: v.start,
                    end: v.end,
                    translation: v.translation.clone(),
                    romanization: v.romanization.clone(),
                    agent_id: v.agent_id.clone(),
                    words: v
                        .words
                        .iter()
                        .map(|w| (w.start, w.end, w.text.clone()))
                        .collect(),
                    ..Default::default()
                });
            }
            if l.background_vocals.is_empty() && !l.background.is_empty() {
                let start = l
                    .background
                    .iter()
                    .map(|w| w.0)
                    .fold(f64::INFINITY, f64::min);
                let end = l
                    .background
                    .iter()
                    .map(|w| w.1)
                    .fold(f64::NEG_INFINITY, f64::max);
                let text: String = l.background.iter().map(|w| w.2.as_str()).collect();
                if !text.trim().is_empty() && start.is_finite() && end.is_finite() && start < end {
                    lines.push(LoadedLine {
                        start,
                        end,
                        text,
                        words: l.background.clone(),
                        ..Default::default()
                    });
                }
            }
        }
        lines.sort_by(|a, b| a.start.total_cmp(&b.start));
        let end_prefix = lines
            .iter()
            .scan(0f64, |until, l| {
                *until = until.max(l.end);
                Some(*until)
            })
            .collect();
        // Reserve two smaller, fixed positions before either singer enters.
        // Including the release tail keeps an outgoing voice from jumping.
        let mut lanes = vec![1; lines.len()];
        let mut occupied = [None::<usize>; 2];
        // Learn a side only from actual pairs. A solo remains centered even
        // if its singer already has a preferred side from an earlier duet.
        let agent = |i: usize| {
            lines[i]
                .agent_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
        };
        let mut sides = std::collections::HashMap::<&str, usize>::new();
        for (i, row) in lines.iter().enumerate() {
            for part in &mut occupied {
                if part.is_some_and(|j| lines[j].end + Self::TAIL <= row.start) {
                    *part = None;
                }
            }
            let slot = match occupied {
                [None, None] => {
                    let preferred = agent(i).and_then(|id| sides.get(id).copied());
                    let next_side = lines
                        .get(i + 1)
                        .filter(|next| next.start < row.end + Self::TAIL)
                        .and_then(|_| agent(i + 1))
                        .and_then(|id| sides.get(id).copied());
                    let side = preferred.or_else(|| next_side.map(|s| 1 - s)).unwrap_or(0);
                    occupied[side] = Some(i);
                    continue;
                }
                [Some(_), None] => 1,
                [None, Some(_)] => 0,
                [Some(a), Some(b)] => usize::from(lines[b].end < lines[a].end),
            };
            if let Some(other) = occupied[1 - slot] {
                lanes[other] = 2 + (1 - slot) as u32;
                if let Some(id) = agent(other) {
                    sides.entry(id).or_insert(1 - slot);
                }
            }
            if let Some(id) = agent(i) {
                sides.entry(id).or_insert(slot);
            }
            occupied[slot] = Some(i);
            lanes[i] = 2 + slot as u32;
        }
        Self {
            lines,
            end_prefix,
            lanes,
        }
    }

    pub const TAIL: f64 = 0.48;
    pub fn lane(&self, index: usize) -> u32 {
        self.lanes[index]
    }

    /// Prefer a voice still singing over the tail of an older one. Limit the
    /// concrete wall to one answer per position, including malformed overlaps.
    pub fn visible(&self, time: f64, tail: f64) -> smallvec::SmallVec<[usize; 2]> {
        let mut result = smallvec::SmallVec::<[usize; 2]>::new();
        for i in self.active(time, tail).rev() {
            let lane = self.lane(i);
            if let Some(index) = result.iter_mut().find(|p| self.lane(**p) == lane) {
                if self.lines[*index].end <= time && self.lines[i].end > time {
                    *index = i;
                }
            } else {
                result.push(i);
            }
        }
        result.sort_unstable_by_key(|&i| self.lane(i));
        result
    }
    /// Reserve one subtitle row for the entire lead interval, including when
    /// the backing voice starts in the middle or belongs to an earlier line.
    pub(crate) fn overlaps(&self, start: f64, end: f64) -> bool {
        let Some(index) = self.lines.partition_point(|l| l.start < end).checked_sub(1) else {
            return false;
        };
        self.end_prefix[index] > start
    }

    /// The desktop lyric window sleeps between syllables. A background
    /// entrance or release must be able to wake it independently of the lead.
    pub(crate) fn next_boundary(&self, time: f64) -> Option<f64> {
        let first = self.lines.partition_point(|l| l.start <= time);
        self.lines.get(first).map(|l| l.start).into_iter()
            .chain(self.active(time, 0.).map(|i| self.lines[i].end))
            .min_by(f64::total_cmp)
    }

    pub fn active(&self, t: f64, tail: f64) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let end = self.lines.partition_point(|l| l.start <= t);
        let first = self.end_prefix[..end].partition_point(|&until| until + tail <= t);
        (first..end).filter(move |&i| self.lines[i].end + tail > t)
    }
}

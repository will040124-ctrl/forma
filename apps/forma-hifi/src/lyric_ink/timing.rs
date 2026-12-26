//! Project syllables onto canonical graphemes once, independently of the
//! material. Timing data uses seconds on the playback clock, never frame deltas.
use crate::lyrics_page::LoadedLine;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn timing_gap(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\u{200b}' | '\u{2060}' | '\u{feff}')
}

pub(super) fn punct(c: char) -> bool {
    c.is_ascii_punctuation() || super::opening(c) || super::closing(c) || "·—–‐‑…～・".contains(c)
}

fn cost(c: char) -> f64 {
    if timing_gap(c) {
        0.
    } else if punct(c) {
        0.32
    } else if super::is_latin(c) || c.is_ascii_digit() {
        0.60
    } else {
        1.
    }
}

// The grapheme count is not necessarily the scalar count. Every member of
// a combined cluster shares its clock, including an accent on a Latin vowel.
fn distribute(text: &str, begin: f64, end: f64) -> impl Iterator<Item = (char, f64, f64)> + '_ {
    let units = text
        .graphemes(true)
        .map(|g| cost(g.chars().next().unwrap()))
        .sum::<f64>()
        .max(0.01);
    let step = (end - begin).max(0.001) / units;
    let mut at = begin;
    text.graphemes(true).map(move |g| {
        let ch = g.chars().next().unwrap();
        let start = at;
        let span = step * cost(ch);
        at += span;
        (ch, start, span)
    })
}

pub(super) struct Cue {
    pub at: f64,
    pub span: f64,
    pub word: Option<usize>,
}

pub(super) fn cues(line: &LoadedLine) -> Vec<Cue> {
    let start = line.start.max(0.);
    let end = line.end.max(start + 0.05);
    let mut timed = line
        .words
        .iter()
        .enumerate()
        .flat_map(|(i, (a, b, s))| {
            let word = (line.words.len() > 1).then_some(i);
            distribute(s, *a, *b).map(move |(ch, t, d)| (ch, t, d, word))
        })
        .filter(|(ch, _, _, _)| !timing_gap(*ch))
        .peekable();
    let mut matched = Vec::new();
    let mut intact = true;
    for g in line.text.graphemes(true) {
        let c = g.chars().next().unwrap();
        if timing_gap(c) {
            matched.push(None);
            continue;
        }
        while timed
            .peek()
            .is_some_and(|&(ch, _, _, _)| ch != c && punct(ch) && !punct(c))
        {
            timed.next();
        }
        if timed
            .peek()
            .is_some_and(|&(ch, a, b, _)| ch == c && a.is_finite() && b.is_finite())
        {
            let (_, a, b, word) = timed.next().unwrap();
            matched.push(Some((a, b, word)));
        } else {
            if !punct(c) {
                intact = false;
                break;
            }
            matched.push(None);
        }
    }
    if !intact || timed.any(|(ch, _, _, _)| !punct(ch)) {
        // Never borrow an anchor from the wrong word when text was edited.
        matched = distribute(&line.text, start, start + (end - start) * 0.9)
            .map(|(ch, a, b)| (!timing_gap(ch)).then_some((a, b, None)))
            .collect();
    }
    let mut result = Vec::with_capacity(matched.len());
    let (mut last, mut span) = (start, 0.);
    // Punctuation absent from the timed text may occupy the available
    // gap, but must never push the next explicit syllable into the future.
    let mut anchors = matched.iter().flatten().map(|cue| cue.0).peekable();
    for (s, t) in line.text.graphemes(true).zip(matched.iter().copied()) {
        let c = s.chars().next().unwrap();
        let value = if timing_gap(c) {
            Cue {
                at: 0.,
                span: 0.,
                word: None,
            }
        } else {
            let (begin, length, word) = if let Some(explicit) = t {
                anchors.next();
                explicit
            } else {
                let limit = anchors.peek().copied().unwrap_or(end).clamp(last, end);
                let begin = if super::opening(c) {
                    (limit - 0.09).max(last)
                } else {
                    (last + span * 0.82).min(limit)
                };
                (begin, (limit - begin).min(0.09), None)
            };
            last = begin.clamp(last, end);
            span = length.min(end - last).max(0.001);
            Cue {
                at: last,
                span: span.clamp(0.04, 0.78),
                word,
            }
        };
        result.push(value);
    }
    result
}

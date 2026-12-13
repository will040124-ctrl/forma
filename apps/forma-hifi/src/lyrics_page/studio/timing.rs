//! The layout is solved in phrases, but letters land independently. Shape
//! each reveal unit once when the page enters the cache, never during paint.
use super::*;

pub(super) struct Letter {
    pub(super) shape: WrappedLine,
    /// Optical centre relative to the phrase centre, in logical pixels.
    pub(super) x: f32,
    pub(super) width: f32,
    pub(super) start: f64,
    pub(super) end: f64,
}

impl Letter {
    pub(super) fn enter(&self, now: f64) -> f32 {
        // A slight anticipatory movement puts ink on screen at the onset.
        // Never wait for a sustained vowel to finish before showing the glyph.
        let duration = (0.115 + (self.end - self.start) * 0.215).clamp(0.13, 0.26);
        let p = ((now - self.start + 0.048) / duration).clamp(0., 1.) as f32;
        1. - (1. - p).powi(3)
    }
}

/// Punctuation travels with its syllable, but never contributes a syllable
/// of its own. Bytes include the marks, voice indexes the sung graphemes.
#[derive(Debug)]
pub(super) struct Unit {
    bytes: Range<usize>,
    voice: Range<usize>,
    gap: f32,
}

impl Unit {
    pub(super) fn single(len: usize) -> Self {
        Self {
            bytes: 0..len,
            voice: 0..1,
            gap: 0.,
        }
    }
}

fn cjk(ch: char) -> bool {
    matches!(ch, '々' | '〇' | 'ぁ'..='ヿ' | '㐀'..='䶿' | '一'..='鿿' | '가'..='힣'
        | '豈'..='﫿' | 'ｦ'..='ﾟ' | '\u{20000}'..='\u{323af}')
}

pub(super) fn punctuation(ch: char) -> bool {
    ch.is_ascii_punctuation()
        || matches!(ch, '、' | '。' | '〈'..='】' | '〔'..='〟' | '“' | '”' | '‘' | '’'
            | '…' | '—' | '–' | '·' | '・' | '！' | '？' | '，' | '：' | '；' | '（' | '）')
}

/// The dictionary segmenter can split a combining kana accent away from its
/// base. Its per-word cluster counts then drift from the whole-line counts.
/// Re-segment one representative per cluster for boundaries only. Rendering
/// still reads the original UTF-8, including all combining marks.
pub(super) fn word_ranges(text: &str, chars: &[Range<usize>]) -> Vec<folia_lyrics::WordSpan> {
    let mut spans = word_spans(text);
    if spans.last().map_or(0, |s| s.end) != chars.len() {
        let bases: String = chars
            .iter()
            .map(|r| text[r.clone()].chars().next().unwrap())
            .collect();
        spans = word_spans(&bases);
        if spans.last().map_or(0, |s| s.end) != chars.len() {
            return (0..chars.len())
                .map(|i| folia_lyrics::WordSpan {
                    start: i,
                    end: i + 1,
                    blank: false,
                })
                .collect();
        }
    }
    spans
}

/// Keep ICU word boundaries for Latin and connected scripts. Each CJK
/// grapheme gets a distinct cue, including graphemes with variation selectors.
fn units(text: &str, chars: &[Range<usize>]) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    let mut opening = None;
    for span in word_ranges(text, chars) {
        let mut i = span.start;
        let end = span.end.min(chars.len());
        while i < end {
            let ch = text[chars[i].clone()].chars().next().unwrap();
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            // The word-break kind at a boundary may describe the adjacent
            // segment. Inspect the actual grapheme for attached punctuation.
            if punctuation(ch) {
                if matches!(
                    ch,
                    '《' | '〈' | '「' | '『' | '【' | '“' | '‘' | '（' | '(' | '['
                ) || out.is_empty()
                {
                    opening.get_or_insert(chars[i].start);
                } else if opening.is_none() {
                    out.last_mut().unwrap().bytes.end = chars[i].end;
                }
                i += 1;
                continue;
            }
            let mut j = i + 1;
            if ch.is_alphanumeric() && !cjk(ch) {
                while j < end && !text[chars[j].clone()].starts_with(cjk) {
                    j += 1;
                }
            }
            let start = opening.take().unwrap_or(chars[i].start);
            let gap = out.last().map_or(0., |prev| {
                let space = &text[prev.bytes.end..start];
                if !space.is_empty() {
                    if space.contains('　') { 1. } else { 0.29 }
                } else if start == chars[i].start
                    && (cjk(ch) || text[prev.bytes.clone()].ends_with(cjk))
                    && !text[prev.bytes.clone()].ends_with(punctuation)
                {
                    0.052
                } else {
                    0.
                }
            });
            out.push(Unit {
                bytes: start..chars[j - 1].end,
                voice: i..j,
                gap,
            });
            i = j;
        }
    }
    if let Some(last) = out.last_mut() {
        if opening.is_some() {
            last.bytes.end = text.len();
        }
    } else if !chars.is_empty() && !text.trim().is_empty() {
        out.push(Unit {
            bytes: 0..text.len(),
            voice: 0..chars.len(),
            gap: 0.,
        });
    }
    out
}

pub(super) fn timeline(line: &LoadedLine, chars: &[Range<usize>]) -> Vec<GraphemeTiming> {
    // Explicit karaoke cues are absolute. This includes pauses between two
    // words and durations of consecutive characters within a single word.
    if line.words.len() > 1 {
        return folia_lyrics::grapheme_timeline(&line.timed());
    }
    // Plain LRC is also loaded as one synthetic word spanning the entire line.
    // Give each syllable a beat, let long Latin words breathe and hold the
    // last vowel. No time is spent revealing a space or a closing quote.
    let units = units(&line.text, chars);
    let (start, end) = line
        .words
        .first()
        .filter(|w| w.1 > w.0)
        .map_or((line.start, line.end), |w| (w.0, w.1));
    let weight = |i: usize, unit: &Unit| {
        let length = unit.voice.len().saturating_sub(1).min(7) as f64;
        let hold = if i + 1 == units.len() {
            0.42
        } else if line.text[unit.bytes.clone()].ends_with(['、', '，', ',', '。', '…', '！', '？'])
        {
            0.28
        } else {
            0.
        };
        1. + length * 0.20 + hold
    };
    let beats = units
        .iter()
        .enumerate()
        .map(|(i, u)| weight(i, u))
        .sum::<f64>();
    // Plain LRC often uses the next verse's start as the previous end,
    // including a whole instrumental break. Release the letters at a
    // readable pace, holding the final note through that gap.
    let beat = ((end - start) / beats.max(1.)).min(0.60);
    let mut result = vec![GraphemeTiming { start, end }; chars.len()];
    let mut elapsed = 0.;
    let mut a = start;
    for (i, unit) in units.iter().enumerate() {
        elapsed += weight(i, unit);
        let b = if i + 1 == units.len() {
            end
        } else {
            start + elapsed * beat
        };
        result[unit.voice.clone()].fill(GraphemeTiming { start: a, end: b });
        // Preserve nominal phrase boundaries for emphasis and grouping.
        let next = units.get(i + 1).map_or(chars.len(), |u| u.voice.start);
        result[unit.voice.end..next].fill(GraphemeTiming { start: b, end: b });
        a = b;
    }
    if let Some(first) = units.first() {
        result[..first.voice.start].fill(GraphemeTiming { start, end: start });
    }
    result
}

pub(super) fn plan(text: &str) -> Vec<Unit> {
    let chars = graphemes(text);
    units(text, &chars)
}

pub(super) fn tracked(text: &str, style: LyricStyle, hero: bool) -> Vec<Unit> {
    let mut units = plan(text);
    // Adjust only CJK letterspacing. Latin word spaces, punctuation and
    // explicit ideographic spaces retain their shaped advances.
    for u in &mut units {
        if u.gap == 0.052 {
            u.gap = match style {
                LyricStyle::Roma => {
                    if hero {
                        0.115
                    } else {
                        0.152
                    }
                }
                LyricStyle::Monet => {
                    if hero {
                        -0.028
                    } else {
                        0.016
                    }
                }
                LyricStyle::Mad => {
                    if hero {
                        -0.054
                    } else {
                        -0.012
                    }
                }
                LyricStyle::Album => {
                    if hero {
                        -0.041
                    } else {
                        0.010
                    }
                }
                _ => u.gap,
            };
        }
    }
    units
}

pub(super) fn measure(window: &Window, text: &str, plan: &[Unit], face: &gpui::TextStyle) -> f32 {
    plan.iter()
        .map(|u| {
            let part = &text[u.bytes.clone()];
            let face = fonts::unit_face(window, face, part);
            let line = window.text_system().shape_line(
                part.to_owned().into(),
                px(48.),
                &[face.to_run(part.len())],
                None,
            );
            u.gap + f32::from(line.width) / 48.
        })
        .sum()
}

pub(super) fn shape(
    window: &Window,
    text: &str,
    plan: &[Unit],
    face: &gpui::TextStyle,
    em: f32,
    times: &[GraphemeTiming],
    closeups: bool,
) -> Option<(Vec<Letter>, f32)> {
    // Shape once with headroom for close-ups, bounded in device pixels.
    let ratio = if closeups {
        (270. / (window.scale_factor() * em)).clamp(1., 2.65)
    } else {
        1.
    };
    let mut cursor = 0.;
    let mut letters = Vec::with_capacity(plan.len());
    for u in plan {
        let part = &text[u.bytes.clone()];
        let face = fonts::unit_face(window, face, part);
        let shape = window
            .text_system()
            .shape_text(
                part.to_owned().into(),
                px(em * ratio),
                &[face.to_run(part.len())],
                None,
                None,
            )
            .ok()?
            .pop()?;
        let width = f32::from(shape.unwrapped_layout.width) / ratio;
        cursor += em * u.gap;
        letters.push(Letter {
            x: cursor + width * 0.5,
            width,
            shape,
            start: times.get(u.voice.start)?.start,
            end: times.get(u.voice.end - 1)?.end,
        });
        cursor += width;
    }
    for letter in &mut letters {
        letter.x -= cursor * 0.5;
    }
    (!letters.is_empty()).then_some((letters, cursor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_attach_quotes_preserve_clusters_and_keep_latin_words_intact() {
        let text = "「風か\u{3099}」吹く，Cafe\u{301} 👩‍🚀";
        let cells = plan(text);
        let printed: Vec<_> = cells.iter().map(|u| &text[u.bytes.clone()]).collect();
        assert_eq!(
            printed,
            ["「風", "か\u{3099}」", "吹", "く，", "Cafe\u{301}", "👩‍🚀"]
        );
        assert_eq!(cells[0].gap, 0.);
        assert_eq!(cells[1].gap, 0.052);
        assert_eq!(cells[2].gap, 0.);
        assert_eq!(cells[4].gap, 0.);
        assert_eq!(cells[5].gap, 0.29);
        assert_eq!(plan("𠀀一\u{fe00}").len(), 2);
        assert_eq!(plan("   ").len(), 0);
        assert_eq!(plan("……").len(), 1);
    }

    #[test]
    fn art_tracking_respects_explicit_spaces_and_syllable_boundaries() {
        let text = "光落　下 abc";
        let a = tracked(text, LyricStyle::Roma, true);
        let b = tracked(text, LyricStyle::Album, true);
        assert!(a[1].gap > b[1].gap);
        assert_eq!(a[2].gap, 1.);
        assert_eq!(a[3].gap, 0.29);
        for (u, v) in a.iter().zip(b.iter()) {
            assert_eq!(u.bytes, v.bytes);
            assert_eq!(u.voice, v.voice);
        }
    }

    #[test]
    fn explicit_words_keep_pauses_and_subdivide_only_the_timed_word() {
        let line = LoadedLine {
            start: 1.,
            end: 7.,
            text: "风吹，向海".into(),
            words: vec![
                (1., 2., "风吹".into()),
                (4., 4.5, "向".into()),
                (4.5, 7., "海".into()),
            ],
            ..Default::default()
        };
        let timing = timeline(&line, &graphemes(&line.text));
        let spans: Vec<_> = plan(&line.text)
            .iter()
            .map(|u| {
                let t = timing[u.voice.start];
                (t.start, t.end)
            })
            .collect();
        assert_eq!(spans, [(1., 1.5), (1.5, 2.), (4., 4.5), (4.5, 7.)]);
    }

    #[test]
    fn sentence_only_lrc_and_synthetic_words_use_the_same_sung_beats() {
        let mut line = LoadedLine {
            text: "「风，吹」过 Radio".into(),
            start: 2.,
            end: 4.8,
            ..Default::default()
        };
        let chars = graphemes(&line.text);
        let timing = timeline(&line, &chars);
        line.words.push((line.start, line.end, line.text.clone()));
        assert_eq!(timeline(&line, &chars), timing);
        let sung = plan(&line.text)
            .iter()
            .map(|u| timing[u.voice.start])
            .collect::<Vec<_>>();
        assert_eq!(sung.len(), 4);
        assert_eq!(sung[0].start, line.start);
        assert_eq!(sung[3].end, line.end);
        assert!(
            sung.windows(2)
                .all(|pair| { pair[0].start < pair[1].start && pair[0].end == pair[1].start })
        );
        assert!(sung[3].end - sung[3].start > sung[1].end - sung[1].start);
    }

    #[test]
    fn an_instrumental_gap_never_delays_the_last_letter_of_a_plain_line() {
        let line = LoadedLine {
            text: "夜风".into(),
            start: 3.,
            end: 26.,
            words: vec![(3., 26., "夜风".into())],
            ..Default::default()
        };
        let times = timeline(&line, &graphemes(&line.text));
        assert_eq!(times[0].start, 3.);
        assert_eq!(times[1].start, 3.6);
        assert_eq!(times[1].end, 26.);
    }

    #[test]
    fn each_entrance_is_seekable_and_readable_at_the_onset() {
        for duration in [0.09, 0.25, 1.6] {
            let letter = Letter {
                x: 0.,
                width: 42.,
                shape: WrappedLine::default(),
                start: 7.,
                end: 7. + duration,
            };
            assert_eq!(letter.enter(6.95), 0.);
            let onset = letter.enter(7.);
            assert!(onset > 0.43);
            assert!(letter.enter(7.09) > 0.89);
            assert_eq!(letter.enter(7.23), 1.);
            assert_eq!(onset, letter.enter(7.));
        }
    }
}

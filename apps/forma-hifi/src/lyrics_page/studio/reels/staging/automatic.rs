//! Choose a reading path once per score. Resolve line breaks only when the
//! font, available area or caption settings change, never on the paint clock.
use super::super::cutlist::CutList;
use super::{Align, Cue, Form, From, LoadedLine, LyricStyle, graphemes, timing};
use crate::lyrics_page::studio::fonts::hangul;
use crate::music_map::SyncMap;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Pocket {
    edge: f32,
    y: f32,
    width: f32,
}

fn pocket(edge: f32, y: f32, width: f32) -> Pocket {
    Pocket { edge, y, width }
}

// Paired areas are measured from the painted scene, in card coordinates.
// In particular the tunnel vanishing point, paper boat and oculus stay clear.
fn spaces(style: LyricStyle, shot: u8) -> [Pocket; 2] {
    let p = pocket;
    match (style, shot) {
        (LyricStyle::Coast, 0) => [p(0.11, 0.235, 0.46), p(0.86, 0.255, 0.43)],
        (LyricStyle::Coast, 1) => [p(0.09, 0.54, 0.38), p(0.86, 0.61, 0.38)],
        (LyricStyle::Coast, 2) => [p(0.089, 0.296, 0.392), p(0.909, 0.195, 0.357)],
        (LyricStyle::Coast, 3) => [p(0.12, 0.322, 0.43), p(0.851, 0.244, 0.38)],
        (LyricStyle::Coast, _) => [p(0.141, 0.295, 0.447), p(0.804, 0.225, 0.393)],
        (_, 0) => [p(0.108, 0.60, 0.416), p(0.634, 0.716, 0.44)],
        (_, 1) => [p(0.352, 0.177, 0.414), p(0.811, 0.195, 0.448)],
        (_, 2) => [p(0.101, 0.355, 0.411), p(0.558, 0.463, 0.428)],
        (_, 3) => [p(0.299, 0.465, 0.413), p(0.708, 0.465, 0.417)],
        _ => [p(0.093, 0.671, 0.348), p(0.48, 0.782, 0.365)],
    }
}

#[derive(Clone, Copy)]
struct Intent {
    question: bool,
    upward: bool,
    quiet: bool,
    punch: bool,
    voice: usize,
}

fn intent(text: &str) -> Intent {
    let mut r = Intent {
        question: false,
        upward: false,
        quiet: false,
        punch: false,
        voice: 0,
    };
    for c in text.chars() {
        r.question |= matches!(c, '？' | '?' | '谁' | '何' | '吗' | '誰');
        r.upward |= "雨落星月云雪天空光羽降雲".contains(c);
        r.quiet |= "静眠默梦夜寂悄息…夢".contains(c);
        r.punch |= "撞破燃爆冲击！!奔跳".contains(c);
        r.voice += usize::from(!c.is_whitespace() && !timing::punctuation(c));
    }
    for word in text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty())
    {
        let word = word.to_ascii_lowercase();
        r.upward |= matches!(
            word.as_str(),
            "sky" | "light" | "stars" | "rain" | "fall" | "moon"
        );
        r.quiet |= matches!(
            word.as_str(),
            "dream" | "sleep" | "still" | "silence" | "quiet"
        );
    }
    r
}

pub(in crate::lyrics_page::studio::reels) fn compile(
    lines: &[LoadedLine],
    style: LyricStyle,
    seed: u64,
    film: &CutList,
    music: Option<&SyncMap>,
) -> Vec<Option<Cue>> {
    let mut seen = HashMap::new();
    let mut last: Option<(usize, u8, bool)> = None;
    let mut side = (seed.rotate_left(17) & 1) as usize;
    let mut repeat = 0;
    let mut result = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let text = line.text.trim();
        if text.is_empty() || text == folia_core::INTERLUDE_TEXT || line.framing.is_some() {
            last = None;
            result.push(None);
            continue;
        }
        let t = line.start;
        let scene = film.at(t, false);
        let shot = scene.shots[0] as u8;
        let z = intent(text);
        let tempo = music.map(|m| m.motion(t + 0.1)).unwrap_or_default();
        let span = lines.get(i + 1).map_or(line.end, |n| n.start.min(line.end)) - t;
        let chorus = line.is_chorus
            || line
                .song_part
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case("chorus") || p == "副歌");
        let mut accent = z.punch || chorus || (tempo.energy > 0.66 && tempo.accent > 0.42);
        let mut answer = false;
        let mut compact = false;
        if let Some((prev, before, asked)) = last {
            let p = &lines[prev];
            let gap = t - p.end;
            let cut = before != shot;
            let duet = matches!((&p.agent_id,&line.agent_id),(Some(a),Some(b)) if a!=b);
            answer = (asked || duet) && gap < 2.2;
            compact = t - p.start < 0.92 || span < 0.78;
            if !compact && (answer || cut || gap > 1.32 || (repeat >= 2 && accent)) {
                side = 1 - side;
                repeat = 0;
            } else {
                repeat += 1;
            }
        }
        if !compact && z.question {
            side = 0;
        }
        if !compact
            && !answer
            && let Some(&prior) = seen.get(text)
        {
            side = prior;
            accent |= span > 1.4;
        }
        seen.entry(text).or_insert(side);
        let spot = spaces(style, shot)[side];
        let solo = z.voice == 1 && text.chars().all(timing::cjk) && span > 0.84;
        let column = !solo
            && !text.chars().any(hangul)
            && text.chars().all(timing::cjk)
            && (2..=4).contains(&z.voice)
            && span > 1.6
            && (z.upward || i + 1 == lines.len())
            && matches!(
                (style, shot),
                (LyricStyle::Coast, 0 | 4 | 5) | (LyricStyle::Roma, 0 | 2 | 4)
            );
        let hold = compact || (z.quiet && !accent) || tempo.quiet > 0.89;
        let from = if hold {
            From::Hold
        } else if column || z.upward || (shot == 3 && style == LyricStyle::Roma) {
            From::Above
        } else if side == 0 {
            From::Left
        } else {
            From::Right
        };
        let mut cue = Cue {
            align: if side == 0 { Align::Left } else { Align::Right },
            anchor: [spot.edge, spot.y],
            from,
            seconds: if accent {
                0.382
            } else if answer {
                0.493
            } else {
                0.695
            },
            form: Form::Row,
            available: Some(spot.width),
        };
        if solo || column {
            cue.form = if solo { Form::Solo } else { Form::Column };
            cue.align = Align::Centre;
            let dx = if side == 0 { 0.149 } else { -0.149 };
            cue.anchor = if style == LyricStyle::Roma && shot == 3 {
                [0.50, 0.47]
            } else if column && style == LyricStyle::Coast && shot >= 4 {
                [0.492, 0.303]
            } else {
                [spot.edge + dx, spot.y.clamp(0.25, 0.75)]
            };
        } else if !hold
            && span > 1.45
            && z.voice >= 5
            && (accent
                || answer
                || z.question
                || z.upward
                || text.contains(['，', '、', ',', '。', '…']))
        {
            // A zero split requests an explicit word boundary during measurement.
            cue.form = Form::Pair {
                split: 0,
                indent: if side == 0 { 1.08 } else { -0.93 },
                answer: if accent {
                    From::Above
                } else if side == 0 {
                    From::Right
                } else {
                    From::Left
                },
            };
        }
        last = Some((i, shot, z.question));
        result.push(Some(cue));
    }
    result
}

// Boundaries are grapheme indexes. The shaping pass supplies indivisible
// advances for Latin words, combining sequences and attached punctuation.
fn breaks(
    line: &LoadedLine,
    advances: &[(usize, f32)],
    target: f32,
    pair: bool,
) -> Option<(Form, f32)> {
    let text = &line.text;
    let units = graphemes(text);
    let total = advances.iter().map(|(_, v)| *v).sum::<f32>();
    if units.len() < 2 || (!pair && total <= target) {
        return None;
    }
    let mut preferred = vec![false; units.len() + 1];
    for word in timing::word_ranges(text, &units) {
        if let Some(v) = preferred.get_mut(word.end) {
            *v = true;
        }
    }
    // TTML/YRC may time complete words, single characters or a mixture.
    // Trust group boundaries only when the spans reproduce the source.
    let mut grouping = vec![0f32; units.len() + 1];
    if line.words.len() > 1
        && line
            .words
            .iter()
            .flat_map(|(_, _, s)| s.bytes())
            .eq(text.bytes())
    {
        let mut byte = 0;
        let mut first = 0;
        for (_, _, word) in &line.words {
            byte += word.len();
            let end = units.partition_point(|g| g.end <= byte);
            if end > first + 1 && end - first <= 8 {
                grouping[first + 1..end].fill(0.32);
                grouping[end] = -0.11;
            }
            first = end;
        }
    }
    let times = timing::timeline(line, &units);
    let mut at = 0.;
    let mut choices = Vec::new();
    for &(byte, width) in advances {
        at += width;
        let n = units.partition_point(|g| g.end <= byte);
        if n == 0 || n >= units.len() {
            continue;
        }
        let before = &text[..byte];
        let after = text[byte..].trim_start();
        // Keep timed Hangul syllables independent for karaoke, but never wrap
        // within an eojeol. Protect hyphenated words and apostrophes as well.
        let next = &text[byte..];
        let word = |c: char| c.is_alphanumeric() && (!timing::cjk(c) || hangul(c));
        let join = ['-', '‐', '‑', '\'', '’', 'ʼ'];
        if (before.ends_with(word) && (next.starts_with(word) || next.starts_with(join)))
            || (before.ends_with(join) && next.starts_with(word))
        {
            continue;
        }
        if after.is_empty()
            || after.starts_with(timing::punctuation)
            || before.ends_with(['《', '“', '‘', '「', '（', '('])
        {
            continue;
        }
        let pause = (times[n].start - times[n - 1].end).clamp(0., 0.52) as f32;
        let cost = if before.ends_with(timing::punctuation) {
            -0.10
        } else if text[byte..].starts_with(char::is_whitespace) || preferred[n] {
            0.
        } else {
            0.22
        };
        // A balanced rectangle is a poor trade for a broken phrase. Keep
        // aspect particles on the verb and modifiers with the following noun.
        let cadence = if after.starts_with(['的', '地', '得', '了', '着', '著', '吗', '呢', '吧'])
        {
            0.18
        } else if before.ends_with(['过', '過', '了', '着', '吗', '呢', '吧']) {
            -0.10
        } else if before.ends_with(['的', '把', '被', '在', '和', '与', '與']) {
            0.09
        } else {
            0.
        };
        choices.push((n, at, cost + cadence + grouping[n] - pause * 0.24));
    }
    let best = |fraction: f32, lo: f32, hi: f32| {
        choices
            .iter()
            .filter(|(_, a, _)| *a >= total * lo && *a <= total * hi)
            .min_by(|a, b| {
                ((a.1 / total - fraction).abs() + a.2)
                    .total_cmp(&((b.1 / total - fraction).abs() + b.2))
            })
            .copied()
    };
    if total > target * 2.04
        && let (Some(a), Some(b)) = (best(0.33, 0.16, 0.452), best(0.67, 0.548, 0.84))
    {
        return Some((
            Form::Rows {
                first: a.0,
                second: b.0,
            },
            a.1.max(b.1 - a.1).max(total - b.1),
        ));
    }
    let (split, pos, _) = best(0.51, 0.21, 0.80)?;
    Some((
        Form::Pair {
            split,
            indent: 0.,
            answer: From::Hold,
        },
        pos.max(total - pos),
    ))
}

impl Cue {
    pub(in crate::lyrics_page::studio) fn fit(
        mut self,
        line: &LoadedLine,
        aspect: f32,
        reduced: bool,
        advances: impl FnOnce() -> Vec<(usize, f32)>,
    ) -> Self {
        let Some(max_width) = self.available else {
            return self;
        };
        if self.solo() || self.vertical() {
            return self;
        }
        let limit = if reduced {
            0.8
        } else if aspect < 1.22 {
            (max_width * 1.35).clamp(0.68, 0.85)
        } else {
            max_width
        };
        let target = (limit * aspect / 0.075).clamp(5.4, 14.5);
        let pair = matches!(self.form, Form::Pair { .. });
        let advances = advances();
        let (form, longest) = breaks(line, &advances, target, pair)
            .unwrap_or_else(|| (Form::Row, advances.iter().map(|(_, width)| *width).sum()));
        self.form = match (self.form, form) {
            (Form::Pair { indent, answer, .. }, Form::Pair { split, .. }) => Form::Pair {
                split,
                indent,
                answer,
            },
            (_, other) => other,
        };
        if longest > target * 1.10 {
            self.available = Some((max_width * longest / target).min(0.79));
            self.align = Align::Centre;
            self.anchor[0] = 0.5;
            self.anchor[1] = if self.anchor[1] > 0.56 { 0.68 } else { 0.32 };
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LyricStyle::{Coast, Roma};

    fn line(t: f64, text: &str) -> LoadedLine {
        LoadedLine {
            text: text.to_owned().into(),
            start: t,
            end: t + 2.8,
            ..Default::default()
        }
    }

    fn score(lines: &[LoadedLine], style: LyricStyle, seed: u64) -> Vec<Option<Cue>> {
        let film = CutList::compile(lines, style, seed, None);
        compile(lines, style, seed, &film, None)
    }

    #[test]
    fn a_reply_crosses_the_frame_but_fast_exchanges_stay_put() {
        let mut lines = [
            line(0., "你听见了吗？"),
            line(3., "我在这里"),
            line(6., "安静地等待"),
        ];
        for theme in [Coast, Roma] {
            let cues = score(&lines, theme, 3);
            assert_eq!(cues[0].unwrap().from, From::Left);
            assert_eq!(cues[1].unwrap().from, From::Right);
            assert_eq!(cues[2].unwrap().from, From::Hold);
        }
        lines[1].start = 0.74;
        assert_eq!(score(&lines, Coast, 3)[1].unwrap().from, From::Hold);
    }

    #[test]
    fn short_vertical_and_solo_cues_leave_manual_framing_alone() {
        let mut lines = [
            line(0., "星落"),
            line(3., "光"),
            line(6., "回到这里"),
            line(9., folia_core::INTERLUDE_TEXT),
        ];
        lines[2].framing = Some(crate::lyric_workshop::Framing::Right);
        let cues = score(&lines, Coast, 7);
        assert!(cues[0].unwrap().vertical());
        assert_eq!(cues[0].unwrap().from, From::Above);
        assert!(cues[1].unwrap().solo());
        assert!(cues[2].is_none() && cues[3].is_none());
    }

    #[test]
    fn refrains_reuse_their_side_and_the_theme_owns_the_coordinates() {
        let lines = [
            line(0., "我们再次相见"),
            line(4., "路途遥远"),
            line(14., "我们再次相见"),
        ];
        let run = |style, seed| score(&lines, style, seed);
        let first = run(Coast, 0);
        assert_eq!(first[0].unwrap().from, first[2].unwrap().from);
        assert_eq!(first[0].unwrap().anchor, run(Coast, 0)[0].unwrap().anchor);
        assert_ne!(first[0].unwrap().anchor, run(Roma, 0)[0].unwrap().anchor);
        assert_ne!(first[0].unwrap().from, run(Coast, 1 << 47)[0].unwrap().from);
    }

    #[test]
    fn captions_in_a_shallow_card_keep_a_readable_body() {
        let cue = score(&[line(0., "穿过长长的街")], Coast, 0)[0].unwrap();
        let [w, h] = cue.size(Coast, 4., 115.);
        let full = cue.size(Coast, 1.78, 800.);
        assert!(w > full[0] && w < 0.86 && h * 115. > 28.);
        assert_eq!(full, cue.size(Coast, 1.78, 400.));
        let tiny = cue.size(Coast, 0.5, 0.);
        assert!(tiny[0] <= 0.85 && tiny[1] <= 0.69);
    }

    fn words(text: &str) -> Vec<(usize, f32)> {
        let mut start = 0;
        timing::plan(text)
            .iter()
            .map(|unit| {
                let end = unit.end_byte();
                let width = text[start..end].chars().count() as f32;
                start = end;
                (end, width)
            })
            .collect()
    }

    #[test]
    fn keep_verb_and_timed_groups_together_at_similar_line_widths() {
        let sentence = line(0., "晨风吹过空荡的站台");
        let (form, _) = breaks(&sentence, &words(&sentence.text), 10., true).unwrap();
        assert!(matches!(form, Form::Pair { split: 4, .. }), "{form:?}");

        let mut timed = line(0., "站台尽头花开");
        timed.words = vec![(0., 1., "站台".into()), (1., 2.8, "尽头花开".into())];
        let (form, _) = breaks(&timed, &words(&timed.text), 10., true).unwrap();
        assert!(matches!(form, Form::Pair { split: 2, .. }), "{form:?}");
    }

    #[test]
    fn keep_hangul_and_hyphenated_words_whole_when_wrapping() {
        for word in ["그리워요", "don't", "как-нибудь", "break-in", "HelloWorld"] {
            let source = line(0., word);
            assert!(breaks(&source, &words(word), 2., true).is_none(), "{word}");
            assert!(!score(&[source], Coast, 0)[0].unwrap().vertical());
        }
        let source = line(0., "그리워요 오늘도");
        let (form, _) = breaks(&source, &words(&source.text), 5., true).unwrap();
        assert!(matches!(form, Form::Pair { split: 4, .. }));
    }

    #[test]
    fn fitting_preserves_indivisible_words_combining_marks_and_timestamps() {
        let line = line(
            0.,
            "cafe\u{301} abcd 归来的时候， moonlight 星星悄悄走过了天空",
        );
        let widths = || words(&line.text);
        let cue = score(std::slice::from_ref(&line), Coast, 0)[0].unwrap();
        for reduced in [false, true] {
            let fit = cue.fit(&line, 0.63, reduced, widths);
            let phrases = fit.phrases(&line);
            assert_eq!(phrases.len(), 3);
            assert_eq!(
                phrases
                    .iter()
                    .map(|p| &line.text[p.bytes.clone()])
                    .collect::<String>(),
                line.text
            );
            assert!(
                phrases
                    .iter()
                    .any(|p| line.text[p.bytes.clone()].contains("moonlight"))
            );
            assert!(
                phrases
                    .iter()
                    .all(|p| !line.text[p.bytes.clone()].trim_start().starts_with('，'))
            );
            let times = timing::timeline(&line, &graphemes(&line.text));
            assert_eq!(
                phrases
                    .iter()
                    .flat_map(|p| p.glyphs.iter())
                    .collect::<Vec<_>>(),
                times.iter().collect::<Vec<_>>()
            );
        }
        assert!(breaks(&line, &[], 5., true).is_none());
        let unbreakable = cue.fit(&line, 1.78, false, || vec![(line.text.len(), 31.)]);
        assert!(matches!(unbreakable.form, Form::Row));
        assert_eq!(unbreakable.anchor[0], 0.50);
        assert_eq!(unbreakable.available, Some(0.79));
    }
}

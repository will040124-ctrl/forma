//! Plan the path once, before measuring a viewport. Playback and arbitrary
//! seeks can then project the same two neighbours on either side of a line.
use super::*;
use crate::music_map::SyncMap;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    Steps,
    Ribbon,
    Pivot,
    Print,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub form: Form,
    pub day: bool,
    pub center: [f32; 2],
    pub energy: f32,
    /// First beat of the camera handoff. Lyric timestamps stay untouched.
    pub cut: f64,
    pub section: usize,
}

pub(in crate::lyrics_page::studio) struct Arrangement {
    pub cues: Vec<Cue>,
    pub(super) book: std::cell::OnceCell<super::journal::Book>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Part {
    Verse,
    Rise,
    Chorus,
    Bridge,
    Outro,
    Rest,
}

fn part(line: &LoadedLine) -> Part {
    if line.text.trim().is_empty() || line.text == folia_core::INTERLUDE_TEXT {
        return Part::Rest;
    }
    let label = line.song_part.as_deref().unwrap_or_default();
    let name = label
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    match name.as_str() {
        "verse" | "主歌" => Part::Verse,
        "prechorus" | "导歌" | "预副歌" => Part::Rise,
        "chorus" | "refrain" | "hook" | "副歌" => Part::Chorus,
        "bridge" | "桥段" | "过渡" => Part::Bridge,
        "outro" | "coda" | "尾声" => Part::Outro,
        _ if line.is_chorus => Part::Chorus,
        _ => Part::Verse,
    }
}

// Infer a refrain only if there is no supplied structure. A repeated pair
// may contain very short lines which alone would be weak evidence.
fn find_hooks(lines: &[LoadedLine], parts: &mut [Part]) {
    let keys: Vec<String> = lines
        .iter()
        .map(|l| {
            let key: String = l
                .text
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect();
            // Suppress placeholders, one-letter interjections and repeated
            // vocables such as “la la la”, even when they precede a hook.
            let mut chars = key.chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            let mut words = l
                .text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| !s.is_empty());
            let chant = words.next().is_some_and(|w| {
                w.chars().count() <= 3
                    && words.clone().next().is_some()
                    && words.all(|word| word.eq_ignore_ascii_case(w))
            });
            if chars.all(|c| c == first) || chant {
                String::new()
            } else {
                key
            }
        })
        .collect();
    let mut first = HashMap::new();
    let mut pairs = HashMap::new();
    for (i, key) in keys.iter().enumerate() {
        let n = key.chars().count();
        if n < 2 {
            continue;
        }
        let separated = |j: usize| i >= j + 2 && lines[i].start - lines[j].start >= 5.;
        if n >= 5 || (n >= 3 && key.chars().any(timing::cjk)) {
            let j = *first.entry(key).or_insert(i);
            if separated(j) && keys[i - 1] != *key {
                parts[i] = Part::Chorus;
                parts[j] = Part::Chorus;
            }
        }
        if i > 0 && keys[i - 1] != *key && !keys[i - 1].is_empty() {
            let j = *pairs.entry((&keys[i - 1], key)).or_insert(i);
            if separated(j) {
                parts[j - 1..=j].fill(Part::Chorus);
                parts[i - 1..=i].fill(Part::Chorus);
            }
        }
    }
}

pub(super) fn sung_end(line: &LoadedLine) -> f64 {
    line.words
        .iter()
        .rev()
        .find(|(_, end, text)| *end > line.start && !text.trim().is_empty())
        .map_or(line.end, |word| word.1.min(line.end))
}

struct Phrase {
    units: usize,
    length: f64,
    hold: f64,
    question: bool,
    energy: f32,
    cut: f64,
}

impl Phrase {
    fn read(line: &LoadedLine, previous: Option<&LoadedLine>, music: Option<&SyncMap>) -> Self {
        // One sung cluster per CJK syllable or connected alphabetic word.
        let mut units = 0;
        let mut latin = false;
        for c in line.text.chars() {
            let east = timing::cjk(c);
            let word = !east && c.is_alphanumeric();
            units += usize::from(east || (word && !latin));
            latin = word;
        }
        let length = (sung_end(line) - line.start).max(0.08);
        // LRC often has a single synthetic span covering the entire line.
        let hold = if line.words.len() > 1 {
            line.words
                .iter()
                .rev()
                .find(|w| !w.2.trim().is_empty())
                .map_or(0., |w| (w.1 - w.0) / length)
        } else {
            0.
        };
        let punch = line.text.contains(['!', '！']);
        let density = (units as f32 / length as f32 * 0.23 + 0.13 + if punch { 0.16 } else { 0. })
            .clamp(0., 1.);
        let mut energy = density;
        let mut cut = line.start;
        if let Some(map) =
            music.filter(|m| (0.0..m.map.duration()).contains(&(line.start + m.offset)))
        {
            let lead = previous.map_or(0., |p| ((line.start - p.start) * 0.30).clamp(0., 0.2));
            cut = map.cut(line.start).clamp(line.start - lead, line.start);
            let mut level = 0.;
            let mut peak = map.motion(cut).accent;
            for fraction in [0., 0.25, 0.5, 0.75] {
                let m = map.motion(line.start + length * fraction);
                level += m.energy * (1. - m.quiet);
                peak = peak.max(m.accent);
            }
            energy = (0.4 * density + 0.1 * level + 0.2 * peak).clamp(0., 1.);
        }
        Self {
            units,
            length,
            hold,
            question: line.text.contains(['?', '？', '吗', '誰', '谁']),
            energy,
            cut,
        }
    }

    fn form(&self, part: Part, answer: bool) -> Form {
        if part == Part::Chorus {
            return Form::Print;
        }
        if part == Part::Rest || self.units > 15 || self.question {
            return Form::Steps;
        }
        if self.units <= 3
            || (self.units <= 6
                && (answer
                    || part == Part::Bridge
                    || self.hold > 0.465
                    || (self.length > 4.1 && self.hold > 0.32)))
        {
            return Form::Pivot;
        }
        if part == Part::Rise
            || (part != Part::Outro
                && (self.energy > 0.58 || (self.length < 3.4 && self.hold > 0.31)))
        {
            return Form::Ribbon;
        }
        Form::Steps
    }
}

// Never fold the path back over ink still inside the five-page window.
// A returning ribbon drops one row before reversing its reading direction.
fn advance(cues: &[Cue], form: Form, side: f32) -> [f32; 2] {
    let Some(last) = cues.last() else {
        return [0., 0.];
    };
    let [x, y] = last.center;
    let [dx, dy] = match form {
        Form::Steps => [0.38, 0.82],
        Form::Ribbon => [1.58, 0.18],
        Form::Pivot => [0.75, 0.84],
        Form::Print => [1.04, 0.88],
    };
    let next_x = x + side * dx;
    let mut next_y = y + dy;
    for other in cues.iter().rev().take(2) {
        if (next_x - other.center[0]).abs() < 1.55 {
            next_y = next_y.max(other.center[1] + 0.82);
        }
    }
    [next_x, next_y]
}

impl Arrangement {
    pub(in crate::lyrics_page::studio) fn compile(
        lines: &[LoadedLine],
        music: Option<&SyncMap>,
    ) -> Self {
        let mut parts = lines.iter().map(part).collect::<Vec<_>>();
        if !lines
            .iter()
            .any(|l| l.is_chorus || l.song_part.as_deref().is_some_and(|s| !s.trim().is_empty()))
        {
            find_hooks(lines, &mut parts);
        }
        let mut cues: Vec<Cue> = Vec::with_capacity(lines.len());
        let mut section = 0;
        let mut side = 1.;
        let mut asked = false;
        for (i, line) in lines.iter().enumerate() {
            let prev = i.checked_sub(1).map(|j| &lines[j]);
            let phrase = Phrase::read(line, prev, music);
            let part = parts[i];
            let mut answer = false;
            if let Some(last) = prev {
                let gap = line.start - sung_end(last);
                if part != parts[i - 1] || gap > 2.4 {
                    section += 1;
                }
                let voice =
                    matches!((&last.agent_id, &line.agent_id), (Some(a), Some(b)) if a != b);
                answer = gap < 2.2 && (asked || voice);
            }
            let form = phrase.form(part, answer);
            if let Some(last) = cues.last() {
                if last.center[0].abs() > 2.5 {
                    side = -last.center[0].signum();
                } else if answer
                    || section != last.section
                    || (form == Form::Steps && last.form == Form::Steps)
                {
                    side = -side;
                }
            }
            cues.push(Cue {
                form,
                day: part == Part::Chorus,
                center: advance(&cues, form, side),
                cut: phrase.cut,
                energy: phrase.energy,
                section,
            });
            asked = phrase.question;
        }
        Self {
            cues,
            book: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: f64, text: &str) -> LoadedLine {
        LoadedLine {
            text: text.into(),
            start: t,
            end: t + 3.,
            ..Default::default()
        }
    }

    #[test]
    fn separated_refrains_survive_case_and_punctuation_but_adjacent_echoes_stay_dark() {
        let lines = [
            "Here we are!",
            "还在",
            "等你",
            "嗯",
            "here we are",
            "还在",
            "等你",
            "goodnight",
            "goodnight",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, text)| line(i as f64 * 3., text))
        .collect::<Vec<_>>();
        let score = Arrangement::compile(&lines, None);
        assert_eq!(
            score.cues.iter().map(|c| c.day).collect::<Vec<_>>(),
            [true, true, true, false, true, true, true, false, false]
        );
        assert_eq!(score.cues[1].form, Form::Print);
        assert_eq!(score.cues[4].section, 2);
        assert_eq!(score.cues, Arrangement::compile(&lines, None).cues);
        let echo = [line(0., "La-la-la"), line(3., "…"), line(8., "la la la")];
        assert!(
            Arrangement::compile(&echo, None)
                .cues
                .iter()
                .all(|c| !c.day)
        );
    }

    #[test]
    fn labeled_sections_override_repeated_text_and_synthetic_holds() {
        let mut lines = ["Verse", "Pre-Chorus", "Bridge", "Chorus", "副歌", "Outro"]
            .into_iter()
            .enumerate()
            .map(|(i, label)| {
                let mut l = line(i as f64 * 3., "前路还很远");
                l.song_part = Some(label.into());
                l.words = vec![(l.start, l.end, l.text.clone())];
                l
            })
            .collect::<Vec<_>>();
        lines[0].is_chorus = true;
        let score = Arrangement::compile(&lines, None);
        assert_eq!(
            score.cues.iter().map(|c| c.form).collect::<Vec<_>>(),
            [
                Form::Steps,
                Form::Ribbon,
                Form::Pivot,
                Form::Print,
                Form::Print,
                Form::Steps
            ]
        );
        assert_eq!(score.cues[3].section, score.cues[4].section);
    }

    #[test]
    fn questions_get_a_counterpoint_and_a_sustained_ending_has_a_pivot() {
        let mut held = line(8., "沙漠里的海");
        held.words = vec![(8., 9., "沙漠里的".into()), (9., 11., "海".into())];
        let mut lines = vec![
            line(0., "Where did you go?"),
            line(3., "Into the far blue distance"),
            held,
        ];
        let score = Arrangement::compile(&lines, None);
        assert_eq!(score.cues[1].form, Form::Pivot);
        assert_eq!(score.cues[2].form, Form::Pivot);
        lines[0].text = "Where I left it".into();
        lines[2].words.clear();
        let plain = Arrangement::compile(&lines, None);
        assert_eq!(plain.cues[1].form, Form::Steps);
        assert_eq!(plain.cues[2].form, Form::Steps);
    }

    #[test]
    fn chronological_path_keeps_the_two_visible_neighbours_clear() {
        let lines = (0..180)
            .map(|i| {
                let mut l = line(i as f64 * 3., "途中没有风");
                l.song_part = Some(
                    [
                        "Pre-Chorus",
                        "Pre-Chorus",
                        "Bridge",
                        "Chorus",
                        "Verse",
                        "Verse",
                    ][i % 6]
                        .into(),
                );
                l
            })
            .collect::<Vec<_>>();
        let score = Arrangement::compile(&lines, None);
        for (i, c) in score.cues.iter().enumerate() {
            for previous in &score.cues[i.saturating_sub(2)..i] {
                assert!(
                    (c.center[0] - previous.center[0]).abs() > 1.5
                        || c.center[1] - previous.center[1] >= 0.8
                );
            }
        }
    }

    #[test]
    fn beat_anticipation_changes_camera_time_only_and_handles_offset() {
        let mut map = crate::music_map::tests::pulses(40);
        map.offset = 0.1;
        let lines = [
            line(0., "Across the sky"),
            line(4.13, "Beyond the horizon"),
            line(30.1, "The end"),
        ];
        let score = Arrangement::compile(&lines, Some(&map));
        assert!((score.cues[1].cut - 4.).abs() < 0.0001);
        assert_eq!(lines[1].start, 4.13);
        assert_eq!(score.cues[2].cut, lines[2].start);
        assert!(score.cues.iter().all(|c| (0.0..=1.).contains(&c.energy)));
        assert!(Arrangement::compile(&[], None).cues.is_empty());
    }
}

//! Build a single seekable edit, in song seconds. A chorus is a span, never
//! one camera change per line. Preserve the small authored edit for short reels.
use super::{LoadedLine, vocal};
use std::collections::HashMap;

pub(super) const HORIZON: u8 = 6;
pub(super) const FRACTURE: u8 = 7;
pub(super) const DAYLIGHT: u8 = 8;
pub(super) const REST: u8 = 4;
const MIN_CUT: f64 = 0.92;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    Verse,
    Lift,
    Chorus,
    Bridge,
    Rest,
    Outro,
}

fn part(line: &LoadedLine, repeated: bool) -> Part {
    if !vocal(line) {
        return Part::Rest;
    }
    let name = line
        .song_part
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace());
    match name {
        "pre-chorus" | "prechorus" | "pre chorus" | "lift" | "预副歌" => Part::Lift,
        "chorus" | "refrain" | "hook" | "副歌" => Part::Chorus,
        "bridge" | "桥段" | "过桥" => Part::Bridge,
        "outro" | "coda" | "尾声" => Part::Outro,
        "verse" | "主歌" => Part::Verse,
        "instrumental" | "interlude" | "intro" | "间奏" | "前奏" => Part::Rest,
        _ if line.is_chorus || repeated => Part::Chorus,
        _ => Part::Verse,
    }
}

// Require a repeated pair of distinct lines, well separated in time. Ignore
// punctuation and case, but never promote a single repeated ad-lib.
fn recurring(lines: &[LoadedLine]) -> Vec<bool> {
    let keys: Vec<String> = lines
        .iter()
        .map(|line| {
            if !vocal(line) {
                return String::new();
            }
            line.text
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        })
        .collect();
    let mut found = vec![false; lines.len()];
    let mut first = HashMap::new();
    for (i, pair) in keys.windows(2).enumerate() {
        if pair[0] == pair[1]
            || pair.iter().any(|s| s.chars().count() < 2)
            || lines[i + 1].start - lines[i].end > 2.8
        {
            continue;
        }
        let j = *first.entry((&pair[0], &pair[1])).or_insert(i);
        if i > j + 1 && lines[i].start - lines[j + 1].end >= 6. {
            found[j..j + 2].fill(true);
            found[i..i + 2].fill(true);
        }
    }
    found
}

#[derive(Clone, Copy)]
pub(super) struct Section {
    pub(super) at: f64,
    pub(super) part: Part,
}
pub(super) fn sections(lines: &[LoadedLine]) -> Vec<Section> {
    let repeated = recurring(lines);
    let mut list = Vec::<Section>::new();
    let mut prior: Option<&LoadedLine> = None;
    let mut until = 0f64;
    for (line, matched) in lines.iter().zip(repeated) {
        let at = line.start.max(0.);
        let kind = part(line, matched);
        if at - until > 2.8 && list.last().is_none_or(|s| s.part != Part::Rest) {
            list.push(Section {
                at: until,
                part: Part::Rest,
            });
        }
        // Some documents use one div per line. A change of block on its own
        // isn't evidence of a new refrain. Require an actual breath as well.
        let restart = kind == Part::Chorus
            && at - until > 1.25
            && prior.is_some_and(
                |p| matches!((p.block_index,line.block_index),(Some(a),Some(b)) if a!=b),
            );
        if restart || list.last().is_none_or(|s| s.part != kind) {
            list.push(Section { at, part: kind });
        }
        until = until.max(line.end);
        prior = Some(line);
    }
    list
}

pub(super) fn compile(
    lines: &[LoadedLine],
    seed: u64,
    music: Option<&crate::music_map::SyncMap>,
) -> Vec<(f64, u8)> {
    let sections = sections(lines);
    let returns = sections.iter().filter(|s| s.part == Part::Chorus).count();
    let mut ordinal = 0;
    let mut cuts: Vec<(f64, u8)> = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let at = section.at;
        let cut = |t: f64, cuts: &[(f64, u8)]| {
            let Some(&(last, _)) = cuts.last() else {
                return 0.;
            };
            let snapped = music.map_or(t, |m| m.cut(t));
            if snapped - last >= MIN_CUT {
                snapped
            } else {
                t
            }
        };
        let end = sections.get(i + 1).map_or(f64::INFINITY, |s| s.at);
        let mut shot = match section.part {
            Part::Chorus => {
                ordinal += 1;
                match (ordinal, returns) {
                    (_, 1) => FRACTURE,
                    (1, _) => HORIZON,
                    (n, total) if n == total => DAYLIGHT,
                    _ => FRACTURE,
                }
            }
            Part::Lift => 2,
            Part::Rest | Part::Bridge => REST,
            Part::Outro => {
                if returns > 1 {
                    DAYLIGHT
                } else {
                    HORIZON
                }
            }
            Part::Verse => 1,
        };
        if end - at < MIN_CUT || cuts.last().is_some_and(|&(prev, _)| at - prev < MIN_CUT) {
            continue;
        }
        if section.part != Part::Verse {
            if cuts.last().is_none_or(|&(_, k)| k != shot) {
                cuts.push((cut(at, &cuts), shot));
            }
            continue;
        }
        // Verses cut on phrase starts. A dense verse holds its plate across
        // more lines, leaving the large movements to the returns.
        let start = lines.partition_point(|l| l.start < at);
        let mut target = at;
        for (offset, line) in lines[start..].iter().enumerate() {
            if line.start >= end {
                break;
            }
            if line.start < target || (offset > 0 && end - line.start < 2.4) {
                continue;
            }
            let key = seed.rotate_left(((start + offset) * 13) as u32);
            let pool = [1, 3, 0, 5, 2];
            let mut choice = key as usize % pool.len();
            if cuts.last().is_some_and(|&(_, k)| k == pool[choice]) {
                choice = (choice + 1) % pool.len()
            }
            shot = pool[choice];
            cuts.push((cut(line.start, &cuts), shot));
            let hold = music
                .and_then(|m| m.hold(line.start))
                .unwrap_or_else(|| 3.6 + ((key >> 8) % 19) as f64 / 10.);
            target = line.start + hold;
        }
    }
    cuts
}

// Alternate tracks (translation, romanization) and the finishing steps every parser shares.

use folia_core::Line;

use crate::words;

const MATCH_WINDOW: f64 = 1.0;

/// One timed text entry of an alternate track.
#[derive(Debug, Clone)]
pub struct Entry {
    pub start: f64,
    pub end: Option<f64>,
    pub text: String,
}

/// Pairs each start time with an entry within ±1 s; closest pairs are settled first and each side is used once.
pub fn match_entries(starts: &[f64], entries: &[Entry]) -> Vec<Option<String>> {
    let mut matched = vec![None; starts.len()];
    let mut candidates = Vec::new();
    for (line, &start) in starts.iter().enumerate() {
        let first = entries.partition_point(|entry| entry.start < start - MATCH_WINDOW);
        for (index, entry) in entries.iter().enumerate().skip(first) {
            if entry.start >= start + MATCH_WINDOW {
                break;
            }
            let diff = (entry.start - start).abs();
            if diff < MATCH_WINDOW {
                // Malformed files can have thousands of identical timestamps.
                // Bound the pair list before it can grow quadratically.
                if candidates.len() >= 131_072 {
                    drop(candidates);
                    match_dense(starts, entries, &mut matched);
                    return matched;
                }
                candidates.push((diff, line, index));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut entry_taken = vec![false; entries.len()];
    for (_, line, index) in candidates {
        if matched[line].is_none() && !entry_taken[index] {
            entry_taken[index] = true;
            matched[line] = Some(entries[index].text.clone());
        }
    }
    matched
}

/// For exceptionally dense input give exact matches priority, then pair
/// remaining starts to their closest unused neighbour in O(n log n) time and linear space.
fn match_dense(starts: &[f64], entries: &[Entry], matched: &mut [Option<String>]) {
    use std::collections::BTreeSet;

    let mut free: BTreeSet<_> = (0..entries.len()).collect();
    for exact in [true, false] {
        for (slot, &start) in matched.iter_mut().zip(starts) {
            if slot.is_some() || free.is_empty() {
                continue;
            }
            let split = entries.partition_point(|entry| entry.start < start);
            let before = free.range(..split).next_back();
            let after = free.range(split..).next();
            let delta = |idx: usize| (entries[idx].start - start).abs();
            let Some(&idx) = before.into_iter().chain(after).min_by(|&&a, &&b| delta(a).total_cmp(&delta(b))) else {
                continue;
            };
            if delta(idx) < MATCH_WINDOW && (!exact || entries[idx].start == start) {
                *slot = Some(entries[idx].text.clone());
                free.remove(&idx);
            }
        }
    }
}

/// Sorts lines by start, attaches alternate tracks where a line has none yet, and inserts interludes.
pub fn finish(mut lines: Vec<Line>, translation: &[Entry], romanization: &[Entry]) -> Vec<Line> {
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    attach_readings(&mut lines, translation, romanization);
    words::insert_interludes(lines)
}

/// Embedded TTML readings take precedence. Never attach a sidecar timestamp
/// to a synthetic pause, and keep existing translations on the same line.
pub fn attach_readings(lines: &mut [Line], translation: &[Entry], romanization: &[Entry]) {
    if translation.is_empty() && romanization.is_empty() {
        return;
    }
    let starts: Vec<f64> =
        lines.iter().filter(|line| line.text != folia_core::INTERLUDE_TEXT).map(|line| line.start).collect();
    let translations = match_entries(&starts, translation);
    let romanizations = match_entries(&starts, romanization);
    for ((line, t), r) in
        lines.iter_mut().filter(|l| l.text != folia_core::INTERLUDE_TEXT).zip(translations).zip(romanizations)
    {
        line.translation = line.translation.take().filter(|t| !t.trim().is_empty()).or(t);
        line.romanization = line.romanization.take().filter(|r| !r.trim().is_empty()).or(r);
    }
}

/// Sorts entries by start time, keeping the file order of equal times.
pub fn sorted(mut entries: Vec<Entry>) -> Vec<Entry> {
    entries.sort_by(|a, b| a.start.total_cmp(&b.start));
    entries
}

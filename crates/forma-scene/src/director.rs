//! A compact, seekable performance plan. No decoder, file I/O or song text
//! belongs here. Input levels are short windows from the player's rhythm cache.
use super::{Frame, Look, Theme, smooth};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub strength: f32,
    pub sync: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            strength: 1.,
            sync: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Intro,
    Verse,
    Chorus,
    Break,
    Peak,
    Outro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    Authored,
    Reprise,
    Instrumental,
    Energy,
    Timing,
}

#[derive(Clone, Copy)]
pub struct Line {
    pub start: f64,
    pub end: f64,
    /// Zero means too short or otherwise unsuitable for identifying refrains.
    pub signature: u64,
    pub part: Option<Part>,
}

#[derive(Debug, Clone, Copy)]
pub struct Section {
    pub start: f64,
    pub part: Part,
    pub evidence: Evidence,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub sections: Vec<Section>,
    pub duration: f64,
    // A one-second envelope sustains a phrase without following individual hits.
    envelope: Vec<f32>,
}

impl Default for Plan {
    fn default() -> Self {
        Self::analyse(240., Vec::new(), Vec::new())
    }
}

fn mean(levels: &[f32], range: std::ops::Range<usize>) -> f32 {
    let samples = levels.get(range).unwrap_or_default();
    samples.iter().sum::<f32>() / samples.len().max(1) as f32
}

fn normalize(levels: &mut [f32]) -> bool {
    if levels.len() < 8 {
        return false;
    }
    let raw = levels.to_vec();
    for (i, x) in levels.iter_mut().enumerate() {
        *x = mean(&raw, i.saturating_sub(2)..(i + 3).min(raw.len()));
    }
    let mut sorted = levels.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    let low = sorted[sorted.len() / 10];
    let high = sorted[sorted.len() * 9 / 10];
    if high - low < 0.055 {
        return false;
    }
    for x in levels.iter_mut() {
        *x = ((*x - low) / (high - low)).clamp(0., 1.);
    }
    true
}

// Detect repeated adjacent lines separated by at least a phrase. A repeated
// filler word or one line sung twice back-to-back is insufficient on its own.
fn reprises(lines: &[Line]) -> Vec<bool> {
    let mut result = vec![false; lines.len()];
    let mut seen = HashMap::new();
    for (i, pair) in lines.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        if a.signature == 0
            || b.signature == 0
            || b.start - a.end > 6.
            || a.signature == b.signature
        {
            continue;
        }
        let at = *seen.entry((a.signature, b.signature)).or_insert(i);
        if at + 1 < i && a.start - lines[at].start > 10. {
            result[at..=at + 1].fill(true);
            result[i..=i + 1].fill(true);
        }
    }
    result
}

impl Plan {
    /// 'levels' contains one finite energy estimate per second, or is empty.
    /// Runtime and allocations are bounded even for very long spoken recordings.
    pub fn analyse(duration: f64, mut lines: Vec<Line>, mut levels: Vec<f32>) -> Self {
        let length = if duration.is_finite() && duration > 0. {
            duration
        } else {
            240.
        };
        lines.truncate(16_384);
        lines
            .retain(|l| l.start.is_finite() && l.end.is_finite() && l.start < length && l.end > 0.);
        lines.sort_by(|a, b| a.start.total_cmp(&b.start));
        for line in &mut lines {
            line.start = line.start.max(0.);
            line.end = line.end.clamp(line.start, length);
        }
        levels.truncate(3600.min(length.ceil() as usize));
        if levels.iter().any(|v| !v.is_finite()) || !normalize(&mut levels) {
            levels.clear();
        }
        let mut sections: Vec<Section> = Vec::new();
        let mut add = |at: f64, part: Part, evidence: Evidence| {
            if at >= length {
                return;
            }
            if let Some(last) = sections.last_mut() {
                if last.part == part {
                    if evidence == Evidence::Authored {
                        last.evidence = evidence;
                    }
                    return;
                }
                if at <= last.start + 0.01 {
                    if evidence == Evidence::Authored || last.evidence != Evidence::Authored {
                        last.part = part;
                        last.evidence = evidence;
                    }
                    return;
                }
            }
            sections.push(Section {
                start: at,
                part,
                evidence,
            });
        };
        if let Some(first) = lines.first() {
            let repeated = reprises(&lines);
            if first.start >= 2.0 {
                add(0., Part::Intro, Evidence::Instrumental);
            }
            let mut last_end: f64 = 0.;
            for (i, line) in lines.iter().enumerate() {
                if i > 0 && line.start - last_end >= 6.5 {
                    add(last_end, Part::Break, Evidence::Instrumental);
                }
                let start = if i == 0 && first.start < 2. {
                    0.
                } else {
                    line.start
                };
                let front = start as usize;
                let level = mean(&levels, front..(front + 6).min(levels.len()));
                let (part, evidence) = if let Some(part) = line.part {
                    (part, Evidence::Authored)
                } else if repeated[i] {
                    (Part::Chorus, Evidence::Reprise)
                } else if level >= 0.82 && start > length * 0.12 && lines.len() > 3 {
                    (Part::Chorus, Evidence::Energy)
                } else {
                    (Part::Verse, Evidence::Timing)
                };
                add(start, part, evidence);
                last_end = last_end.max(line.end);
            }
            if length - last_end >= 3.5 {
                add(last_end, Part::Outro, Evidence::Instrumental);
            }
        } else if !levels.is_empty() {
            let mut hi = false;
            for at in (0..levels.len()).step_by(6) {
                let level = mean(&levels, at..(at + 6).min(levels.len()));
                hi = level >= if hi { 0.58 } else { 0.73 };
                let part = if at == 0 && level < 0.58 {
                    Part::Intro
                } else if at as f64 > length * 0.82 && level < 0.31 {
                    Part::Outro
                } else if level < 0.18 {
                    Part::Break
                } else if hi {
                    Part::Chorus
                } else {
                    Part::Verse
                };
                add(at as f64, part, Evidence::Energy);
            }
        } else {
            add(0., Part::Verse, Evidence::Timing);
        }
        // Suppress very short inferred excursions between two longer phrases.
        // Never remove a supplied section or change the first/last boundary.
        let mut compact: Vec<Section> = Vec::with_capacity(sections.len());
        for (i, &section) in sections.iter().enumerate() {
            let next = sections.get(i + 1);
            if i > 0
                && matches!(section.evidence, Evidence::Timing | Evidence::Energy)
                && next.is_some_and(|s| {
                    s.start - section.start < 2.6
                        && compact.last().is_some_and(|prev| prev.part == s.part)
                })
            {
                continue;
            }
            if compact.last().is_none_or(|p| p.part != section.part) {
                compact.push(section);
            }
        }
        let mut sections = compact;
        // Pick the strongest late refrain, keeping the authored vocals intact.
        // A manually labelled Peak always wins. For a long chorus only its
        // latter phrase is highlighted, so the chorus entrance stays visible.
        if !sections.iter().any(|s| s.part == Part::Peak) && length > 20. {
            let mut best = None;
            for (i, s) in sections.iter().enumerate() {
                let end = sections.get(i + 1).map_or(length, |n| n.start);
                if s.part != Part::Chorus || end - s.start < 4. || end < length * 0.48 {
                    continue;
                }
                let energy = mean(
                    &levels,
                    (s.start as usize).min(levels.len())..(end.ceil() as usize).min(levels.len()),
                );
                let score = energy as f64 * 0.65 + (end / length) * 0.35;
                if best.is_none_or(|(_, v, _)| score >= v) {
                    best = Some((i, score, end));
                }
            }
            if let Some((i, _, end)) = best {
                let start = sections[i].start;
                let target = start + (end - start) * 0.48;
                let at = lines
                    .iter()
                    .find(|l| l.start >= target && l.start < end - 2.5)
                    .map_or(target, |l| l.start);
                if end - start >= 7.0 {
                    sections.insert(
                        i + 1,
                        Section {
                            start: at,
                            part: Part::Peak,
                            evidence: if levels.is_empty() {
                                Evidence::Timing
                            } else {
                                Evidence::Energy
                            },
                        },
                    );
                } else if sections[..i].iter().any(|s| s.part == Part::Chorus) {
                    sections[i].part = Part::Peak;
                    sections[i].evidence = if levels.is_empty() {
                        Evidence::Timing
                    } else {
                        Evidence::Energy
                    };
                }
            }
        }
        Self {
            sections,
            duration: length,
            envelope: levels,
        }
    }

    pub fn at(&self, time: f64) -> usize {
        self.sections
            .partition_point(|p| p.start <= time)
            .saturating_sub(1)
    }
    pub fn has_cues(&self) -> bool {
        self.sections.len() > 1
            || !self.envelope.is_empty()
            || self.sections[0].evidence == Evidence::Authored
    }
    pub fn level(&self, time: f64) -> f32 {
        let t = time.max(0.);
        let i = t as usize;
        if let Some(&a) = self.envelope.get(i) {
            let b = self.envelope.get(i + 1).copied().unwrap_or(a);
            a + (b - a) * smooth(t.fract() as f32)
        } else {
            0.5
        }
    }
    /// Build a time warp once per song/theme pairing. Restrict each move to
    /// 28% of both neighbours' distances, preserving the order of short shots.
    pub fn cuts(&self, theme: &Theme) -> Cuts {
        let mut times = Vec::with_capacity(theme.shots.len() + 1);
        times.extend(
            theme
                .shots
                .iter()
                .map(|s| (s.at / theme.duration) * self.duration),
        );
        times.push(self.duration);
        let mut anchors = vec![(0., 0.)];
        for w in times.windows(3) {
            let reach = (0.28 * (w[1] - w[0]).min(w[2] - w[1])).min(8.);
            let first = self.sections.partition_point(|s| s.start < w[1] - reach);
            let found = self.sections[first..]
                .iter()
                .take_while(|s| s.start <= w[1] + reach)
                .min_by(|a, b| (a.start - w[1]).abs().total_cmp(&(b.start - w[1]).abs()));
            anchors.push((found.map_or(w[1], |cue| cue.start), w[1]));
        }
        anchors.push((self.duration, self.duration));
        Cuts(anchors)
    }
    /// The cue is sampled entirely from transport time, so seeks and reverse
    /// scrubs never have to replay past frames or mutate a smoothing filter.
    pub fn sample(&self, position: f64, strength: f32) -> Direction {
        if !self.has_cues() || strength <= 0. || !position.is_finite() {
            return Direction::default();
        }
        let now = position.clamp(0., self.duration);
        let i = self.at(now);
        let s = self.sections[i];
        let next = self.sections.get(i + 1).map_or(self.duration, |s| s.start);
        let prev = if i > 0 { self.sections[i - 1] } else { s };
        let (from, to, boundary, span) = if i > 0 && now - s.start < (next - s.start) * 0.5 {
            (
                prev.part,
                s.part,
                s.start,
                (s.start - prev.start).min(next - s.start),
            )
        } else if let Some(entry) = self.sections.get(i + 1) {
            let end = self.sections.get(i + 2).map_or(self.duration, |s| s.start);
            (
                s.part,
                entry.part,
                entry.start,
                (end - next).min(next - s.start),
            )
        } else {
            (s.part, s.part, s.start, 1.)
        };
        let width = (span * 0.42).clamp(0.001, 2.4);
        let t = smooth(((now - boundary + width) / (2. * width)).clamp(0., 1.) as f32);
        let a = from.mood();
        let b = to.mood();
        let mut mood: [f32; 5] = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        let swell = self.level(now) - 0.5;
        mood[0] += swell * 0.085;
        mood[2] += swell * 0.016;
        // A slow loss of direct light in the coda. Always retain the ink.
        if s.part == Part::Outro && i + 1 == self.sections.len() {
            mood[0] -=
                smooth(((now - s.start) / (next - s.start).max(0.1)).clamp(0., 1.) as f32) * 0.19;
        }
        Direction {
            mood,
            strength: strength.clamp(0., 1.),
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct Cuts(Vec<(f64, f64)>);
impl Cuts {
    pub fn remap(&self, position: f64) -> f64 {
        let i = self.0.partition_point(|(t, _)| *t <= position);
        if i == 0 || i == self.0.len() {
            return position;
        }
        let (a, u) = self.0[i - 1];
        let (b, v) = self.0[i];
        u + (position - a) / (b - a) * (v - u)
    }
}

impl Part {
    fn mood(self) -> [f32; 5] {
        // exposure, colour temperature, lens, diffusion, pen pressure.
        match self {
            Self::Intro => [-0.17, -0.14, -0.018, 0.16, -0.05],
            Self::Verse => [0., 0., 0., 0., 0.],
            Self::Chorus => [0.115, 0.105, 0.021, -0.09, 0.095],
            Self::Break => [-0.22, -0.09, -0.012, 0.22, 0.],
            Self::Peak => [0.245, 0.255, 0.038, -0.165, 0.185],
            Self::Outro => [-0.14, -0.115, 0.006, 0.19, 0.06],
        }
    }
}

#[derive(Default, Debug, Copy, Clone)]
pub struct Direction {
    mood: [f32; 5],
    strength: f32,
}
impl Direction {
    pub fn apply(self, mut frame: Frame) -> Frame {
        if self.strength > 0. {
            self.light(&mut frame.from);
            self.light(&mut frame.to);
        }
        frame
    }
    fn light(self, v: &mut Look) {
        let [light, heat, zoom, diffuse, pressure] = self.mood.map(|k| k * self.strength);
        let rain = v.kind[0] == 2.;
        let heat = if rain { -0.55 * heat } else { heat };
        v.sun[3] = (v.sun[3] * (1. + light)).clamp(0.03, 4.);
        v.grade[3] = v.sun[3];
        v.grade[0] = (v.grade[0] * (1. + heat * 0.72)).clamp(0., 4.);
        v.grade[1] = (v.grade[1] * (1. - heat * 0.22)).clamp(0., 4.);
        v.grade[2] = (v.grade[2] * (1. - heat * 0.91)).clamp(0., 4.);
        v.eye[3] = (v.eye[3] * (1. + zoom)).clamp(0.45, 2.5);
        v.sun[1] = (v.sun[1] - heat * 0.12).clamp(-1., 1.);
        v.weather[0] = (v.weather[0] + diffuse * 0.39).clamp(0., 1.);
        v.optics[0] = (v.optics[0] * (1. + diffuse)).clamp(0.2, 3.);
        v.optics[3] = (v.optics[3] * (1. + light * 1.45)).clamp(0., 3.);
        v.ink[3] = (v.ink[3] * (1. + pressure)).clamp(0.2, 2.);
    }
}

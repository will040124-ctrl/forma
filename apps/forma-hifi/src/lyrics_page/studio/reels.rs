//! Camera and type are sampled from one transport. Film time is piecewise
//! Hermite-mapped to lyrical onsets, without integrating a per-frame clock.
use super::{
    LoadedLine, LyricStyle, Page, Placement, Rect,
    director::{Block, Frame},
};
use crate::lyric_backdrop::pigment::mix;
pub(super) mod cinema;
#[cfg(feature = "cinema-preview")]
mod cutlist;
mod mad;
#[cfg(feature = "cinema-preview")]
pub(super) mod staging;
#[cfg(feature = "cinema-preview")]
pub(super) mod veil;
#[cfg(feature = "mad-studies")]
mod studies;

// Coast and MAD share the beat analysis but not the visual score.
pub(super) fn cache_slot(style: LyricStyle) -> usize {
    match style {
        LyricStyle::Roma => 0,
        LyricStyle::Album => 1,
        LyricStyle::Mad => 2,
        LyricStyle::Coast => 3,
        _ => unreachable!("not a film style"),
    }
}
#[cfg(windows)]
pub(super) mod native;
mod roma;

pub(super) fn enabled(style: LyricStyle) -> bool {
    matches!(
        style,
        LyricStyle::Roma | LyricStyle::Album | LyricStyle::Mad | LyricStyle::Coast
    )
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pigments {
    pub ink: u32,
    pub paper: u32,
    pub field: u32,
    pub spot: u32,
}

fn chroma(c: u32) -> i32 {
    let [r, g, b] = [16, 8, 0].map(|shift| ((c >> shift) & 255) as i32);
    r.max(g).max(b) - r.min(g).min(b)
}

impl Pigments {
    pub fn from_cover(swatches: [u32; 6]) -> Self {
        // Palette order is coverage order. Skip a neutral photo border when
        // choosing the ground. A truly monochrome album stays monochrome.
        let field = swatches
            .iter()
            .copied()
            .find(|&c| chroma(c) >= 39)
            .unwrap_or(swatches[0]);
        let contrast = |c: u32| {
            let d = [16, 8, 0].map(|j| ((c >> j) & 255) as i32 - ((field >> j) & 255) as i32);
            // Chromatic distance weighted above mere brightness.
            (d[0] - d[1]).pow(2)
                + (d[1] - d[2]).pow(2)
                + (d[2] - d[0]).pow(2)
                + (d[0] + d[1] + d[2]).pow(2) / 8
        };
        let alt = swatches
            .into_iter()
            .max_by_key(|&c| {
                // Prefer a distinct second ink to a white margin or an unlit corner.
                let distance = contrast(c);
                (
                    chroma(c) >= 64 && distance >= 8000,
                    distance + chroma(c).pow(2) / 2,
                )
            })
            .unwrap();
        let mono = swatches.iter().all(|&c| chroma(c) < 12);
        let ink = mix(if mono { 0x090909 } else { 0x08090c }, field, 0.052);
        let paper = mix(if mono { 0xf6f6f6 } else { 0xfff9e9 }, swatches[0], 0.047);
        let spot = if contrast(alt) < 4200 {
            if lighter(field) { ink } else { paper }
        } else {
            alt
        };
        Self {
            ink,
            paper,
            field,
            spot,
        }
    }

    pub fn legible(self, on: u32) -> u32 {
        let base = if lighter(on) { self.ink } else { self.paper };
        if crate::visual::wcag_contrast_ratio(base, on) >= 4.5 {
            return base;
        }
        if crate::visual::wcag_contrast_ratio(0, on)
            > crate::visual::wcag_contrast_ratio(0xffffff, on)
        {
            0
        } else {
            0xffffff
        }
    }
}

fn lighter(c: u32) -> bool {
    crate::visual::wcag_contrast_ratio(c, 0) > crate::visual::wcag_contrast_ratio(c, 0xffffff)
}

pub(super) fn layout(
    style: LyricStyle,
    zone: Rect,
    widths: &[f32],
    focus: usize,
    motif: usize,
    plate: Option<u8>,
) -> Vec<Placement> {
    let mad = style.uses_rhythm();
    let carriage = style == LyricStyle::Coast && plate == Some(mad::FRACTURE);
    let axial = style == LyricStyle::Roma && matches!(plate, Some(roma::DOME | roma::SUN));
    // A split poster reads along one diagonal, with unequal halves. Keep
    // their horizontal extents disjoint even at the largest font ratio.
    if style == LyricStyle::Mad
        && plate == Some(mad::FRACTURE)
        && widths.len() == 2
        && widths.iter().sum::<f32>() < 9.
        && zone.w > zone.h * 0.96
    {
        let scale = if focus == 0 { [1., 0.74] } else { [0.72, 1.] };
        let advance = [(widths[0] + 0.14) * scale[0], (widths[1] + 0.14) * scale[1]];
        let total = advance[0] + advance[1] + 0.063;
        let em = (zone.w / total).min(zone.h / 3.1).min(236.);
        let rising = motif % 2 == 0;
        return (0..2)
            .map(|i| {
                let sign = if (i == 0) == rising { 1. } else { -1. };
                let tilt = if rising { -0.206 } else { 0.142 };
                let height = 1.91 * scale[i] + (advance[i] - scale[i]).max(0.) * 0.21;
                Placement {
                    area: Rect {
                        x: zone.x
                            + if i == 0 {
                                0.
                            } else {
                                (advance[0] + 0.063) * em
                            },
                        y: zone.y + (1.55 + sign * 0.37 - height * 0.5) * em,
                        w: advance[i] * em,
                        h: height * em,
                    },
                    font: scale[i] * em,
                    angle: tilt,
                }
            })
            .collect();
    }
    if (cinema::enabled(style) && widths.len() == 1) || carriage
        || ((axial
            || (style == LyricStyle::Mad && plate == Some(mad::DAYLIGHT))
            || (mad && plate == Some(mad::HORIZON)))
            && widths.iter().sum::<f32>() < 8.5)
    {
        // The carriage and the opening horizon each have one unbroken baseline.
        let length = widths.iter().sum::<f32>() + widths.len() as f32 * 0.12;
        let height = match style {
            LyricStyle::Mad if plate == Some(mad::DAYLIGHT) => 1.57,
            LyricStyle::Mad | LyricStyle::Coast => 1.34,
            _ => 1.1,
        };
        let font = (zone.w / length).min(zone.h / height).min(214.);
        let mut x = zone.x;
        return widths
            .iter()
            .map(|units| {
                let w = (units + 0.08) * font;
                let area = Rect {
                    x,
                    y: zone.y,
                    w,
                    h: font * height,
                };
                x += w + font * 0.04;
                Placement {
                    area,
                    font,
                    angle: 0.,
                }
            })
            .collect();
    }
    let single = widths.len() == 1;
    // Long captions may already consume two rows below the lyrics. Trade
    // the steep baseline and the hierarchy of a poster for legible type.
    let verse = widths.len() >= 3
        && matches!(
            style,
            LyricStyle::Mad | LyricStyle::Coast | LyricStyle::Album
        );
    let mut max_w = 1f32;
    let mut y = 0.;
    let mut result = Vec::with_capacity(widths.len());
    for (i, units) in widths.iter().enumerate() {
        let hero = i == focus || single;
        let scale = if hero {
            1.
        } else if verse {
            0.91
        } else if mad {
            0.59
        } else if style == LyricStyle::Album {
            0.64
        } else {
            0.75
        };
        let slope = match style {
            LyricStyle::Mad | LyricStyle::Album if verse => {
                if motif % 2 == 0 {
                    0.029
                } else {
                    -0.039
                }
            }
            LyricStyle::Roma if plate == Some(roma::STAIRS) && widths.len() <= 2 => 0.135,
            LyricStyle::Mad if matches!(plate, Some(mad::HORIZON | mad::DAYLIGHT)) => 0.,
            LyricStyle::Mad if plate == Some(mad::FRACTURE) => -0.213,
            LyricStyle::Mad => {
                [-0.168, -0.087, 0.084, -0.196, -0.032, 0.123, -0.14, -0.062][motif % 8]
            }
            LyricStyle::Album => [-0.053, -0.106, 0.006, -0.072][motif % 4],
            _ => 0.,
        } as f32;
        let w = (*units + 0.08) * scale;
        let line_height = match style {
            _ if verse => 1.35,
            LyricStyle::Mad if plate == Some(mad::FRACTURE) => 1.92,
            LyricStyle::Mad if plate == Some(mad::REST) => 1.34,
            LyricStyle::Mad => 1.65,
            LyricStyle::Coast | LyricStyle::Album => 1.34,
            _ => 1.23,
        };
        let h = scale * line_height + (w - 0.75 * scale).max(0.) * slope.sin().abs();
        let pad = if mad { 0.075 } else { 0.128 };
        let x = if single || axial {
            0.
        } else if style == LyricStyle::Roma && plate == Some(roma::STAIRS) {
            (widths.len() - i - 1) as f32 * 0.45
        } else if i % 2 == 1 {
            if mad { 0.64 } else { 0.49 }
        } else {
            0.
        };
        result.push(Placement {
            area: Rect { x, y, w, h },
            font: scale,
            angle: slope,
        });
        y += h + pad;
        max_w = max_w.max(w + x);
    }
    let factor = (zone.w / max_w).min(zone.h / y.max(1.)).min(214.);
    for place in &mut result {
        let r = &mut place.area;
        if axial {
            r.x = (max_w - r.w) * 0.5;
        }
        r.x = zone.x + r.x * factor;
        r.y = zone.y + r.y * factor;
        r.w *= factor;
        r.h *= factor;
        place.font *= factor;
    }
    result
}

const ROMA: &[f64] = &[0., 4., 6., 8., 9.47, 12.12, 16.];
const SLEEVE: &[f64] = &[0., 2., 3.75, 4., 6., 9., 12.];

fn smooth(a: f64, b: f64, t: f64) -> f32 {
    let u = ((t - a) / (b - a).max(0.00001)).clamp(0., 1.);
    (u * u * (3. - 2. * u)) as f32
}

#[derive(Clone, Copy)]
struct Mark {
    at: f64,
    time: f64,
    flip: bool,
}

// Song seconds and the lyric correction are available even when audio
// analysis is disabled (streams, short songs and long recordings).
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Transport {
    pub duration: f64,
    pub offset: f64,
}

#[derive(Default)]
pub(super) struct Sequence {
    #[cfg(feature = "cinema-preview")]
    cinema: Option<cutlist::CutList>,
    #[cfg(feature = "cinema-preview")]
    blocking: Vec<Option<staging::Cue>>,
    marks: Vec<Mark>,
    journey: Option<roma::Journey>,
    #[cfg(feature = "mad-studies")]
    study: Option<studies::Story>,
    mad: Vec<(f64, u8)>,
    mad_end: Option<f64>,
    music: Option<crate::music_map::SyncMap>,
}

fn vocal(l: &LoadedLine) -> bool {
    l.text != folia_core::INTERLUDE_TEXT && !l.text.trim().is_empty()
}

impl Sequence {
    #[cfg(test)]
    pub(super) fn compile(lines: &[LoadedLine], style: LyricStyle, seed: u64) -> Self {
        Self::with_music(lines, style, seed, None)
    }

    #[cfg(test)]
    pub(super) fn with_music(
        lines: &[LoadedLine],
        style: LyricStyle,
        seed: u64,
        music: Option<&crate::music_map::SyncMap>,
    ) -> Self {
        Self::with_transport(lines, style, seed, music, Transport::default())
    }

    pub(super) fn with_transport(
        lines: &[LoadedLine],
        style: LyricStyle,
        seed: u64,
        music: Option<&crate::music_map::SyncMap>,
        _transport: Transport,
    ) -> Self {
        #[cfg(feature = "cinema-preview")]
        if cinema::enabled(style) {
            let mut s = Self::default();
            s.music = music.cloned();
            if !cinema::study(style) {
                let film = cutlist::CutList::with_transport(lines, style, seed, music, _transport);
                s.blocking = staging::compile(lines, style, seed, &film, music);
                s.cinema = Some(film);
            }
            return s;
        }
        Self::classic(lines, style, seed, music)
    }

    fn classic(
        lines: &[LoadedLine],
        style: LyricStyle,
        seed: u64,
        music: Option<&crate::music_map::SyncMap>,
    ) -> Self {
        let mut s = Self::default();
        let end = lines.last().map_or(0., |l| l.start.max(l.end));
        if style == LyricStyle::Roma && end > roma::SHORT {
            s.journey = Some(roma::Journey::compile(lines, end, music));
            s.music = music.cloned();
            return s;
        }
        if style.uses_rhythm() {
            if end > 16. {
                s.music = music.cloned();
                s.mad = mad::compile(lines, seed, music);
                #[cfg(test)]
                if music.is_some() && std::env::var_os("FORMA_PV_AUDIO").is_some() {
                    println!("MAD cuts {:?}", s.mad);
                }
                s.mad_end = Some(end);
                #[cfg(feature = "mad-studies")]
                if style == LyricStyle::Mad
                    && let Some(music) = music
                {
                    s.study = studies::Story::edit(lines, seed, music, end);
                }
                return s;
            }
            let mut n = 0;
            let mut last = usize::MAX;
            let mut at = -2.;
            for l in lines {
                // Even a rapid duet must not alternate light/dark at syllable rate.
                if l.start - at < 0.92 {
                    continue;
                }
                let mut take = if !vocal(l) {
                    4
                } else {
                    [0, 1, 3, 4, 2, 5, 1, 3][n % 8]
                };
                if last == take {
                    take = (take + 2) % 6
                }
                let start = if s.mad.is_empty() { 0. } else { l.start };
                s.mad.push((start, take as u8));
                at = l.start;
                last = take;
                if vocal(l) {
                    n += 1;
                }
            }
            return s;
        }
        let marks = if style == LyricStyle::Roma {
            ROMA
        } else {
            SLEEVE
        };
        let length = *marks.last().unwrap();
        let short = end <= length + 0.55;
        let mut start = 0.;
        for j in 0..4096 {
            let key = seed.rotate_left((j * 11) as u32);
            let flip = !short && key & 16 != 0;
            let from = lines.partition_point(|l| l.start < start);
            let to = lines.partition_point(|l| l.start < start + length);
            let count = to.saturating_sub(from);
            let rate = if short {
                1.
            } else {
                (1.27 - 0.047 * count as f64 + 0.07 * (key % 11) as f64 / 10.).clamp(0.85, 1.33)
            };
            s.marks.push(Mark {
                at: start,
                time: 0.,
                flip,
            });
            for i in 1..marks.len() {
                let target = start + marks[i] * rate;
                let tolerance = if short {
                    0.
                } else {
                    0.30 * (marks[i] - marks[i - 1])
                        .min(marks.get(i + 1).map_or(2., |v| v - marks[i]))
                        * rate
                };
                let mut at = target;
                let mut best = tolerance;
                let first = lines.partition_point(|l| l.start < target - tolerance);
                for line in &lines[first..] {
                    if line.start > target + tolerance {
                        break;
                    }
                    let cost = (line.start - target).abs() * if line.is_chorus { 0.56 } else { 1. };
                    if cost < best {
                        best = cost;
                        at = line.start;
                    }
                }
                if i == marks.len() - 1 {
                    start = at;
                } else {
                    s.marks.push(Mark {
                        at,
                        time: marks[i],
                        flip,
                    });
                }
            }
            if start > end {
                s.marks.push(Mark {
                    at: start,
                    time: 0.,
                    flip: !short && seed.rotate_left(((j + 1) * 11) as u32) & 16 != 0,
                });
                break;
            }
        }
        s
    }
    // Smoothly join local tempos without accelerating the wind or cloth.
    fn clock(&self, style: LyricStyle, seed: u64, now: f64) -> (f32, bool) {
        let dur = if style == LyricStyle::Roma { 16. } else { 12. };
        let i = self
            .marks
            .partition_point(|m| m.at <= now)
            .saturating_sub(1);
        if let Some(&b) = self.marks.get(i + 1) {
            let a = self.marks[i];
            let slope = |i: usize| {
                let p = self.marks[i];
                let q = self.marks[i + 1];
                let end = if q.time == 0. { dur } else { q.time };
                (end - p.time) / (q.at - p.at)
            };
            let m = slope(i);
            let before = if i > 0 { slope(i - 1) } else { m };
            let after = if i + 2 < self.marks.len() {
                slope(i + 1)
            } else {
                m
            };
            let dt = b.at - a.at;
            let x = ((now - a.at) / dt).clamp(0., 1.);
            let y = 1. - x;
            let f = a.time
                + dt * (x * x * (3. - 2. * x) * m
                    + x * y
                        * (y * 2. * m * before / (m + before) - x * 2. * m * after / (m + after)));
            (f as f32, a.flip)
        } else {
            let elapsed = now - self.marks.last().map_or(0., |m| m.at);
            let span = dur * (0.95 + (seed % 117) as f64 / 520.);
            (
                (elapsed.rem_euclid(span) * dur / span) as f32,
                self.marks.last().map_or(seed & 8 == 0, |m| m.flip),
            )
        }
    }
    pub(super) fn final_phrase(style: LyricStyle, plate: Option<u8>) -> bool {
        if style == LyricStyle::Roma {
            plate == Some(roma::DOME)
        } else {
            plate == Some(mad::DAYLIGHT)
        }
    }

    pub(super) fn handwritten_plate(plate: Option<u8>) -> bool {
        matches!(plate, Some(mad::HORIZON | mad::DAYLIGHT))
    }

    pub(super) fn coastal_plate(plate: Option<u8>) -> Option<u8> {
        match plate {
            Some(0 | mad::FRACTURE) => Some(mad::FRACTURE),
            Some(mad::DAYLIGHT) => plate,
            _ => Some(mad::HORIZON),
        }
    }

    #[cfg(feature = "cinema-preview")]
    pub(super) fn blocking(&self, index: usize) -> Option<staging::Cue> {
        self.blocking.get(index).copied().flatten()
    }

    pub(super) fn plate(&self, time: f64) -> Option<u8> {
        #[cfg(feature = "mad-studies")]
        if let Some(story) = &self.study {
            return Some(story.plate(time));
        }
        if let Some(journey) = &self.journey {
            return Some(journey.kind(time));
        }
        let i = self
            .mad
            .partition_point(|(at, _)| *at <= time)
            .saturating_sub(1);
        self.mad.get(i).map(|&(_, k)| k)
    }

    fn cue(&self, style: LyricStyle, seed: u64, time: f64, reduced: bool) -> Take {
        #[cfg(feature = "cinema-preview")]
        if let Some(camera) = self.cinema.as_ref().map(|s| s.at(time, reduced))
            .or_else(|| cinema::sample(style, time, reduced))
        {
            let mut take = Take::from_cinema(camera, self.music.as_ref().map(|s| s.motion(time)), reduced);
            if !reduced {
                take.clock = time.max(0.) as f32;
                if let Some(film) = &self.cinema {
                    take.song_phase = film.progress(time);
                } else if let Some(sync) = &self.music {
                    take.song_phase = ((time + sync.offset) / sync.map.duration().max(0.001)).clamp(0., 1.) as f32;
                }
            }
            return take;
        }
        if let Some(journey) = &self.journey {
            return journey.cue(time, self.music.as_ref().map(|s| s.motion(time)), reduced);
        }
        let now = if reduced { 0. } else { time.max(0.) };
        #[cfg(feature = "mad-studies")]
        if let Some(story) = &self.study {
            return story.sample(now, reduced, self.music.as_ref());
        }
        let mut take = Take {
            clock: now as f32,
            song_phase: (now / 12.).min(1.) as f32,
            ..Default::default()
        };
        if style.uses_rhythm() {
            let i = self
                .mad
                .partition_point(|(at, _)| *at <= now)
                .saturating_sub(1);
            let (at, shot) = self.mad.get(i).copied().unwrap_or((0., 0));
            if let Some(end) = self.mad_end {
                let next = self.mad.get(i + 1).copied();
                let rhythm = self.music.as_ref().map(|m| m.motion(time));
                let mut take = Take::long_mad(now, (at, shot), next, end, reduced, rhythm);
                if let Some(sync) = &self.music
                    && !reduced
                {
                    take.song_phase =
                        ((time + sync.offset) / sync.map.duration()).clamp(0., 1.) as f32;
                }
                return take;
            }
            let next = self.mad.get(i + 1).map_or(at + 2.4, |e| e.0);
            let span = next - at;
            let local = now - at;
            let measures = (span / 2.8).round().clamp(1., 512.);
            let cycle = if now >= next { 2.4 } else { span / measures };
            let bar = (local / cycle) as usize;
            take.kind = if bar == 0 {
                shot
            } else {
                [2, 1, 5, 3, 0, 4][(bar + seed as usize % 6) % 6]
            };
            take.phase = (local.rem_euclid(cycle) / cycle) as f32;
            take.time = local as f32;
        } else {
            let (t, flip) = self.clock(style, seed, now);
            take.time = t;
            take.flip = flip;
            let table = if style == LyricStyle::Roma {
                ROMA
            } else {
                SLEEVE
            };
            let i = table
                .partition_point(|&v| v <= t as f64)
                .saturating_sub(1)
                .min(table.len() - 2);
            take.kind = i as u8;
            take.phase = ((t as f64 - table[i]) / (table[i + 1] - table[i])) as f32;
        }
        take
    }
    pub(super) fn frame(
        &self,
        style: LyricStyle,
        mut shot: Block,
        page: &Page,
        time: f64,
        amount: f32,
        w: f32,
        h: f32,
        top: f32,
        body: f32,
    ) -> Frame {
        let reduced = amount == 0.;
        let mut take = self.cue(style, shot.seed, time, reduced);
        let anchor = self.cue(style, shot.seed, page.start, reduced);
        shot.focus = None;
        shot.bridge = None;
        #[cfg(feature = "mad-studies")]
        if take.study.is_some() && !reduced {
            let start = if take.destination == 5 {
                0.715
            } else if take.shutter < 0. {
                0.805
            } else {
                0.56
            };
            shot.vocal *= 1. - smooth(start, 0.985, take.shutter.abs() as f64);
        }
        if !reduced {
            let sung = page.pieces.last().map_or(page.end, |p| p.end);
            let last = page
                .pieces
                .last()
                .and_then(|p| p.letters.last())
                .map_or(page.start, |g| g.start);
            let tail = page
                .end
                .min(sung + if style.uses_rhythm() { 0.355 } else { 0.185 });
            let release: f64 = if style.uses_rhythm() { 0.101 } else { 0.243 };
            shot.vocal *= 1.
                - smooth(
                    tail - release.min((tail - last).max(0.02) * 0.41),
                    tail,
                    time,
                );
        }
        let mut frame = Frame::canvas(shot, top, body);
        if let (Some(first), false) = (page.pieces.first(), body <= 0.) {
            let mut bounds = first.place.area;
            let mut count = 0;
            for p in &page.pieces {
                let b = p.place.area;
                let right = (bounds.x + bounds.w).max(b.x + b.w);
                let bottom = (bounds.y + bounds.h).max(b.y + b.h);
                bounds.x = bounds.x.min(b.x);
                bounds.y = bounds.y.min(b.y);
                bounds.w = right - bounds.x;
                bounds.h = bottom - bounds.y;
                count += p.letters.len();
                if !reduced {
                    for g in p.letters() {
                        let elapsed = (time - g.start) as f32;
                        if (0.0..0.8).contains(&elapsed) {
                            take.hit = take.hit.max((-elapsed * 10.).exp());
                        }
                    }
                }
            }
            let narrow = w < 1.23 * body;
            let mut layout = anchor.composition(style, count);
            #[cfg(feature = "mad-studies")]
            if take.study.is_some() {
                layout = take.composition(style, count);
            }
            if style == LyricStyle::Coast {
                // Keep the type in the open sky, opposite the crossing mast.
                layout = match anchor.kind {
                    1 | 5 => [0.685, 0.339, 0.438, 0.285],
                    2 => [0.392, 0.397, 0.49, 0.224],
                    4 => [0.405, 0.341, 0.47, 0.298],
                    mad::FRACTURE => [0.357, 0.348, 0.489, 0.52],
                    mad::DAYLIGHT => [0.29, 0.366, 0.412, 0.438],
                    _ => [0.299, 0.344, 0.429, 0.298],
                };
            }
            if anchor.flip {
                layout[0] = 1. - layout[0];
            }
            // Long verses have more rows. Give them the height that the
            // smaller arrangements reserve for a foreground subject.
            if page.pieces.len() >= 3 || count > 13 {
                layout[2] = layout[2].max(if count > 13 { 0.69 } else { 0.49 });
                layout[3] = layout[3].max(if body < 230. { 0.937 } else { 0.75 });
            } else if body < 230. && count >= 5 {
                layout[3] = layout[3].max(0.785);
            }
            if narrow {
                layout[2] = 0.81;
                layout[3] = layout[3].min(0.65);
            }
            if let Some(camera) = anchor.scene {
                layout = camera.title;
                if narrow {
                    layout[2] = (layout[2] * 1.45).min(0.82);
                }
            }
            #[cfg(feature = "cinema-preview")]
            if let Some(cue) = page.cue {
                [layout[2], layout[3]] = cue.size(style, w / body, body);
                if reduced {
                    layout[0] = 0.50;
                    layout[1] = 0.36;
                    layout[2] = layout[2].max(0.76);
                } else {
                    take.entry = Some(cue.arrival(page.pieces.get(1).map(|p| time - p.start)));
                }
            }
            let ride = style == LyricStyle::Coast && !cinema::enabled(style)
                && !reduced
                && matches!(take.kind, 0 | mad::FRACTURE)
                && page.end > page.start;
            if ride {
                // The shader uses the same projected centre as the letters and hit targets.
                // A negative scale tells it to leave open track ahead of the first carriage.
                let lead = f64::from(take.time) <= time - page.start + 0.001;
                let scale = body / h;
                take.carriage = if lead { -scale } else { scale };
                layout = [
                    carriage_center(page.start, page.end, time, lead),
                    0.642,
                    0.624,
                    0.177,
                ];
            }
            let motion = if !reduced && self.journey.is_some() {
                // Let the inscription travel with the slow push into the stone.
                let drift = smooth(page.start, page.end, time);
                layout[1] -= 0.018 * drift;
                0.974 + 0.026 * drift
            } else if !reduced && style == LyricStyle::Mad && anchor.kind < 6 {
                1. - 0.039 * (1. - smooth(page.start, page.end, time))
            } else {
                1.
            };
            frame.zoom = (w * layout[2] / bounds.w.max(1.))
                .min(body * layout[3] / bounds.h.max(1.))
                .min(2.61)
                * motion;
            let half = bounds.w * frame.zoom * 0.5;
            let height = bounds.h * frame.zoom * 0.5;
            let cx = if ride {
                w * layout[0]
            } else {
                (w * layout[0]).clamp(half + 0.042 * w, 0.958 * w - half)
            };
            let cy = top + (body * layout[1]).clamp(height, body - height);
            #[cfg(feature = "cinema-preview")]
            let (cx, cy) = if let Some(cue) = page.cue.filter(|_| !reduced) {
                let [x, y] = cue.travelling(
                    style,
                    anchor.scene.map_or(anchor.kind, |camera| camera.shots[0] as u8),
                    [half / w.max(1.), height / body],
                    time - page.start,
                    page.end - page.start,
                    amount,
                );
                (x * w, top + y * body)
            } else {
                (cx, cy)
            };
            frame.left = cx - (bounds.x + bounds.w * 0.5) * frame.zoom;
            frame.water = cy - (bounds.y + bounds.h * 0.5) * frame.zoom;
            let x = cx / w;
            take.legibility = shot.vocal
                * if reduced {
                    1.
                } else {
                    smooth(page.start, page.start + 0.104, time)
                };
            take.words = [
                if take.flip { 1. - x } else { x },
                cy / h,
                half / w,
                height / h,
            ];
            if self.journey.is_some() || cinema::enabled(style) {
                // A lyric can outlive its camera. Its baseline stays fixed, but
                // the ink crosses over with the lit surfaces behind it.
                take.inscription_light = Some(take.scene.map_or_else(|| anchor.sunlit(), |s| s.dark_ink));
                take.glint = if reduced {
                    [x, cy / h]
                } else {
                    roma::glint(page, time, &frame, w, h)
                };
            }
        }
        frame.take = Some(take);
        #[cfg(feature = "mad-studies")]
        if take.study.is_some() && take.destination == 5 && take.shutter > 0. {
            // Same homothety as the outgoing sky. Hit tests share this camera.
            let zoom = 2f32.powf(-5.6 * take.shutter);
            frame.zoom *= zoom;
            frame.left = (frame.left - w * 0.5) * zoom + w * 0.5;
            frame.water = (frame.water - h * 0.5) * zoom + h * 0.5;
        }
        frame
    }
}

// Each coach is 1.18 screens wide. The camera catches up with the car,
// tracks it briefly, then falls back to the following car at the next line.
fn carriage_center(start: f64, end: f64, now: f64, lead: bool) -> f32 {
    let span = (end - start).max(0.001);
    let t = (now - start).clamp(0., span);
    let entry = (1. - t / (span * 0.35).min(0.88)).max(0.).powi(3);
    let exit = (1. - (span - t) / (span * 0.25).min(0.58)).max(0.).powi(2);
    (0.54 - 0.08 * t / span + (if lead { 1.05 } else { 0.55 }) * entry - 0.55 * exit) as f32
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Take {
    pub time: f32,
    pub clock: f32,
    pub song_phase: f32,
    pub carriage: f32,
    pub(super) scene: Option<cinema::Sample>,
    #[cfg(feature = "cinema-preview")]
    pub entry: Option<staging::Arrival>,
    pub kind: u8,
    pub phase: f32,
    pub flip: bool,
    pub hit: f32,
    pub words: [f32; 4],
    pub glint: [f32; 2],
    pub syllable: [f32; 4],
    #[cfg(feature = "mad-studies")]
    pub study: Option<u8>,
    #[cfg(feature = "mad-studies")]
    pub study_next: f32,
    #[cfg(feature = "mad-studies")]
    pub study_bias: f32,
    pub inscription_light: Option<bool>,
    pub legibility: f32,
    pub caption: f32,
    pub shutter: f32,
    pub destination: u8,
    pub mapped: bool,
    pub long_form: bool,
    pub rhythm: crate::music_map::Motion,
}
impl Take {
    fn from_cinema(scene: cinema::Sample, rhythm: Option<crate::music_map::Motion>, reduced: bool) -> Self {
        Self {
            scene: Some(scene),
            clock: scene.lens[1],
            phase: scene.shots[1],
            kind: scene.shots[0] as u8,
            destination: scene.shots[2] as u8,
            shutter: scene.lens[0],
            inscription_light: Some(scene.dark_ink),
            mapped: !reduced && rhythm.is_some(),
            rhythm: if reduced { Default::default() } else { rhythm.unwrap_or_default() },
            long_form: true,
            ..Default::default()
        }
    }

    // Both sides of a transition evaluate the same destination geometry.
    // Signed coverage is positive before the cut, negative after it.
    fn long_mad(
        now: f64,
        (at, kind): (f64, u8),
        next: Option<(f64, u8)>,
        end: f64,
        reduced: bool,
        rhythm: Option<crate::music_map::Motion>,
    ) -> Self {
        let span = (next.map_or(end, |m| m.0) - at).max(0.01);
        let elapsed = (now - at).max(0.);
        let mut take = Self {
            clock: now as f32,
            song_phase: (now / end.max(0.01)).min(1.) as f32,
            kind,
            time: elapsed as f32,
            phase: (elapsed / span).min(1.) as f32,
            long_form: true,
            ..Default::default()
        };
        if !reduced {
            if let Some(motion) = rhythm {
                take.mapped = true;
                take.rhythm = motion;
            }
            let opening = if kind >= mad::HORIZON { 0.46 } else { 0.32 };
            if at > 0. && elapsed < opening {
                take.shutter = smooth(0., opening, elapsed) - 1.;
                take.destination = kind;
            } else if let Some((_, target)) = next {
                let closing = if target >= mad::HORIZON { 0.42 } else { 0.28 };
                take.shutter = smooth(span - closing, span, elapsed);
                take.destination = target;
            }
        }
        take
    }

    pub(super) fn instrumental(
        style: LyricStyle,
        seed: u64,
        time: f64,
        reduced: bool,
        duration: f64,
        music: Option<&crate::music_map::MusicMap>,
    ) -> Self {
        #[cfg(feature = "cinema-preview")]
        if cinema::enabled(style) {
            let length = cutlist::audio_duration(duration, music);
            let camera = cinema::sample(style, time, reduced)
                .unwrap_or_else(|| cutlist::instrumental(style, time, length, music, reduced));
            let mut take = Self::from_cinema(camera, music.map(|m| m.sample(time)), reduced);
            if !reduced {
                take.clock = time.max(0.) as f32;
                take.song_phase = (time / length.max(0.001)).clamp(0., 1.) as f32;
            }
            return take;
        }
        if style == LyricStyle::Roma {
            let duration = music.map_or(duration, |m| m.duration());
            if duration > roma::SHORT {
                return roma::Journey::instrumental(time, duration, music, reduced);
            }
        }
        if style.uses_rhythm()
            && !reduced
            && let Some(map) = music
        {
            let now = time.max(0.);
            let (i, current, next) = map.phrases_at(now);
            let shot = |index: usize, p: crate::music_map::Phrase| {
                let kind = if p.energy < 38 {
                    mad::REST
                } else if !p.pulsed {
                    mad::HORIZON
                } else if p.energy < 100 {
                    [mad::REST, mad::HORIZON, 3][index % 3]
                } else if p.energy >= 185 {
                    [mad::FRACTURE, 2, 5, 1][index % 4]
                } else {
                    [0, 1, 3, 2, 5][(index + (seed % 5) as usize) % 5]
                };
                (p.at, kind)
            };
            return Self::long_mad(
                now,
                shot(i, current),
                next.map(|p| shot(i + 1, p)),
                map.duration(),
                false,
                Some(map.sample(now)),
            );
        }
        let mut take = Sequence::default().cue(style, seed, time, reduced);
        if style == LyricStyle::Coast && !reduced && duration > 0. {
            take.song_phase = (time / duration).clamp(0., 1.) as f32;
        }
        take
    }
    fn composition(self, style: LyricStyle, count: usize) -> [f32; 4] {
        #[cfg(feature = "mad-studies")]
        if let Some(scene) = self.study {
            let mut place = studies::composition(scene, self.phase, count);
            place[0] += 0.049 * self.study_bias;
            place[1] += 0.093 * self.study_bias;
            place[2] *= 1. + 0.087 * self.study_bias;
            place[3] *= 1. + 0.072 * self.study_bias;
            return place;
        }
        let tiny = count <= 2;
        match style {
            LyricStyle::Roma if self.long_form => roma::composition(self.kind, tiny),
            LyricStyle::Roma => match self.kind {
                0 => [0.249, 0.481, 0.348, 0.42],
                1 => [0.741, 0.337, 0.325, 0.466],
                2 => [0.5, 0.49, 0.418, 0.32],
                3 => [0.5, 0.47, if tiny { 0.185 } else { 0.44 }, 0.268],
                4 => [0.224, 0.463, 0.31, 0.422],
                _ => [0.686, 0.345, 0.416, 0.38],
            },
            LyricStyle::Album => match self.kind {
                0 => [0.216, 0.497, 0.338, if tiny { 0.527 } else { 0.45 }],
                1 => [0.726, 0.463, 0.386, 0.53],
                2 | 3 => [0.235, 0.338, 0.362, 0.37],
                #[expect(clippy::approx_constant, reason = "0.318 is a normalized artwork coordinate")]
                4 => [0.231, 0.318, 0.359, 0.456],
                _ => [0.226, 0.452, 0.342, 0.476],
            },
            _ => match self.kind {
                mad::HORIZON => [0.278, 0.401, 0.419, 0.31],
                mad::FRACTURE => [0.5, 0.476, 0.842, 0.888],
                mad::DAYLIGHT => [0.544, 0.428, 0.653, 0.57],
                0 => [0.344, 0.478, 0.604, 0.798],
                1 => [0.603, 0.507, 0.674, 0.82],
                2 => [0.50, 0.49, 0.693, if tiny { 0.673 } else { 0.786 }],
                3 => [0.30, 0.519, 0.503, 0.742],
                4 => [0.493, 0.473, 0.392, 0.302],
                _ => [0.639, 0.492, 0.626, 0.837],
            },
        }
    }
    pub fn light_ground(self, style: LyricStyle, p: Pigments) -> bool {
        lighter(self.backdrop(style, p))
    }
    pub fn backdrop(self, style: LyricStyle, p: Pigments) -> u32 {
        if style == LyricStyle::Coast {
            return if self.inscription_light == Some(true) { 0xffe2c8 } else { 0x133059 };
        }
        match style {
            LyricStyle::Roma => {
                if self.sunlit() {
                    0xedc196
                } else {
                    0x24150f
                }
            }
            LyricStyle::Album => match self.kind {
                1 if self.time < 3.59 => p.spot,
                3 => p.field,
                4 | 5 if self.time < 11.74 => p.paper,
                _ => p.ink,
            },
            _ => match self.kind {
                0 | 5 | mad::DAYLIGHT => p.paper,
                3 => p.field,
                _ => p.ink,
            },
        }
    }

    pub(in crate::lyrics_page::studio) fn sunlit(self) -> bool {
        self.inscription_light.unwrap_or(
            matches!(self.kind, roma::STAIRS | roma::DOME | roma::HILLS)
                || (self.long_form && self.kind == roma::SUN),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LyricStyle::{Album, Mad, Roma};

    fn lyric(t: f64) -> LoadedLine {
        LoadedLine {
            start: t,
            end: t + 0.9,
            text: "声".into(),
            ..Default::default()
        }
    }

    #[test]
    fn cover_colours_change_ink_and_plate_without_changing_the_edit() {
        let warm =
            Pigments::from_cover([0xeeeeee, 0xeb3217, 0xe72d13, 0xf8a133, 0xfae3c8, 0x662013]);
        let cool =
            Pigments::from_cover([0x0853c3, 0x0445a7, 0x10caa1, 0xb8d3cf, 0xf5f3e9, 0x15f1b7]);
        assert_eq!((warm.field, cool.field), (0xeb3217, 0x0853c3));
        assert_eq!((warm.spot, cool.spot), (0xf8a133, 0x15f1b7));
        let scene = Take {
            kind: 3,
            ..Default::default()
        };
        assert!(scene.light_ground(Mad, warm));
        assert!(!scene.light_ground(Mad, cool));
        for c in 0..=255 {
            let gray = c * 0x010101;
            let mono = Pigments::from_cover([gray; 6]);
            for v in [mono.ink, mono.paper, mono.field, mono.spot] {
                assert_eq!(chroma(v), 0);
            }
            assert!(crate::visual::wcag_contrast_ratio(mono.legible(gray), gray) >= 4.5);
        }
        for p in [warm, cool, Pigments::from_cover([0x0808ec; 6])] {
            assert_ne!(p.field, p.spot);
            for style in [Mad, Album] {
                for kind in 0..6 {
                    let on = Take {
                        kind,
                        ..Default::default()
                    }
                    .backdrop(style, p);
                    assert!(crate::visual::wcag_contrast_ratio(p.legible(on), on) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn timings_match_the_score_including_a_quarter_second_stop() {
        let lines: Vec<_> = (0..8).map(|i| lyric(1.5 * i as f64)).collect();
        let mad = Sequence::compile(&lines, Mad, 18);
        for (i, k) in [0, 1, 3, 4, 2, 5, 1, 3].into_iter().enumerate() {
            let at = mad.cue(Mad, 18, lines[i].start, false);
            assert_eq!((at.kind, at.phase), (k, 0.));
        }
        let sleeve = Sequence::compile(&lines, Album, 18);
        for (t, k) in [(3.74, 1), (3.75, 2), (3.999, 2), (4., 3), (6., 4), (9., 5)] {
            let at = sleeve.cue(Album, 18, t, false);
            assert_eq!(at.kind, k);
            assert!((at.time - t as f32).abs() < 0.00001);
        }
    }

    #[test]
    fn three_returns_are_sections_and_seek_in_both_directions() {
        let mut lines: Vec<_> = (0..48)
            .map(|i| {
                let mut line = lyric(i as f64 * 4.);
                line.end = line.start + 3.75;
                line.song_part = Some(
                    match i {
                        12..=15 | 26..=29 | 38..=41 => "Chorus",
                        30..=35 => "Bridge",
                        42..=47 => "Outro",
                        _ => "Verse",
                    }
                    .into(),
                );
                line.block_index = Some(i / 4);
                line
            })
            .collect();
        let score = Sequence::compile(&lines, Mad, 73);
        let sample = |t| score.cue(Mad, 73, t, false);
        for (onset, kind) in [(48., 6), (104., 7), (152., 8)] {
            let before = sample(onset + 7.);
            assert_eq!(sample(onset).kind, kind);
            assert_eq!(sample(onset + 15.9).kind, kind);
            assert_eq!(sample(onset + 7.), before);
            assert!((sample(onset - 0.001).shutter - 1.).abs() < 0.001);
            assert_eq!(sample(onset).shutter, -1.);
            assert_eq!(sample(onset - 0.01).destination, kind);
            assert_eq!(sample(onset + 0.01).destination, kind);
        }
        assert_eq!(sample(129.).kind, 4);
        assert_eq!(sample(211.).phase, 1.);
        assert_eq!(sample(211.).kind, 8);
        assert_eq!(score.cue(Mad, 73, 0., true), score.cue(Mad, 73, 154., true));
        for line in &mut lines {
            line.song_part = None;
        }
        let plain = Sequence::compile(&lines, Mad, 73);
        assert!(plain.mad.iter().all(|(_, k)| *k < 6));
        for i in [12, 26, 38] {
            lines[i].text = "把边界".into();
            lines[i + 1].text = "撞成黎明".into();
        }
        let inferred = Sequence::compile(&lines, Mad, 73);
        for (t, kind) in [(49., 6), (109., 7), (155., 8)] {
            assert_eq!(inferred.plate(t), Some(kind));
        }
    }

    #[test]
    fn same_song_and_lyrics_edit_differently_for_two_performances() {
        let mut lines: Vec<_> = (0..12)
            .map(|i| {
                let mut row = lyric(i as f64 * 2. + 0.23);
                row.end = row.start + 1.85;
                row
            })
            .collect();
        lines[11].song_part = Some("Chorus".into());
        let build = |step| {
            let sync = crate::music_map::tests::pulses(step);
            Sequence::with_music(&lines, Mad, 42, Some(&sync))
        };
        let fast = build(40);
        let slow = build(67);
        assert_ne!(fast.mad, slow.mad);
        assert!(fast.mad.len() > slow.mad.len());
        for score in [&fast, &slow] {
            assert!(score.mad.windows(2).all(|p| p[1].0 - p[0].0 >= 0.92));
            let t = score.cue(Mad, 42, 5.32, false);
            assert_eq!(score.cue(Mad, 42, 13., false).rhythm.quiet, 1.);
            assert_eq!(score.cue(Mad, 42, 5.32, false), t);
            assert_eq!(score.cue(Mad, 42, 5.32, true).rhythm, Default::default());
        }
        assert_eq!(lines[2].start, 4.23);
    }

    #[test]
    fn successive_lyrics_ride_consecutive_carriages_without_a_jump() {
        let at = |t| carriage_center(4., 8., t, false);
        let enter = carriage_center(0., 4., 0., true);
        assert!((enter - 1.59).abs() < 1e-5);
        assert!((at(4.) - at(8.) - 1.18).abs() < 1e-5);
        assert!((at(6.) - 0.5).abs() < 1e-5);
        assert!(at(4.18) > at(5.) && at(5.) > at(7.) && at(7.) > at(7.92));
        assert!(carriage_center(2., 2., 2., false).is_finite());
    }

    #[test]
    fn coastal_day_tracks_transport_and_survives_seeks() {
        let solo = |t, quiet| Take::instrumental(LyricStyle::Coast, 18, t, quiet, 180., None);
        assert_eq!(solo(90., false).song_phase, 0.5);
        assert_eq!(solo(90., true).song_phase, 0.);
        let mut time = crate::music_map::tests::pulses(50);
        time.offset = 0.35;
        let lines = (0..11).map(|i| lyric(i as f64 * 2.)).collect::<Vec<_>>();
        let film = Sequence::with_music(&lines, LyricStyle::Coast, 18, Some(&time));
        let midpoint = film.cue(LyricStyle::Coast, 18, 11.65, false);
        assert!((midpoint.song_phase - 0.5).abs() < 0.0001);
        assert!(film.cue(LyricStyle::Coast, 18, 22., false).song_phase > 0.9);
        assert_eq!(midpoint, film.cue(LyricStyle::Coast, 18, 11.65, false));
        assert_eq!(film.cue(LyricStyle::Coast, 18, 11.65, true).song_phase, 0.);
        assert_eq!(
            Take::instrumental(LyricStyle::Coast, 18, 12., false, 24., Some(&time.map)).song_phase,
            0.5
        );
    }

    #[test]
    fn instrumental_cuts_are_seekable_and_follow_the_recording() {
        let fast = crate::music_map::tests::pulses(40);
        let slow = crate::music_map::tests::pulses(67);
        let sample = |t, sync: &crate::music_map::SyncMap| {
            Take::instrumental(Mad, 55, t, false, 24., Some(&sync.map))
        };
        let frame = sample(4., &fast);
        assert!(frame.time < 2.);
        assert_eq!(sample(4., &slow).time, 4.);
        assert_eq!(sample(13., &fast).rhythm.quiet, 1.);
        assert_eq!(frame, sample(4., &fast));
        assert_eq!(
            Take::instrumental(Mad, 55, 0., true, 24., None),
            Take::instrumental(Mad, 55, 4., true, 24., Some(&fast.map))
        );
    }

    #[test]
    fn dense_duets_do_not_strobe_or_move_on_a_seek() {
        let lines: Vec<_> = (0..940).map(|i| lyric(i as f64 * 0.141)).collect();
        let seed = 947317177;
        for style in [Mad, Roma, Album] {
            let s = Sequence::compile(&lines, style, seed);
            assert!(s.mad.windows(2).all(|x| x[1].0 - x[0].0 >= 0.92));
            assert!(s.marks.windows(2).all(|x| x[1].at > x[0].at));
            let sample = |t| s.cue(style, seed, t, false);
            let a = sample(10.25);
            let mut previous = 0.;
            for i in 0..8200 {
                let frame = sample(i as f64 / 60.);
                assert!((0.0..=1.0).contains(&frame.phase));
                if style != Mad && frame.time < previous {
                    assert!(frame.time < 0.12);
                }
                previous = frame.time;
            }
            assert_eq!(a, sample(10.25));
            assert_eq!(s.cue(style, seed, 9.2, true), s.cue(style, seed, 75., true));
        }
        let a = Sequence::compile(&lines, Mad, 23787);
        let b = Sequence::compile(&lines, Mad, 16319514);
        assert_ne!(a.mad, b.mad);
    }
}

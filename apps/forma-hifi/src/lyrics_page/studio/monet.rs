//! The summer walk is an edit in song time. Only the rhythm is fixed here.
//! Onsets and gaps supply the time marks for each performance. No incremental
//! simulation state is needed to reconstruct an arbitrary frame after a seek.
use super::{
    LoadedLine, Page, Placement, Rect,
    director::{Block, Frame},
};

#[cfg(windows)]
pub(super) mod native;
#[cfg(windows)]
pub(super) use native::paint;

const MARKS: [f64; 5] = [0., 20. / 3., 12.5, 22.5, 32.];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Take {
    Parasol,
    Grove,
    Poppies,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Direction {
    take: Take,
    mirror: bool,
}

impl Direction {
    fn new(seed: u64, index: u64) -> Self {
        let key = seed.rotate_left(index.wrapping_mul(11) as u32);
        // Enter the three takes at a song-specific point and choose one of
        // the two directions around them. Vocals can override this below.
        let step = index.wrapping_add((seed >> 8) % 3) % 3;
        let take = if step == 0 {
            Take::Parasol
        } else if (step == 1) == (seed & 1 == 0) {
            Take::Grove
        } else {
            Take::Poppies
        };
        Self {
            take,
            mirror: key & 4 != 0,
        }
    }
}

#[derive(Debug)]
struct Chapter {
    at: [f64; 5],
    direction: Direction,
}

impl Chapter {
    fn score(lines: &[LoadedLine], start: f64, pace: f64, direction: Direction) -> Self {
        let nearest = |goal: f64, tolerance: f64, offset: f64, gap: bool| {
            let mut best = goal;
            let mut distance = tolerance;
            let first = lines
                .partition_point(|l| l.start < goal - tolerance)
                .saturating_sub(1);
            for (index, line) in lines.iter().enumerate().skip(first) {
                if line.start > goal + tolerance + 5. {
                    break;
                }
                let mut point = line.start - offset;
                let mut weight = if line.is_chorus { 0.85 } else { 1. };
                if line.text == folia_core::INTERLUDE_TEXT {
                    if !gap {
                        continue;
                    }
                    point = 0.5 * (line.start + line.end);
                    weight = 0.42;
                } else if gap && index > 0 {
                    let prev = &lines[index - 1];
                    let end = prev.words.last().map_or(prev.end, |w| w.1);
                    if line.start - end > 1.25 {
                        point = 0.5 * (line.start + end);
                        weight = 0.42;
                    }
                }
                let d = (point - goal).abs();
                if d <= tolerance && d * weight < distance {
                    best = point;
                    distance = d * weight;
                }
            }
            best
        };
        let beat = |i: usize| start + MARKS[i] * pace;
        let grass = nearest(beat(1), 1.5 * pace, 0., false);
        let match_cut = nearest(beat(2), 2. * pace, 0., true);
        let leave = nearest(beat(3), 2. * pace, 5. / 6., false);
        let end = nearest(beat(4), 2. * pace, 0., false);
        Self {
            at: [start, grass, match_cut, leave, end],
            direction,
        }
    }

    // Cubic Hermite time mapping. The adjacent shots meet with equal speed
    // at the match cut, even when a sung pickup moves it away from the beat.
    fn time(&self, now: f64) -> f32 {
        let i = self
            .at
            .partition_point(|t| *t <= now)
            .saturating_sub(1)
            .min(3);
        let slope = |j: usize| (MARKS[j + 1] - MARKS[j]) / (self.at[j + 1] - self.at[j]);
        let tangent = |j: usize| match j {
            0 => slope(0),
            4 => slope(3),
            _ => 2. / (1. / slope(j - 1) + 1. / slope(j)),
        };
        let dt = self.at[i + 1] - self.at[i];
        let u = ((now - self.at[i]) / dt).clamp(0., 1.);
        let s = 1. - u;
        (MARKS[i]
            + (MARKS[i + 1] - MARKS[i]) * u * u * (3. - 2. * u)
            + dt * u * s * (s * tangent(i) - u * tangent(i + 1))) as f32
    }
}

#[derive(Default)]
pub(super) struct Sequence {
    chapters: Vec<Chapter>,
}

impl Sequence {
    pub(super) fn compile(lines: &[LoadedLine], seed: u64) -> Self {
        let mut chapters: Vec<Chapter> = Vec::new();
        let mut at = 0.;
        let end = lines.last().map_or(0., |l| l.end.max(l.start));
        // Keep broken or wildly out-of-range lyric timestamps bounded.
        while at <= end && chapters.len() < 4096 {
            let i = lines.partition_point(|l| l.start < at);
            let j = lines.partition_point(|l| l.start < at + 28.);
            let count = j.saturating_sub(i);
            let pace = if (1..=5).contains(&count) {
                1.
            } else {
                let variation = (seed.rotate_left(chapters.len() as u32 * 7) & 255) as f64 / 255.;
                (1.13 - 0.018 * count.min(19) as f64 + 0.09 * variation).clamp(0.83, 1.2)
            };
            let index = chapters.len() as u64;
            let mut direction = Direction::new(seed, index);
            let chorus = lines
                .get(i..j)
                .is_some_and(|verses| verses.iter().any(|l| l.is_chorus));
            let last = chapters.last().map(|c| c.direction.take);
            // A miniature only has space for one complete motif. Longer
            // tracks can reserve the match cut for a later chorus.
            if index == 0 && end <= MARKS[4] {
                direction.take = Take::Parasol;
                if count <= 5 {
                    direction.mirror = false;
                }
            }
            if chorus && last != Some(Take::Parasol) {
                direction.take = Take::Parasol;
            } else if last == Some(direction.take) {
                direction.take = match direction.take {
                    Take::Grove => Take::Poppies,
                    Take::Poppies => Take::Grove,
                    Take::Parasol if count > 9 => Take::Poppies,
                    Take::Parasol => Take::Grove,
                };
            }
            let chapter = Chapter::score(lines, at, pace, direction);
            at = chapter.at[4];
            chapters.push(chapter);
        }
        Self { chapters }
    }

    fn sample(&self, seed: u64, now: f64, reduced: bool) -> Garden {
        let now = if reduced { 0. } else { now.max(0.) };
        let i = self.chapters.partition_point(|c| c.at[4] <= now);
        let (index, t) = if let Some(chapter) = self.chapters.get(i) {
            (i as u64, chapter.time(now))
        } else {
            let since = now - self.chapters.last().map_or(0., |c| c.at[4]);
            let span = 27. + (seed % 106) as f64 / 10.;
            (
                (i as u64).saturating_add((since / span) as u64),
                (since.rem_euclid(span) * MARKS[4] / span) as f32,
            )
        };
        let route = |part: u64| {
            self.chapters
                .get(part as usize)
                .map_or_else(|| Direction::new(seed, part), |c| c.direction)
        };
        Garden {
            t,
            clock: now as f32,
            seed,
            index,
            direction: route(index),
            next: route(index.saturating_add(1)),
            pale_ink: false,
            caption: [0.; 4],
        }
    }

    pub(super) fn wind_at(&self, at: f64, seed: u64) -> bool {
        let scene = self.sample(seed, at, false);
        match scene.direction.take {
            Take::Grove => false,
            Take::Poppies => (5.45..22.2).contains(&scene.t),
            Take::Parasol => (5.45..13.75).contains(&scene.t),
        }
    }

    pub(super) fn frame(
        &self,
        mut shot: Block,
        page: &Page,
        now: f64,
        reduced: bool,
        w: f32,
        top: f32,
        body: f32,
    ) -> Frame {
        let mut garden = self.sample(shot.seed, now, reduced);
        let onset = self.sample(shot.seed, page.start, reduced);
        // The page keeps its own negative space as the lens moves behind it.
        // Only a new vocal line can select a different anchor.
        let hour = onset.t;
        let sky = !(5.45..22.2).contains(&hour);
        garden.pale_ink = !sky;
        shot.bridge = None;
        shot.focus = None;
        shot.side = if sky { 1. } else { -1. };
        if !reduced {
            let sung = page.pieces.last().map_or(page.end, |p| p.end);
            let tail = page.end.min(sung + 0.95) - now;
            let last = page
                .pieces
                .last()
                .and_then(|p| p.letters.last())
                .map_or(page.start, |g| g.start);
            let fade = ((page.end - page.start) * 0.18)
                .clamp(0.08, 0.43)
                .min(((page.end - last) * 0.47).max(0.025));
            shot.vocal *= smooth(0., fade as f32, tail as f32);
        }
        let mut frame = Frame::canvas(shot, top, body);
        frame.garden = Some(garden);
        if page.pieces.is_empty() || body <= 0. {
            return frame;
        }
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0f32, body, 0f32);
        let mut count = 0;
        for piece in &page.pieces {
            let r = piece.place.area;
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.x + r.w);
            y1 = y1.max(r.y + r.h);
            count += piece.letters.len();
        }
        let small = count <= 3;
        let narrow = w < 1.24 * body;
        let jitter = (shot.variation % 5) as f32 * 0.018 - 0.036;
        let (anchor, y, mut width, height) = if hour < 5.45 || hour >= 30. {
            (0.712 + jitter, 0.385, 0.56, if small { 0.44 } else { 0.56 })
        } else if hour < 14.1 {
            (0.205 + jitter, 0.46, 0.357, 0.53)
        } else if hour < 22.2 {
            (0.207 + jitter, 0.52, 0.337, 0.50)
        } else {
            (
                0.716 + jitter * 0.3,
                0.442,
                0.463,
                if small { 0.31 } else { 0.53 },
            )
        };
        if count > 14 || narrow {
            width = if narrow { 0.82 } else { 0.674 };
        }
        let width = w * width;
        let height = body * height;
        frame.zoom = (width / (x1 - x0).max(1.))
            .min(height / (y1 - y0).max(1.))
            .min(2.3);
        let half = (x1 - x0) * frame.zoom * 0.5;
        let anchor = if onset.direction.mirror {
            1. - anchor
        } else {
            anchor
        };
        let center = (anchor * w).clamp(half + 0.045 * w, 0.955 * w - half);
        frame.left = center - frame.zoom * (x0 + x1) * 0.5;
        frame.water = top + body * y - frame.zoom * (y0 + y1) * 0.5;
        frame
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Garden {
    /// Local score and physical time are intentionally distinct. Time stretching
    /// a vocal phrase must not speed up gravity, footfalls or the wind.
    t: f32,
    clock: f32,
    seed: u64,
    index: u64,
    direction: Direction,
    next: Direction,
    pub(super) pale_ink: bool,
    pub(super) caption: [f32; 4],
}

impl Garden {
    pub(super) fn instrumental(seed: u64, now: f64, reduced: bool) -> Self {
        Sequence::default().sample(seed, now, reduced)
    }

    fn variation(self, i: u64) -> f32 {
        let mut x = self.seed
            ^ self.index.wrapping_mul(0x9e3779b97f4a7c15)
            ^ i.wrapping_mul(0xd1b54a32d192ed03);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((x ^ (x >> 31)) >> 40) as f32 / 16_777_216.
    }
}

/// Two baselines follow the direction of the bending seed heads. The
/// rectangle includes the tilt, so pointer targets stay on the moving ink.
pub(super) fn on_wind(zone: Rect, widths: &[f32]) -> Vec<Placement> {
    let mut y = 0.;
    let slope = -0.137f32;
    let mut layout = Vec::new();
    let mut widest = 1f32;
    for (i, &units) in widths.iter().enumerate() {
        let font = if i == 0 { 1. } else { 0.815 };
        let w = (units + 0.12) * font;
        let h = font * 1.16 + w * slope.sin().abs();
        let x = i as f32 * 0.63;
        let area = Rect { x, y, w, h };
        widest = widest.max(x + w);
        layout.push(Placement {
            area,
            font,
            angle: slope,
        });
        y += h + 0.103;
    }
    let k = (zone.w / widest).min(zone.h / y.max(1.)).min(150.);
    for p in &mut layout {
        p.area.x = zone.x + p.area.x * k;
        p.area.y = zone.y + p.area.y * k;
        p.area.w *= k;
        p.area.h *= k;
        p.font *= k;
    }
    layout
}

fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let u = ((t - a) / (b - a)).clamp(0., 1.);
    u * u * u * (u * (u * 6. - 15.) + 10.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parsed_interlude_contains_the_cut_without_visible_syllables() {
        let song = crate::lyrics_page::from_parsed(folia_lyrics::parse_file(
            "ttml",
            include_str!("../../../resources/monet/summer.ttml"),
            "",
        ));
        let i = song.active(12.5).unwrap();
        assert_eq!(song.lines[i].text, folia_core::INTERLUDE_TEXT);
        let words = super::super::split(&song.lines[1], super::super::LyricStyle::Monet);
        let phrases: Vec<_> = words
            .iter()
            .map(|p| &song.lines[1].text[p.bytes.clone()])
            .collect();
        assert_eq!(phrases, ["风把", "一整个"]);
        let seq = Sequence::compile(&song.lines, 9);
        let at = |t| seq.sample(9, t, false);
        assert!((at(12.5).t - 12.5).abs() < 0.002);
        assert!((at(22.5).t - 22.5).abs() < 0.002);
        let seek = at(12.5);
        assert!(at(26.).t > seek.t);
        assert_eq!(at(12.5), seek);
        assert_eq!(seq.sample(9, 3., true), seq.sample(9, 21., true));
        assert_ne!(
            at(19.).variation(3),
            seq.sample(23, 19., false).variation(3)
        );
    }

    #[test]
    fn longer_tracks_vary_the_opening_and_avoid_replaying_the_same_take() {
        let mut lines = (0..120)
            .map(|i| LoadedLine {
                start: i as f64 * 2.1,
                end: i as f64 * 2.1 + 1.4,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let openings =
            [0, 256, 512].map(|id| Sequence::compile(&lines, id).chapters[0].direction.take);
        assert_eq!(openings, [Take::Parasol, Take::Grove, Take::Poppies]);
        for i in [16, 27, 56, 89] {
            lines[i].is_chorus = true;
        }
        for id in [0, 256, 512, 1, 257, 513] {
            let sequence = Sequence::compile(&lines, id);
            assert!(
                sequence
                    .chapters
                    .windows(2)
                    .all(|ab| ab[0].direction.take != ab[1].direction.take)
            );
        }
    }

    #[test]
    fn score_stays_monotone_and_continuous_when_phrasing_moves_the_edit() {
        let lines = (0..84)
            .map(|i| {
                let start = (i as f64) * 1.653 + if i > 20 { 3.45 } else { 0. };
                LoadedLine {
                    start,
                    end: start + 0.74,
                    is_chorus: i % 13 == 0,
                    ..Default::default()
                }
            })
            .collect::<Vec<_>>();
        let seq = Sequence::compile(&lines, 123);
        assert!(seq.chapters.len() >= 4);
        assert_eq!(seq.chapters[0].direction.take, Take::Parasol);
        assert!(
            seq.chapters
                .windows(2)
                .all(|ab| ab[0].direction.take != ab[1].direction.take)
        );
        for chapter in &seq.chapters {
            for (i, &at) in chapter.at.iter().enumerate() {
                assert!((chapter.time(at) - MARKS[i] as f32).abs() < 0.001);
                if (1..4).contains(&i) {
                    let before = chapter.time(at) - chapter.time(at - 0.01);
                    let after = chapter.time(at + 0.01) - chapter.time(at);
                    assert!((before - after).abs() < 0.0002);
                }
            }
            let mut prev = -1.;
            for i in 0..=1024 {
                let time = chapter
                    .time(chapter.at[0] + (chapter.at[4] - chapter.at[0]) * i as f64 / 1024.);
                assert!(prev < time);
                prev = time;
            }
        }
    }
}

//! Camera and type are sampled from one transport. Film time is piecewise
//! Hermite-mapped to lyrical onsets, without integrating a per-frame clock.
use super::{
    LoadedLine, LyricStyle, Page, Placement, Rect,
    director::{Block, Frame},
};
use crate::lyric_backdrop::pigment::mix;
#[cfg(windows)]
pub(super) mod native;

pub(super) fn enabled(style: LyricStyle) -> bool {
    matches!(
        style,
        LyricStyle::Roma | LyricStyle::Album | LyricStyle::Mad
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
) -> Vec<Placement> {
    let mad = style == LyricStyle::Mad;
    let single = widths.len() == 1;
    let mut max_w = 1f32;
    let mut y = 0.;
    let mut result = Vec::with_capacity(widths.len());
    for (i, units) in widths.iter().enumerate() {
        let hero = i == focus || single;
        let scale = if hero {
            1.
        } else if mad {
            0.59
        } else if style == LyricStyle::Album {
            0.64
        } else {
            0.75
        };
        let slope = match style {
            LyricStyle::Mad => {
                [-0.168, -0.087, 0.084, -0.196, -0.032, 0.123, -0.14, -0.062][motif % 8]
            }
            LyricStyle::Album => [-0.053, -0.106, 0.006, -0.072][motif % 4],
            _ => 0.,
        } as f32;
        let w = (*units + 0.08) * scale;
        let h = scale * 1.10 + (w - 0.75 * scale).max(0.) * slope.sin().abs();
        let pad = if mad { 0.075 } else { 0.128 };
        let x = if single {
            0.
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

#[derive(Default)]
pub(super) struct Sequence {
    marks: Vec<Mark>,
    mad: Vec<(f64, u8)>,
}

fn vocal(l: &LoadedLine) -> bool {
    l.text != folia_core::INTERLUDE_TEXT && !l.text.trim().is_empty()
}

impl Sequence {
    pub(super) fn compile(lines: &[LoadedLine], style: LyricStyle, seed: u64) -> Self {
        let mut s = Self::default();
        let end = lines.last().map_or(0., |l| l.start.max(l.end));
        if style == LyricStyle::Mad {
            let short = end <= 16.;
            let mut n = 0;
            let mut last = usize::MAX;
            let mut at = -2.;
            for (i, l) in lines.iter().enumerate() {
                // Even a rapid duet must not alternate light/dark at syllable rate.
                if l.start - at < 0.92 {
                    continue;
                }
                let key = seed.rotate_left((i * 13) as u32);
                let mut take = if !vocal(l) {
                    4
                } else if short {
                    [0, 1, 3, 4, 2, 5, 1, 3][n % 8]
                } else if l.is_chorus {
                    [0, 2, 5][key as usize % 3]
                } else {
                    [1, 3, 0, 5, 2][key as usize % 5]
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
    fn cue(&self, style: LyricStyle, seed: u64, time: f64, reduced: bool) -> Take {
        let now = if reduced { 0. } else { time.max(0.) };
        let mut take = Take {
            clock: now as f32,
            ..Default::default()
        };
        if style == LyricStyle::Mad {
            let i = self
                .mad
                .partition_point(|(at, _)| *at <= now)
                .saturating_sub(1);
            let (at, shot) = self.mad.get(i).copied().unwrap_or((0., 0));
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
        reduced: bool,
        w: f32,
        h: f32,
        top: f32,
        body: f32,
    ) -> Frame {
        let mut take = self.cue(style, shot.seed, time, reduced);
        let anchor = self.cue(style, shot.seed, page.start, reduced);
        shot.focus = None;
        shot.bridge = None;
        if !reduced {
            let sung = page.pieces.last().map_or(page.end, |p| p.end);
            let last = page
                .pieces
                .last()
                .and_then(|p| p.letters.last())
                .map_or(page.start, |g| g.start);
            let tail = page.end.min(
                sung + if style == LyricStyle::Mad {
                    0.355
                } else {
                    0.185
                },
            );
            let release: f64 = if style == LyricStyle::Mad {
                0.101
            } else {
                0.243
            };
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
            let motion = if !reduced && style == LyricStyle::Mad {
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
            let cx = (w * layout[0]).clamp(half + 0.042 * w, 0.958 * w - half);
            let cy = top + (body * layout[1]).clamp(height, body - height);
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
        }
        frame.take = Some(take);
        frame
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Take {
    pub time: f32,
    pub clock: f32,
    pub kind: u8,
    pub phase: f32,
    pub flip: bool,
    pub hit: f32,
    pub words: [f32; 4],
    pub legibility: f32,
    pub caption: f32,
}
impl Take {
    pub(super) fn instrumental(style: LyricStyle, seed: u64, time: f64, reduced: bool) -> Self {
        Sequence::default().cue(style, seed, time, reduced)
    }
    fn composition(self, style: LyricStyle, count: usize) -> [f32; 4] {
        let tiny = count <= 2;
        match style {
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
                4 => [0.231, 0.318, 0.359, 0.456],
                _ => [0.226, 0.452, 0.342, 0.476],
            },
            _ => match self.kind {
                0 => [0.322, 0.478, 0.518, 0.687],
                1 => [0.643, 0.507, 0.576, 0.708],
                2 => [0.50, 0.49, 0.572, if tiny { 0.613 } else { 0.661 }],
                3 => [0.277, 0.519, 0.446, 0.672],
                4 => [0.493, 0.473, 0.392, 0.302],
                _ => [0.664, 0.492, 0.547, 0.721],
            },
        }
    }
    pub fn light_ground(self, style: LyricStyle, p: Pigments) -> bool {
        lighter(self.backdrop(style, p))
    }
    pub fn backdrop(self, style: LyricStyle, p: Pigments) -> u32 {
        match style {
            LyricStyle::Roma => {
                if matches!(self.kind, 1 | 3 | 5) {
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
                0 | 5 => p.paper,
                3 => p.field,
                _ => p.ink,
            },
        }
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

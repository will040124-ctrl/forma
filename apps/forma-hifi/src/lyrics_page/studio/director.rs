//! Song-time editing. The score knows about lines and rests, not pixels.
//! Cuts are quantised to shaped onsets once a page has a measured layout.
//! Sampling a frame has no playback history, including inside an instrumental.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ShotSize {
    Wide,
    Detail,
    Distant,
    Rest,
}

#[derive(Clone, Copy, Debug)]
struct Cue {
    side: f32,
    variation: usize,
    chorus: bool,
    end: f64,
    gap: bool,
    next: f64,
    tempo: f64,
}

pub(super) struct Score {
    pub id: u64,
    pub(super) seed: u64,
    cues: Vec<Cue>,
    pub(super) garden: std::cell::OnceCell<super::monet::Sequence>,
    pub(super) films: [std::cell::OnceCell<super::reels::Sequence>; 4],
}

impl Score {
    pub(super) fn compile(lines: &[LoadedLine], id: u64) -> Self {
        // Include the whole song, so different edits of the same recording
        // can differ without changing whenever its cover finishes loading.
        let mut seed = id ^ 0xcbf29ce484222325;
        let mut durations = Vec::new();
        for l in lines {
            for byte in l
                .text
                .bytes()
                .chain(l.start.to_bits().to_le_bytes())
                .chain(l.end.to_bits().to_le_bytes())
                .chain([l.is_chorus as u8])
            {
                seed = (seed ^ u64::from(byte)).wrapping_mul(1099511628211);
            }
            for w in &l.words {
                seed = (seed ^ w.0.to_bits())
                    .rotate_left(19)
                    .wrapping_mul(0x9e3779b97f4a7c15);
                if (0.08..1.6).contains(&(w.1 - w.0)) {
                    durations.push(w.1 - w.0);
                }
            }
        }
        durations.sort_unstable_by(f64::total_cmp);
        let tempo = durations
            .get(durations.len() / 2)
            .copied()
            .unwrap_or(0.47)
            .clamp(0.23, 0.80);
        let mut section = 0;
        let mut ordinal = 0;
        let cues = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                if i > 0
                    && (line.is_chorus != lines[i - 1].is_chorus
                        || line.start - lines[i - 1].end > 2.8)
                {
                    section += 1;
                    ordinal = 0;
                }
                let cut = seed.rotate_left((section * 11 + ordinal * 7) as u32);
                let variation =
                    ((cut as u32 ^ (cut >> 32) as u32) as usize % 24 + ordinal * 5 + section * 3)
                        % 24;
                ordinal += 1;
                let next = lines.get(i + 1).map_or(f64::INFINITY, |l| l.start);
                // A number of LRC sources use the next line's start as the end,
                // even when the last synced syllable finished several bars ago.
                let sung = line
                    .words
                    .iter()
                    .rev()
                    .find(|(_, t, s)| *t > line.start && !s.trim().is_empty())
                    .map_or(line.end, |w| w.1);
                let end = if line.end - sung > 2.8 {
                    sung
                } else {
                    line.end
                };
                let end = end.max(line.start + 0.05).min(next);
                Cue {
                    side: if (variation / 3) % 2 == 0 { 1. } else { -1. },
                    tempo,
                    variation,
                    chorus: line.is_chorus,
                    end,
                    gap: next - end > 2.8,
                    next,
                }
            })
            .collect();
        Self {
            id,
            seed,
            cues,
            garden: Default::default(),
            films: Default::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Block {
    pub size: ShotSize,
    pub seed: u64,
    pub side: f32,
    pub variation: usize,
    pub vocal: f32,
    pub time: f32,
    pub local: f32,
    pub chorus: bool,
    pub focus: Option<usize>,
    pub bridge: Option<Bridge>,
}

impl Block {
    /// Continue through an instrumental in musical phrases. Derive both
    /// sides of a cut from its index, even on a backwards seek.
    fn rest(mut self, elapsed: f64, span: f64, remaining: f64) -> Self {
        let index = (elapsed / span).floor() as usize;
        let local = elapsed.rem_euclid(span);
        self.size = ShotSize::Rest;
        self.vocal = 0.;
        self.variation = (self.variation + index + 1) % 6;
        self.local = local as f32;
        self.side *= if index % 2 == 0 { -1. } else { 1. };
        let incoming = local < span * 0.5;
        let distance = if incoming { local } else { span - local };
        let edge = index + usize::from(!incoming);
        // Leave enough room to resolve before the next sung phrase.
        let runway = remaining + if incoming { local } else { local - span };
        if edge > 0 && distance < 0.41 && runway > 1.12 {
            self.bridge = Some(Bridge {
                incoming,
                progress: ease(if incoming {
                    distance / 0.41
                } else {
                    1. - distance / 0.41
                }),
                side: if incoming { self.side } else { -self.side },
                seed: self.seed.rotate_left((edge % 64) as u32),
            });
        }
        self
    }
}

impl Score {
    pub(super) fn sample(
        &self,
        i: usize,
        page: &Page,
        now: f64,
        reduced: bool,
        reveal: bool,
    ) -> Block {
        let cue = self.cues[i];
        let intro = now < page.start;
        let tail = now - cue.end;
        let rest = intro || (cue.gap && tail >= 0.85) || page.pieces.is_empty();
        let since = if intro {
            now.max(0.)
        } else if rest {
            (tail - 0.85).max(0.)
        } else {
            (now - page.start).max(0.)
        };
        let mut block = Block {
            size: ShotSize::Wide,
            seed: self.seed,
            side: cue.side,
            variation: cue.variation,
            vocal: if rest {
                0.
            } else if cue.gap && !reduced {
                1. - ease((tail - 0.22) / 0.63)
            } else {
                1.
            },
            time: now as f32,
            local: since as f32,
            chorus: cue.chorus,
            focus: None,
            bridge: None,
        };
        if reduced {
            block.time = 0.;
            block.local = 0.;
            block.side = 1.;
            block.variation = 0;
            block.chorus = false;
            return block;
        }
        if rest {
            let span = (cue.tempo * 12.).clamp(4.1, 7.2);
            let remaining = if intro {
                page.start - now
            } else {
                cue.next - now
            };
            // Hold the last composition if a cycle would land on the vocal pickup.
            let stop = since + remaining;
            let cycle = (stop / span).floor();
            let elapsed = if stop.is_finite() && cycle > 0. && stop - cycle * span < 1.12 {
                since.min(cycle * span - 0.001)
            } else {
                since
            };
            block = block.rest(elapsed, span, stop - elapsed);
        } else if reveal {
            let k = page.cuts.partition_point(|cut| cut.at <= now);
            if k > 0 {
                let cut = page.cuts[k - 1];
                block.size = cut.size;
                block.focus = cut.focus;
                block.local = (now - cut.at) as f32;
            }
        }
        block
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Cut {
    at: f64,
    size: ShotSize,
    focus: Option<usize>,
}

impl Score {
    pub(super) fn edit(&self, index: usize, pieces: &[Piece], style: LyricStyle) -> Vec<Cut> {
        let cue = self.cues[index];
        let mut cuts = Vec::with_capacity(3);
        let Some(first) = pieces.first() else {
            return cuts;
        };
        let span = cue.end - first.start;
        // A breath, a fast exchange, or a long wrapped line needs a stable read.
        let notes = pieces.iter().flat_map(Piece::letters);
        let Some(last) = notes.clone().last() else {
            return cuts;
        };
        let count = notes.clone().count();
        if span < 1.65
            || count < 3
            || count > 23
            || pieces.iter().any(|p| p.vertical)
            || style == LyricStyle::Mirror
                && pieces.iter().any(|p| {
                    (p.place.area.y + p.place.area.h - first.place.area.y - first.place.area.h)
                        .abs()
                        > 1.
                })
        {
            return cuts;
        }
        let last_onset = last.start;
        // Each director uses the same measured onsets but edits differently.
        // Stone cuts into a held inscription, the garden opens out from a
        // flower, the record follows a rapid cluster in two or three steps.
        let album = style == LyricStyle::Album;
        let garden = style == LyricStyle::Monet;
        let stone = style == LyricStyle::Roma;
        let lead = (garden || cue.chorus || (!album && cue.variation % 3 == 1)) && count >= 4;
        let interval = if album {
            (cue.tempo * 0.95).clamp(0.30, 0.60)
        } else if garden {
            (cue.tempo * 2.5).clamp(0.70, 1.12)
        } else {
            (cue.tempo * 1.6).clamp(0.47, 0.87)
        };
        if !lead && span < if album { 1.75 } else { 2.4 } {
            return cuts;
        }
        if !cue.chorus && ((stone && cue.variation % 5 == 2) || (garden && cue.variation % 4 == 0))
        {
            return cuts;
        }
        let held = pieces
            .iter()
            .flat_map(Piece::letters)
            .filter(|g| {
                g.start - first.start >= 0.58
                    && g.start + 0.95 < cue.end
                    && g.start + 0.36 < last_onset
            })
            .max_by(|a, b| (a.end - a.start).total_cmp(&(b.end - b.start)));
        let mut target = if lead {
            first.start
        } else if stone && let Some(note) = held {
            note.start
        } else {
            first.start
                + (span
                    * if album {
                        0.21
                    } else {
                        0.28 + 0.04 * (cue.variation % 5) as f64
                    })
                .clamp(0.46, 1.68)
        };
        let limit = if album && count >= 6 {
            3
        } else if !garden && cue.chorus && span >= 2.9 {
            2
        } else {
            1
        };
        let mut previous = first.start - 1.;
        for (idx, g) in notes.enumerate() {
            if g.start < target - 0.001 || g.start < previous + interval {
                continue;
            }
            if g.start >= last_onset - 0.32 || cue.end - g.start < 0.84 {
                break;
            }
            let next = cuts.len();
            if next >= limit {
                break;
            }
            cuts.push(Cut {
                at: g.start,
                size: ShotSize::Detail,
                focus: Some(idx),
            });
            previous = g.start;
            target = previous + interval;
        }
        if let Some(last_cut) = cuts.last() {
            // Restore the complete lyric before the final held note.
            let release = pieces
                .iter()
                .flat_map(Piece::letters)
                .find(|g| g.start >= last_cut.at + interval && cue.end - g.start >= 0.36)
                .map(|g| g.start);
            if let Some(at) = release {
                cuts.push(Cut {
                    at,
                    size: if garden || cue.variation % 3 == 2 {
                        ShotSize::Distant
                    } else {
                        ShotSize::Wide
                    },
                    focus: None,
                });
            } else {
                cuts.clear();
            }
        }
        cuts
    }
}

/// A single camera projects the artwork, glyph origins and seek targets.
/// The water plane is the pivot of a change of lens.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub shot: Block,
    pub garden: Option<super::monet::Garden>,
    pub take: Option<super::reels::Take>,
    pub zoom: f32,
    pub water: f32,
    pub left: f32,
    pub baseline: f32,
    pub top: f32,
    pub bottom: f32,
    pub moon: [f32; 2],
    pub radius: f32,
}
impl Frame {
    pub(super) fn compose(shot: Block, page: &Page, w: f32, top: f32, body: f32) -> Self {
        let baseline = body * WATERLINE;
        let detail = shot.size == ShotSize::Detail;
        let distant = shot.size == ShotSize::Distant;
        let rest = shot.size == ShotSize::Rest;
        let drift = (shot.local * 0.51).sin();
        let side = shot.side;
        let water = top
            + body
                * (if detail {
                    0.665
                } else if distant {
                    0.48
                } else if rest {
                    0.52 + 0.11 * (shot.variation % 2) as f32
                } else {
                    [0.602, 0.68, 0.55][shot.variation % 3]
                } + 0.007 * drift);
        let (lo, hi) = page.pieces.iter().fold((w, 0f32), |(l, r), p| {
            (
                l.min(p.place.area.x),
                r.max(p.place.area.x + p.place.area.w),
            )
        });
        let wide = if distant {
            0.66
        } else if shot.chorus {
            1.02
        } else {
            0.92
        };
        let mut zoom = wide + 0.012 * drift;
        let mut focus = (lo + hi) * 0.5;
        let mut center = w * 0.5 - side * (w * 0.445 - (hi - lo) * zoom * 0.5).clamp(0., w * 0.182);
        if let Some(idx) = shot.focus {
            // Include everything sung before the next edit in this crop.
            let stop = page
                .cuts
                .iter()
                .find(|c| {
                    c.focus.is_some_and(|k| k > idx)
                        || (c.focus.is_none() && c.size != ShotSize::Detail)
                })
                .map_or(page.end, |c| c.at);
            let mut l = w;
            let mut r = 0f32;
            let mut em = 1f32;
            for (piece, letter) in page
                .pieces
                .iter()
                .flat_map(|p| p.letters().iter().map(move |g| (p, g)))
                .skip(idx)
                .take_while(|(_, g)| g.start < stop)
            {
                let x = piece.place.area.center()[0] + letter.x;
                l = l.min(x - letter.width * 0.5);
                r = r.max(x + letter.width * 0.5);
                em = em.max(piece.place.font);
            }
            zoom = (body * 0.486 / em)
                .min(w * 0.68 / (r - l).max(1.))
                .clamp(1., 4.2);
            focus = (l + r) * 0.5;
            center = w * (0.50 - side * 0.088);
        }
        let left = center - focus * zoom + w * drift * 0.009 * side;
        let v = shot.variation % 3;
        let radius = body.min(w * 0.88)
            * (if detail {
                0.415
            } else if rest {
                [0.255, 0.408, 0.125][v]
            } else if distant {
                0.083
            } else {
                [0.121, 0.195, 0.090][v]
            })
            * (1. + 0.035 * drift);
        let mx = w
            * (0.5
                + side
                    * (if detail {
                        0.496
                    } else if rest {
                        [0.18, 0.29, 0.03][v]
                    } else {
                        [0.263, 0.321, 0.227][v]
                    })
                - 0.010 * drift);
        let my = if detail {
            water - 0.39 * body
        } else if rest {
            water - radius * 0.80 - body * 0.11 + body * 0.045 * drift
        } else {
            top + body * ([0.158, 0.151, 0.142][v] + 0.019 * drift)
        };
        Self {
            shot,
            zoom,
            left,
            water,
            baseline,
            top,
            bottom: top + body,
            garden: None,
            take: None,
            moon: [mx, my],
            radius,
        }
    }
    pub(super) fn instrumental(song: u64, now: f64, h: f32, reduced: bool) -> Self {
        let seed = song.wrapping_mul(0x9e3779b97f4a7c15).rotate_left(21);
        let time = if reduced { 0. } else { now.max(0.) };
        let span = 4.8 + (seed % 220) as f64 * 0.01;
        let shot = Block {
            size: ShotSize::Rest,
            seed,
            side: if seed & 1 == 0 { 1. } else { -1. },
            variation: (seed >> 8) as usize % 6,
            vocal: 0.,
            time: time as f32,
            local: 0.,
            chorus: false,
            focus: None,
            bridge: None,
        }
        .rest(time, span, f64::INFINITY);
        Self::canvas(shot, 0., h)
    }

    pub(super) fn canvas(shot: Block, top: f32, body: f32) -> Self {
        Self {
            shot,
            zoom: 1.,
            water: 0.,
            left: 0.,
            baseline: 0.,
            top,
            bottom: top + body,
            garden: None,
            take: None,
            moon: [0.; 2],
            radius: 0.,
        }
    }

    /// Lay a crop around all the syllables in this shot. A cut always
    /// resolves to the complete composition, including the final syllable.
    pub(super) fn gallery(
        shot: Block,
        page: &Page,
        w: f32,
        top: f32,
        body: f32,
        style: LyricStyle,
    ) -> Self {
        let mut frame = Self::canvas(shot, top, body);
        if shot.size == ShotSize::Rest {
            return frame;
        }
        let detail = shot.size == ShotSize::Detail;
        let start = shot.focus.unwrap_or(0);
        let stop = if detail {
            page.cuts
                .iter()
                .find(|c| c.focus.is_none_or(|i| i > start))
                .map_or(f64::INFINITY, |c| c.at)
        } else {
            f64::INFINITY
        };
        let mut bounds = [w, body, 0f32, 0f32];
        for (p, g) in page
            .pieces
            .iter()
            .flat_map(|p| p.letters().iter().map(move |g| (p, g)))
            .skip(start)
            .take_while(|(_, g)| g.start < stop)
        {
            let [x, y] = p.place.area.center();
            let half = (g.width * 0.54).max(0.29 * p.place.font);
            bounds[0] = bounds[0].min(x + g.x - half);
            bounds[1] = bounds[1].min(y - p.place.font * 0.62);
            bounds[2] = bounds[2].max(x + g.x + half);
            bounds[3] = bounds[3].max(y + p.place.font * 0.62);
        }
        let [x0, y0, x1, y1] = bounds;
        let v = shot.variation;
        let drift = (shot.local * 0.66).sin();
        let (wf, hf) = match style {
            LyricStyle::Roma => (0.61, 0.62),
            LyricStyle::Monet => (0.625, 0.61),
            _ => (0.68, 0.70),
        };
        let z = if detail {
            4.5
        } else if shot.size == ShotSize::Distant {
            0.88
        } else if style == LyricStyle::Monet {
            1.54
        } else {
            1.35
        };
        let zoom = if detail {
            (w * 0.69 / (x1 - x0).max(1.)).min(body * 0.71 / (y1 - y0).max(1.))
        } else {
            (w * wf / (x1 - x0).max(1.)).min(body * hf / (y1 - y0).max(1.))
        };
        frame.zoom = zoom.min(z) * (1. + drift * 0.014);
        let free = ((w - (x1 - x0) * frame.zoom) * 0.5 - 0.072 * w).clamp(0., w * 0.234);
        let balance = if style == LyricStyle::Roma {
            0.94
        } else if style == LyricStyle::Monet {
            0.47
        } else {
            0.69 + 0.07 * (v % 5) as f32
        };
        frame.left =
            w * 0.5 - free * shot.side * balance - (x0 + x1) * frame.zoom * 0.5 + w * 0.009 * drift;
        frame.baseline = (y0 + y1) * 0.5;
        let center = if detail {
            0.48
        } else if style == LyricStyle::Monet {
            0.423
        } else {
            [0.44, 0.50, 0.554][v % 3]
        };
        frame.water = top + body * (center + 0.011 * drift);
        // Carry the eye from the outgoing subject into the new plane.
        if let Some(link) = shot.bridge {
            let v = link.coverage();
            let direction = if link.incoming { -1. } else { 1. };
            let (x, y, scale) = match style {
                LyricStyle::Roma => (0.10 * link.side, 0., 1. + v * 0.16),
                LyricStyle::Monet => (0.022 * link.side, -0.061, 1. - v * 0.055),
                _ => (0., 0., 1. + 0.32 * v),
            };
            frame.left = w * 0.5 + (frame.left - w * 0.5) * scale + direction * w * x * v;
            frame.water += direction * body * y * v;
            frame.zoom *= scale;
        }
        frame
    }

    pub(super) fn point(self, x: f32, y: f32) -> [f32; 2] {
        [
            self.left + self.zoom * x,
            self.water + self.zoom * (y - self.baseline),
        ]
    }
    pub(super) fn target(self, r: Rect, width: f32) -> Option<Rect> {
        let [x, y] = self.point(r.x, r.y);
        let (x0, y0) = (x.max(0.), y.max(self.top));
        let (x1, y1) = (
            (x + self.zoom * r.w).min(width),
            (y + self.zoom * r.h).min(self.bottom),
        );
        (x1 > x0 && y1 > y0).then_some(Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        })
    }
}
/// The cue on the right owns both halves of an edit. Time is expressed
/// relative to the actual boundary so seeking across a join is reversible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bridge {
    pub incoming: bool,
    pub progress: f32,
    pub side: f32,
    pub seed: u64,
}
impl Bridge {
    pub fn coverage(self) -> f32 {
        if self.incoming {
            1. - self.progress
        } else {
            self.progress
        }
    }
}
impl Score {
    pub(super) fn bridge(
        &self,
        lines: &[LoadedLine],
        i: usize,
        now: f64,
        style: LyricStyle,
    ) -> Option<Bridge> {
        let cue = self.cues[i];
        let mut edges = [
            (i, lines[i].start),
            (i + 1, lines.get(i + 1).map_or(f64::INFINITY, |l| l.start)),
            (i, cue.end + 0.85),
        ];
        if !cue.gap {
            edges[2].1 = f64::INFINITY;
        }
        for (n, (at, edge)) in edges.into_iter().enumerate() {
            if !edge.is_finite() || (edge - now).abs() > 0.68 || edge <= 0.20 {
                continue;
            }
            let right = self.cues[at];
            let last = at.checked_sub(1).map(|k| self.cues[k]);
            let section = n == 2 || last.is_none_or(|l| l.gap || l.chorus != right.chorus);
            let select = match style {
                LyricStyle::Roma => at % 2 == 1 || right.variation % 4 == 1,
                LyricStyle::Monet => at % 2 == 0 || right.variation % 5 == 2,
                LyricStyle::Album => right.chorus || at % 3 == 1,
                _ => return None,
            };
            let before = if n == 2 {
                0.85
            } else if at == 0 {
                edge
            } else {
                edge - lines[at - 1].start
            };
            let after = if n == 2 {
                lines.get(at + 1).map_or(5., |l| l.start - edge)
            } else {
                right.end - edge
            };
            if (!select && !section) || before.min(after) < 0.67 {
                continue;
            }
            let span: f64 = match style {
                LyricStyle::Monet => 0.47,
                LyricStyle::Album => 0.24,
                _ => 0.34,
            };
            let span = (span * (if section { 1.24 } else { 1. }))
                .min(before * 0.38)
                .min(after * 0.38);
            let incoming = now >= edge;
            let duration = span * if incoming { 0.82 } else { 1. };
            let p = if incoming {
                (now - edge) / duration
            } else {
                1. + (now - edge) / duration
            };
            if (0.0..=1.).contains(&p) {
                return Some(Bridge {
                    incoming,
                    progress: ease(p),
                    side: right.side,
                    seed: self.seed.rotate_left((at % 64) as u32),
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Vec<LoadedLine> {
        (0..18)
            .map(|n| {
                let start = 2. + n as f64 * 5.;
                LoadedLine {
                    start,
                    end: start + 4.,
                    text: "风吹过古城".into(),
                    is_chorus: n % 5 == 1,
                    words: vec![
                        (start, start + 0.36, "风".into()),
                        (start + 0.36, start + 4., "吹过古城".into()),
                    ],
                    ..Default::default()
                }
            })
            .collect()
    }

    #[test]
    fn the_same_transition_covers_a_seek_to_either_side_of_the_edit() {
        let lines = song();
        let score = Score::compile(&lines, 91);
        let at = lines[1].start;
        for style in [LyricStyle::Roma, LyricStyle::Monet, LyricStyle::Album] {
            let a = score.bridge(&lines, 0, at - 0.0001, style).unwrap();
            let b = score.bridge(&lines, 1, at, style).unwrap();
            assert!(!a.incoming && b.incoming);
            assert_eq!((a.seed, a.side), (b.seed, b.side));
            assert!((a.coverage() - b.coverage()).abs() < 0.001);
            assert!(score.bridge(&lines, 1, at + 0.9, style).is_none());
        }
    }

    #[test]
    fn instrumental_edits_continue_without_words_and_freeze_in_reduced_motion() {
        let at = |t, reduced| Frame::instrumental(0, t, 490., reduced).shot;
        let before = at(4.7999, false);
        let after = at(4.8, false);
        assert_eq!(before.vocal, 0.);
        assert_ne!(before.variation, after.variation);
        let a = before.bridge.unwrap();
        let b = after.bridge.unwrap();
        assert_eq!((a.seed, a.side), (b.seed, b.side));
        assert!(!a.incoming && b.incoming);
        assert!((a.coverage() - b.coverage()).abs() < 0.001);
        assert_eq!(at(0., true), at(803.37, true));
        assert_eq!(at(4.7999, false), before);
        assert_ne!(Frame::instrumental(382, 4.8, 490., false).shot, after);
    }

    #[test]
    fn track_and_late_verses_both_affect_the_score() {
        let mut music = song();
        let a = Score::compile(&music, 126);
        let b = Score::compile(&music, 127);
        assert_ne!(a.seed, b.seed);
        assert!(
            a.cues
                .iter()
                .zip(b.cues.iter())
                .filter(|(a, b)| a.variation != b.variation)
                .count()
                > 12
        );
        let c = Score::compile(&music, 126);
        assert_eq!(a.seed, c.seed);
        music[17].text.push('。');
        assert_ne!(a.seed, Score::compile(&music, 126).seed);
    }
    #[test]
    fn detail_cuts_follow_voice_and_return_to_a_readable_wide_shot() {
        let music = song();
        let score = Score::compile(&music, 23);
        let start = music[1].start;
        let letters: Vec<_> = (0..5)
            .map(|n| {
                let a = start + n as f64 * 0.70;
                Letter {
                    art: Default::default(),
                    x: (n as f32 - 2.) * 55.,
                    width: 49.,
                    shape: WrappedLine::default(),
                    start: a,
                    end: a + 0.7,
                }
            })
            .collect();
        let pieces = vec![Piece {
            line: 1,
            line_end: start + 4.,
            ordinal: 0,
            vertical: false,
            hero: true,
            place: Placement {
                area: Rect {
                    x: 250.,
                    y: 95.,
                    w: 275.,
                    h: 60.,
                },
                font: 50.,
                angle: 0.,
            },
            text: "风吹过古城".into(),
            letters,
            width: 275.,
            start,
            end: start + 4.,
        }];
        let cuts = score.edit(1, &pieces, LyricStyle::Roma);
        assert!(cuts.len() >= 2);
        assert_eq!(cuts[0].size, ShotSize::Detail);
        assert!(cuts.last().unwrap().focus.is_none());
        assert!(
            cuts.iter()
                .all(|c| pieces[0].letters.iter().any(|g| g.start == c.at))
        );
        let p = Page {
            #[cfg(all(windows, feature = "cinema-preview"))]
            inscription: Default::default(),
            #[cfg(feature = "cinema-preview")]
            cue: None,
            pieces,
            lines: 1..2,
            motif: 0,
            start,
            end: start + 4.,
            cuts,
        };
        let frame = |t| {
            Frame::gallery(
                score.sample(1, &p, t, false, true),
                &p,
                880.,
                40.,
                370.,
                LyricStyle::Roma,
            )
        };
        let a = frame(start + 0.08);
        let b = frame(start + 3.9);
        assert!(a.zoom > b.zoom);
        assert_eq!(a.shot, frame(start + 0.08).shot);
        let target = a.target(p.pieces[0].place.area, 880.).unwrap();
        let [x, y] = a.point(277.5, 125.);
        assert!((target.x..=target.x + target.w).contains(&x));
        assert!((target.y..=target.y + target.h).contains(&y));
        assert_eq!(
            score.sample(1, &p, start + 0.08, true, true),
            score.sample(1, &p, start + 2., true, true)
        );
        assert_eq!(
            score.sample(1, &p, start + 0.08, false, false).size,
            ShotSize::Wide
        );
        assert_eq!(score.sample(0, &p, 0.1, false, true).size, ShotSize::Rest);
        let end = score.sample(17, &p, music[17].end + 2., false, true);
        assert_eq!((end.size, end.vocal), (ShotSize::Rest, 0.));
    }
}

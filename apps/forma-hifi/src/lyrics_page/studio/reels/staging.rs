//! Shared placement for automatic scores and hand-authored studies.
//! A line keeps its resting anchor and approach across camera cuts.
use super::super::{Phrase, graphemes, timing};
use super::{LoadedLine, LyricStyle, Placement, Rect, cinema};
use LyricStyle::{Coast, Roma};
mod automatic;
pub(super) use automatic::compile;

#[derive(Clone, Copy, Debug)]
enum Align {
    Left,
    Centre,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    Left,
    Right,
    Above,
    Hold,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::lyrics_page::studio) struct Cue {
    align: Align,
    anchor: [f32; 2],
    from: From,
    seconds: f64,
    form: Form,
    // Available width in normal landscape composition. Sample films use their
    // authored measurements, full songs negotiate this with the camera.
    available: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
enum Form {
    Row,
    Column,
    Solo,
    Rows {
        first: usize,
        second: usize,
    },
    Pair {
        split: usize,
        indent: f32,
        answer: From,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::lyrics_page::studio) struct Arrival {
    pub first: [f32; 2],
    pub second: [f32; 2],
    pub recede: f32,
}

impl From {
    fn offset(self) -> [f32; 2] {
        match self {
            From::Left => [-0.38, 0.],
            From::Right => [0.38, 0.],
            From::Above => [0., -0.34],
            From::Hold => [0., 0.],
        }
    }
}

impl Cue {
    pub(in crate::lyrics_page::studio) fn for_line(
        style: LyricStyle,
        line: &LoadedLine,
    ) -> Option<Self> {
        if !cinema::study(style) || line.framing.is_some() {
            return None;
        }
        authored(style, &line.text)
    }

    pub(in crate::lyrics_page::studio) fn solo(self) -> bool {
        matches!(self.form, Form::Solo)
    }

    pub(in crate::lyrics_page::studio) fn vertical(self) -> bool {
        matches!(self.form, Form::Column)
    }

    // Keep entire source graphemes and original karaoke times on both sides
    // of a break, including punctuation attached to a sung word.
    pub(in crate::lyrics_page::studio) fn phrases(self, line: &LoadedLine) -> Vec<Phrase> {
        let units = graphemes(&line.text);
        if units.is_empty() {
            return Vec::new();
        }
        let times = timing::timeline(line, &units);
        let mut cuts = vec![0];
        if let Form::Rows { first, second } = self.form {
            cuts.extend([first, second]);
        }
        if let Form::Pair { split, .. } = self.form {
            if split > 0 && split < units.len() {
                cuts.push(split);
            }
        }
        cuts.push(units.len());
        cuts.windows(2)
            .map(|range| {
                let (a, b) = (range[0], range[1]);
                Phrase {
                    bytes: units[a].start..units[b - 1].end,
                    glyphs: times[a..b].to_vec(),
                }
            })
            .collect()
    }

    pub(in crate::lyrics_page::studio) fn pair(
        self,
        zone: Rect,
        widths: &[f32],
    ) -> Option<Vec<Placement>> {
        if let Form::Rows { .. } = self.form {
            let widest = widths.iter().copied().fold(0.1, f32::max) + 0.12;
            let em = (zone.w / widest)
                .min(zone.h / (widths.len() as f32 * 1.38))
                .min(175.);
            return Some(
                widths
                    .iter()
                    .enumerate()
                    .map(|(i, &advance)| {
                        let shift = match self.align {
                            Align::Left => 0.,
                            Align::Centre => 0.5,
                            Align::Right => 1.,
                        } * (widest - advance - 0.12);
                        Placement {
                            area: Rect {
                                x: zone.x + shift * em,
                                y: zone.y + 1.38 * em * i as f32,
                                w: (advance + 0.12) * em,
                                h: 1.24 * em,
                            },
                            angle: 0.,
                            font: em,
                        }
                    })
                    .collect(),
            );
        }
        let Form::Pair { indent, .. } = self.form else {
            return None;
        };
        let [a, b] = widths else { return None };
        let offsets = [(-indent).max(0.), indent.max(0.)];
        let widths = [*a + 0.10, *b * 1.12 + 0.10];
        let w = (offsets[0] + widths[0]).max(offsets[1] + widths[1]);
        let em = (zone.w / w).min(zone.h / 2.59).min(180.);
        Some(
            (0..2)
                .map(|i| Placement {
                    font: em * [1., 1.12][i],
                    angle: 0.,
                    area: Rect {
                        x: zone.x + offsets[i] * em,
                        y: zone.y + [0., 1.30][i] * em,
                        w: widths[i] * em,
                        h: [1.20, 1.29][i] * em,
                    },
                })
                .collect(),
        )
    }

    pub(super) fn arrival(self, second_age: Option<f64>) -> Arrival {
        let first = if self.solo() {
            [0.; 2]
        } else {
            self.from.offset()
        };
        if let Form::Pair { answer, .. } = self.form {
            let t = ((second_age.unwrap_or(-1.) + 0.08) / 0.41).clamp(0., 1.) as f32;
            Arrival {
                first,
                second: answer.offset(),
                recede: t * t * (3. - 2. * t),
            }
        } else {
            Arrival {
                first,
                second: first,
                recede: 0.,
            }
        }
    }

    // The point names the edge or centre of the fully revealed line. Both
    // motion endpoints are constrained before interpolation. A narrow window
    // shortens the path instead of clipping the text or changing its timing.
    pub(super) fn position(self, span: [f32; 2], elapsed: f64, duration: f64) -> [f32; 2] {
        let [w, h] = span;
        let align = match self.align {
            Align::Left => w,
            Align::Right => -w,
            Align::Centre => 0.,
        };
        let constrain = |x: f32, y: f32| {
            let mx = (w + 0.047).min(0.5);
            let my = (h + 0.043).min(0.5);
            [x.clamp(mx, 1. - mx), y.clamp(my, 1. - my)]
        };
        let [x, y] = constrain(self.anchor[0] + align, self.anchor[1]);
        let (dx, dy) = match self.from {
            From::Left => (-0.115, 0.),
            From::Right => (0.115, 0.),
            From::Above => (0., if self.solo() { -0.108 } else { -0.145 }),
            From::Hold => return [x, y],
        };
        let [a, b] = constrain(x + dx, y + dy);
        let span = self.seconds.min(0.38 * duration).max(0.001);
        let t = (elapsed / span).clamp(0., 1.) as f32;
        let remaining = (1. - t).powi(2) * (1. + 1.35 * t);
        [x + (a - x) * remaining, y + (b - y) * remaining]
    }

    // The line shares a rail with its opening shot. Keep that rail over
    // later cuts so a camera change cannot teleport a half-sung phrase.
    pub(super) fn travelling(
        self,
        style: LyricStyle,
        shot: u8,
        span: [f32; 2],
        elapsed: f64,
        duration: f64,
        amount: f32,
    ) -> [f32; 2] {
        let origin = self.position(span, elapsed, duration);
        if self.available.is_none() || amount == 0. || self.from == From::Hold || duration < 0.94 {
            return origin;
        }
        let progress = (elapsed / duration.max(0.01)).clamp(0., 1.) as f32;
        let u = progress * progress * (3. - 2. * progress);
        let arc = 4. * u * (1. - u);
        let side = if self.anchor[0] < 0.50 { 1. } else { -1. };
        let [dx, dy] = match (style, shot) {
            // Track the passing shoreline, compress the path in a carriage,
            // and follow the vanishing point when entering the tunnel.
            (Coast, 0) => [-0.046 * u, -0.013 * arc],
            (Coast, 1 | 3) => [-0.017 * u, 0.006 * arc],
            (Coast, 2) => [0.038 * side * u, 0.024 * u],
            (Coast, _) => [0.032 * u, -0.024 * arc - 0.014 * u],
            // Lateral dolly past the piers, a rising stair and the dome.
            (Roma, 0 | 1) => [-0.032 * u, -0.038 * arc],
            (Roma, 2 | 3) => [0.021 * side * u, -0.052 * u],
            (Roma, _) => [0.029 * side * arc, -0.033 * u],
            _ => return origin,
        };
        let amount = amount * ((duration as f32 - 0.94) / 1.7).clamp(0., 1.);
        let margin = [(span[0] + 0.047).min(0.5), (span[1] + 0.043).min(0.5)];
        // Shorten the entire excursion near an edge. Hard-clamping each
        // frame would cause an abrupt stop on a narrow player.
        let mut out = origin;
        for (i, d) in [dx, dy].into_iter().enumerate() {
            let room = if d < 0. {
                origin[i] - margin[i]
            } else {
                1. - margin[i] - origin[i]
            };
            out[i] += d * amount * (room / 0.084).clamp(0., 1.);
        }
        out
    }

    pub(super) fn size(self, style: LyricStyle, aspect: f32, body: f32) -> [f32; 2] {
        if let Some(width) = self.available {
            let width = if aspect < 1.22 {
                (width * 1.35).clamp(0.68, 0.85)
            } else {
                width
            };
            let height = match self.form {
                Form::Solo => 0.193,
                Form::Column => 0.389,
                Form::Rows { .. } => 0.32,
                Form::Pair { .. } => 0.224,
                Form::Row if style == Coast => 0.151,
                Form::Row => 0.124,
            };
            // In a shallow card the translation can reserve half the height.
            // Enlarge the remaining type smoothly, keeping the scene readable.
            let gain = (218. / body.max(1.)).clamp(1., 1.92);
            let width = (width * (1. + 0.38 * (gain - 1.))).min(0.85);
            return [width, (height * gain).min(0.69)];
        }
        match self.form {
            Form::Rows { .. } => return [0.71, 0.32],
            Form::Solo => return [0.28, 0.197],
            Form::Column => return [0.145, 0.328],
            Form::Pair { .. } => return [if aspect < 1.24 { 0.76 } else { 0.405 }, 0.231],
            Form::Row => {}
        }
        // Fixed cap height per theme. Extra space belongs to the composition.
        let height = if style == Coast { 0.121 } else { 0.099 };
        let width = if aspect < 1.24 { 0.80 } else { 0.432 };
        [width, height]
    }
}

// The two films are scored by lyric, not by alternating line number. Unscored
// lyrics fall back to the camera's title area. Never use a cue from another film.
fn authored(style: LyricStyle, text: &str) -> Option<Cue> {
    use Align::{Centre, Left, Right};
    let (align, x, y, from, seconds) = match (style, text) {
        // The train crosses right to left. Its destination answers across the river.
        (Coast, "沿着最后一班电车") => (Right, 0.846, 0.239, From::Right, 0.69),
        (Coast, "去找天亮以前的海") => (Left, 0.141, 0.266, From::Left, 0.74),
        // Opposite sides of the carriage divider.
        (Coast, "玻璃倒映的城") => (Left, 0.102, 0.568, From::Above, 0.68),
        (Coast, "被一条线分开") => (Right, 0.861, 0.589, From::Right, 0.51),
        // Call and response, leaving the vanishing point empty.
        (Coast, "谁在隧道的另一端") => (Left, 0.118, 0.285, From::Left, 0.63),
        (Coast, "轻轻敲了两下") => (Right, 0.892, 0.199, From::Right, 0.43),
        (Coast, "请留一点安静") => (Centre, 0.548, 0.3, From::Hold, 0.),
        // Carry one sentence towards the sunrise, then release it into the sky.
        (Coast, "把边界") => (Left, 0.139, 0.268, From::Left, 0.64),
        (Coast, "撞成黎明") => (Left, 0.242, 0.359, From::Left, 0.36),
        (Coast, "天亮了") => (Centre, 0.512, 0.311, From::Above, 0.91),
        // The ribbon enters from the arcade and leaves through the open sky.
        (Roma, "我把名字留在风里") => (Left, 0.117, 0.623, From::Left, 0.74),
        (Roma, "你没有回头") => (Right, 0.787, 0.176, From::Right, 0.76),
        (Roma, "石阶上还留着余温") => (Left, 0.109, 0.388, From::Left, 0.82),
        (Roma, "光") => (Centre, 0.5, 0.47, From::Above, 0.81),
        (Roma, "却认得") => (Left, 0.139, 0.607, From::Left, 0.62),
        (Roma, "你的肩膀") => (Left, 0.159, 0.734, From::Hold, 0.),
        _ => return None,
    };
    Some(Cue {
        align,
        anchor: [x, y],
        from,
        seconds,
        available: None,
        form: match (style, text) {
            (Coast, "去找天亮以前的海") => Form::Pair {
                split: 2,
                indent: 0.86,
                answer: From::Above,
            },
            (Coast, "被一条线分开") => Form::Pair {
                split: 4,
                indent: 2.85,
                answer: From::Right,
            },
            (Coast, "谁在隧道的另一端") => Form::Pair {
                split: 2,
                indent: 0.66,
                answer: From::Left,
            },
            (Coast, "撞成黎明") => Form::Pair {
                split: 2,
                indent: 1.30,
                answer: From::Above,
            },
            (Coast, "天亮了") => Form::Column,
            (Roma, "我把名字留在风里") => Form::Pair {
                split: 4,
                indent: 1.25,
                answer: From::Left,
            },
            (Roma, "石阶上还留着余温") => Form::Pair {
                split: 3,
                indent: -1.20,
                answer: From::Right,
            },
            (Roma, "光") => Form::Solo,
            _ => Form::Row,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn travelling_line_is_seekable_bounded_and_respects_authored_cues() {
        let original = authored(Coast, "去找天亮以前的海").unwrap();
        let generated = Cue {
            available: Some(0.5),
            ..original
        };
        let travel = |cue: Cue, style, at: f64, amount| {
            cue.travelling(style, 0, [0.15, 0.07], at, 4., amount)
        };
        let held = original.position([0.15, 0.07], 2., 4.);
        assert_eq!(travel(original, Coast, 2., 1.), held);
        assert_eq!(travel(generated, Coast, 2., 0.), held);
        assert_ne!(
            travel(generated, Coast, 2., 1.),
            travel(generated, Roma, 2., 1.)
        );
        for i in 0..170 {
            let t = i as f64 * 0.03;
            let [x, y] = generated.travelling(Roma, 2, [0.436, 0.42], t, 4., 1.);
            // Compute margins at the same precision as the projected
            // half extents (0.436f32 + 0.047 and 0.483 differ by one ULP).
            let (mx, my) = (0.436_f32 + 0.047, 0.42_f32 + 0.043);
            assert!((mx..=1. - mx).contains(&x), "{t} -> {x}");
            assert!((my..=1. - my).contains(&y), "{t} -> {y}");
        }
    }

    #[test]
    fn direction_depends_on_the_line_and_theme_and_survives_seeking() {
        let point = |s, t, when| authored(s, t).unwrap().position([0.15, 0.05], when, 3.);
        for (s, t, axis, sign) in [
            (Coast, "沿着最后一班电车", 0, 1.),
            (Coast, "去找天亮以前的海", 0, -1.),
            (Coast, "玻璃倒映的城", 1, -1.),
            (Roma, "光", 1, -1.),
        ] {
            let a = point(s, t, 0.03);
            let b = point(s, t, 0.22);
            let c = point(s, t, 1.);
            assert!((a[axis] - b[axis]) * sign > 0. && (b[axis] - c[axis]) * sign > 0.);
            assert_eq!(c, point(s, t, 2.7));
            assert_eq!(b, point(s, t, 0.22));
        }
        assert_eq!(
            point(Coast, "请留一点安静", 0.),
            point(Coast, "请留一点安静", 2.)
        );
        assert!(authored(Coast, "光").is_none());
        assert!(authored(Roma, "未编排的句子").is_none());
    }

    #[test]
    fn phrase_exchange_preserves_every_timed_unit_and_avoids_overlapping_rows() {
        for (style, text, opening) in [
            (Coast, "被一条线分开", "被一条线"),
            (Coast, "撞成黎明", "撞成"),
            (Roma, "石阶上还留着余温", "石阶上"),
            (Roma, "我把名字留在风里", "我把名字"),
        ] {
            let cue = authored(style, text).unwrap();
            let line = LoadedLine {
                text: text.into(),
                start: 1.,
                end: 5.,
                ..Default::default()
            };
            let phrases = cue.phrases(&line);
            assert_eq!(phrases.len(), 2);
            assert_eq!(&text[phrases[0].bytes.clone()], opening);
            assert_eq!(phrases[0].bytes.end, phrases[1].bytes.start);
            assert_eq!(phrases[1].bytes.end, text.len());
            let times: Vec<_> = phrases.iter().flat_map(|p| p.glyphs.clone()).collect();
            assert_eq!(times, timing::timeline(&line, &graphemes(text)));
            let rect = Rect {
                x: 0.,
                y: 0.,
                w: 350.,
                h: 125.,
            };
            let p = cue.pair(rect, &[3.2, 5.7]).unwrap();
            assert!(p[0].area.y + p[0].area.h < p[1].area.y);
            assert!(
                p.iter()
                    .all(|v| v.area.x >= 0. && v.area.x + v.area.w <= rect.w + 0.01)
            );
            assert_eq!(cue.arrival(Some(-0.2)).recede, 0.);
            assert_eq!(cue.arrival(Some(0.36)).recede, 1.);
        }
        assert!(authored(Coast, "天亮了").unwrap().vertical());
    }

    #[test]
    fn full_line_stays_in_frame_and_short_lines_settle_early() {
        for t in ["沿着最后一班电车", "去找天亮以前的海", "天亮了"] {
            let cue = authored(Coast, t).unwrap();
            for i in 0..80 {
                let [x, y] = cue.position([0.4, 0.1], i as f64 * 0.01, 0.4);
                assert!((0.44..=0.56).contains(&x) && (0.14..=0.86).contains(&y));
            }
            assert_eq!(
                cue.position([0.11, 0.05], 0.16, 0.4),
                cue.position([0.11, 0.05], 0.4, 0.4)
            );
        }
    }
}

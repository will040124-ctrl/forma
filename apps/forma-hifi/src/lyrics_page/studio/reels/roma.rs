//! One journey from the shade to the oculus. A return moves the light
//! further into the building. No looping camera or accumulated audio state.
use super::{LoadedLine, Page, Take, mad, smooth};
use crate::music_map::{Motion, MusicMap, SyncMap};

// Scene identifiers shared with the procedural portico shader.
pub(super) const ARCADE: u8 = 0;
pub(super) const STAIRS: u8 = 1;
pub(super) const SUN: u8 = 2;
pub(super) const DOME: u8 = 3;
const MARBLE: u8 = 4;
pub(super) const HILLS: u8 = 5;
const PIER: u8 = 6;
const RELIEF: u8 = 7;
pub(super) const SHORT: f64 = 16.55;

pub(super) struct Journey {
    stops: [(f64, u8); 8],
    count: usize,
    duration: f64,
    offset: f64,
}

impl Journey {
    pub(super) fn compile(lines: &[LoadedLine], end: f64, sync: Option<&SyncMap>) -> Self {
        let sections = mad::sections(lines);
        let offset = sync.map_or(0., |s| s.offset);
        let duration = sync.map_or(end, |s| s.map.duration().max(end + offset));
        let returns = sections
            .iter()
            .filter(|s| s.part == mad::Part::Chorus)
            .map(|s| (s.at + offset) / duration)
            .collect::<Vec<_>>();
        // With two refrains the first opens onto the steps, leaving the
        // second to complete the journey. Keep room for the intervening shots.
        let mut hills = 0.25;
        let mut stairs = 0.51;
        let mut dome = 0.83;
        if returns.len() >= 3 {
            hills = returns[0].clamp(0.16, 0.34);
            stairs = returns[returns.len() / 2].clamp(0.42, 0.64);
        } else if let Some(&at) = returns.first() {
            if returns.len() == 2 || at < 0.69 {
                stairs = at.clamp(0.36, 0.64);
                hills = 0.5 * stairs;
            }
        }
        if let Some(&at) = returns.last()
            && (returns.len() >= 2 || at >= 0.69)
        {
            dome = at.clamp((stairs + 0.18).max(0.71), 0.92);
        }
        let mut journey = Self::route(duration, offset, hills, stairs, dome);
        // Anchor the secondary details to breaths, a bridge or a pre-chorus.
        // The limited window also guarantees a minimum hold for a rapid duet.
        for i in 1..journey.count {
            let (target, kind) = journey.stops[i];
            let prev = journey.stops[i - 1].0;
            let next = journey.stops[..journey.count]
                .get(i + 1)
                .map_or(duration, |s| s.0);
            let radius = ((target - prev).min(next - target) * 0.35).min(5.5);
            let cost = |at: f64| (at + offset - target).abs();
            let near = |at: f64| cost(at) <= radius;
            let section = sections
                .iter()
                .filter(|s| {
                    near(s.at)
                        && match kind {
                            HILLS | STAIRS | DOME => s.part == mad::Part::Chorus,
                            RELIEF => matches!(s.part, mad::Part::Bridge | mad::Part::Rest),
                            SUN => s.part == mad::Part::Lift,
                            _ => s.part != mad::Part::Chorus,
                        }
                })
                .min_by(|a, b| cost(a.at).total_cmp(&cost(b.at)));
            let at = section
                .map(|s| s.at)
                .or_else(|| {
                    let j = lines.partition_point(|l| l.start + offset < target);
                    [j.checked_sub(1), Some(j)]
                        .into_iter()
                        .flatten()
                        .filter_map(|idx| lines.get(idx).map(|l| l.start))
                        .filter(|&at| near(at))
                        .min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
                })
                .unwrap_or(target - offset);
            let snapped = sync.map_or(at, |s| s.cut(at)) + offset;
            if snapped - prev >= 1.5 && next - snapped >= 1.5 {
                journey.stops[i].0 = snapped;
            }
        }
        journey
    }

    fn route(duration: f64, offset: f64, hills: f64, stairs: f64, dome: f64) -> Self {
        let span = dome - stairs;
        let mut stops = [
            (0., ARCADE),
            (hills * 0.48, MARBLE),
            (hills, HILLS),
            ((hills + stairs) * 0.5, PIER),
            (stairs, STAIRS),
            (stairs + span * 0.36, RELIEF),
            (stairs + span * 0.66, SUN),
            (dome, DOME),
        ];
        let mut count = 0;
        for (fraction, kind) in stops {
            if duration < 48. && matches!(kind, MARBLE | PIER | RELIEF) {
                continue;
            }
            stops[count] = (fraction * duration, kind);
            count += 1;
        }
        Self {
            stops,
            count,
            duration,
            offset,
        }
    }

    fn at(&self, now: f64) -> usize {
        self.stops[..self.count]
            .partition_point(|s| s.0 <= now)
            .saturating_sub(1)
    }

    pub(super) fn kind(&self, time: f64) -> u8 {
        self.stops[self.at(time + self.offset)].1
    }

    pub(super) fn cue(&self, time: f64, rhythm: Option<Motion>, reduced: bool) -> Take {
        let now = if reduced {
            0.
        } else {
            (time + self.offset).clamp(0., self.duration)
        };
        let i = self.at(now);
        let (at, kind) = self.stops[i];
        let (end, destination) = self.stops[..self.count]
            .get(i + 1)
            .copied()
            .unwrap_or((self.duration, kind));
        let span = (end - at).max(0.001);
        // Pre-roll ends exactly on the new shot's first frame, including
        // when the player seeks into the middle of the moving shadow.
        let shutter = if kind == destination {
            0.
        } else {
            smooth(
                end - (span * 0.28).min(if destination == DOME { 2.2 } else { 1.35 }),
                end,
                now,
            )
        };
        Take {
            clock: now as f32,
            song_phase: (now / self.duration) as f32,
            time: (now - at) as f32,
            phase: ((now - at) / span).clamp(0., 1.) as f32,
            kind,
            shutter,
            destination,
            long_form: true,
            mapped: rhythm.is_some() && !reduced,
            rhythm: if reduced {
                Motion::default()
            } else {
                rhythm.unwrap_or_default()
            },
            ..Default::default()
        }
    }

    // Without a lyric score this stays stack-only. Let phrase starts take
    // the place of syllables, with the same smooth fallback for ambient music.
    pub(super) fn instrumental(
        time: f64,
        duration: f64,
        music: Option<&MusicMap>,
        reduced: bool,
    ) -> Take {
        let mut journey = Self::route(duration, 0., 0.25, 0.51, 0.83);
        if let Some(map) = music {
            for i in 1..journey.count {
                let at = journey.stops[i].0;
                let (_, before, after) = map.phrases_at(at);
                let beat = after
                    .filter(|p| p.at - at < at - before.at)
                    .unwrap_or(before);
                let next = journey.stops[..journey.count]
                    .get(i + 1)
                    .map_or(duration, |s| s.0);
                let radius = 0.3 * (next - at).min(at - journey.stops[i - 1].0);
                if (beat.at - at).abs() < radius.min(4.) {
                    journey.stops[i].0 = beat.at;
                }
            }
        }
        journey.cue(time, music.map(|m| m.sample(time)), reduced)
    }
}

pub(super) fn composition(kind: u8, tiny: bool) -> [f32; 4] {
    match kind {
        ARCADE => [0.232, 0.469, 0.344, 0.50],
        MARBLE => [0.262, 0.381, 0.39, 0.42],
        HILLS => [0.685, 0.312, 0.46, 0.35],
        PIER => [0.231, 0.58, 0.34, 0.52],
        STAIRS => [0.712, 0.403, 0.394, 0.517],
        RELIEF => [0.284, 0.346, 0.412, 0.45],
        SUN => [0.5, 0.475, if tiny { 0.23 } else { 0.412 }, 0.39],
        _ => [0.5, 0.475, if tiny { 0.184 } else { 0.404 }, 0.33],
    }
}

// Follow the shaped glyphs, including their actual baseline angle, through
// the exact same transform used for painting and click-to-seek.
pub(super) fn glint(page: &Page, time: f64, frame: &super::Frame, w: f32, h: f32) -> [f32; 2] {
    let mut last: Option<(f64, [f32; 2])> = None;
    for p in &page.pieces {
        let [x, y] = p.place.area.center();
        let (s, c) = p.place.angle.sin_cos();
        for g in p.letters() {
            let [u, v] = frame.point(x + g.x * c, y + g.x * s);
            let target = [u / w, v / h];
            if time < g.start {
                let Some((at, [a, b])) = last else {
                    return target;
                };
                let f = smooth((g.start - 0.21).max(at), g.start, time);
                return [a + (target[0] - a) * f, b + (target[1] - b) * f];
            }
            last = Some((g.start, target));
        }
    }
    last.map_or([0.5; 2], |(_, pos)| pos)
}

#[cfg(test)]
mod tests {
    use super::super::{LyricStyle::Roma, Rect, Sequence, layout};
    use super::*;
    use crate::lyrics_page::LyricFont;

    fn stanza(i: usize) -> LoadedLine {
        LoadedLine {
            start: (i * 4) as f64,
            end: (i * 4 + 4) as f64,
            text: format!("第{i}行").into(),
            ..Default::default()
        }
    }

    #[test]
    fn roma_short_preserves_the_six_authored_cuts() {
        let short = Sequence::compile(&(0..4).map(stanza).collect::<Vec<_>>(), Roma, 7);
        assert!(short.journey.is_none());
        for (i, t) in [0., 4., 6., 8., 9.47, 12.12].into_iter().enumerate() {
            let frame = short.cue(Roma, 7, t + 0.01, false);
            assert_eq!(frame.kind, i as u8);
            assert!(!frame.long_form && !frame.flip);
        }
    }

    #[test]
    fn roma_refrains_reach_three_different_landmarks_then_hold_the_oculus() {
        let mut lines = (0..48).map(stanza).collect::<Vec<_>>();
        for i in [12, 26, 38] {
            lines[i].text = "风从哪里来".into();
            lines[i + 1].text = "光认得你".into();
        }
        for tagged in [false, true] {
            if tagged {
                for i in [12, 26, 38] {
                    for j in i..i + 2 {
                        lines[j] = stanza(j);
                        lines[j].song_part = Some("Chorus".into());
                    }
                }
            }
            let seq = Sequence::compile(&lines, Roma, 7);
            let frame = |time| seq.cue(Roma, 7, time, false);
            let first = frame(49.);
            for (at, kind) in [(48., HILLS), (104., STAIRS), (152., DOME)] {
                let before = frame(at - 0.001);
                assert!(before.shutter > 0.999);
                assert_eq!(before.destination, kind);
                assert_eq!(seq.plate(at), Some(kind));
                assert_eq!(frame(at).kind, kind);
                assert_eq!(frame(at).phase, 0.);
            }
            assert_eq!(frame(300.).kind, DOME);
            assert_eq!(frame(300.).phase, 1.);
            assert_eq!(first, frame(49.));
            assert_eq!(seq.cue(Roma, 7, 0., true), seq.cue(Roma, 7, 180., true));
        }
    }

    #[test]
    fn roma_pulses_follow_the_recording_without_shifting_the_lyrics() {
        let mut sync = crate::music_map::tests::pulses(40);
        sync.offset = 0.35;
        let lines = (0..5).map(stanza).collect::<Vec<_>>();
        let seq = Sequence::with_music(&lines, Roma, 7, Some(&sync));
        let at = |t| seq.cue(Roma, 7, t, false);
        let hit = at(3.751);
        assert!(hit.mapped && hit.rhythm.accent > 0.8);
        assert_eq!(at(12.65).rhythm.quiet, 1.);
        assert!((at(11.65).song_phase - 0.5).abs() < 0.0001);
        assert_eq!(at(3.751), hit);
        assert_eq!(lines[1].start, 4.);
        assert_eq!(seq.cue(Roma, 7, 3.751, true).rhythm, Motion::default());
        let solo = |t| Take::instrumental(Roma, 7, t, false, 24., Some(&sync.map));
        assert_eq!(solo(13.).rhythm.quiet, 1.);
        assert_eq!(solo(26.).kind, DOME);
        assert_eq!(solo(0.).kind, ARCADE);
    }

    #[test]
    fn roma_automatic_faces_and_stepped_baselines_respect_manual_fonts() {
        assert_eq!(
            Sequence::roma_face(Some(HILLS), LyricFont::Auto),
            LyricFont::Kai
        );
        assert_eq!(
            Sequence::roma_face(Some(DOME), LyricFont::Auto),
            LyricFont::Song
        );
        for font in LyricFont::ALL.into_iter().skip(1) {
            for plate in [ARCADE, HILLS, STAIRS, DOME] {
                assert_eq!(Sequence::roma_face(Some(plate), font), font);
            }
        }
        let zone = Rect {
            x: 0.,
            y: 0.,
            w: 460.,
            h: 180.,
        };
        let steps = layout(Roma, zone, &[3., 4.], 1, 0, Some(STAIRS));
        assert!(steps[0].angle > 0. && steps[0].area.x > steps[1].area.x);
        let arch = layout(Roma, zone, &[3., 4.], 1, 0, Some(DOME));
        assert_eq!(arch[0].area.y, arch[1].area.y);
        assert_eq!(arch[0].angle, 0.);
        assert!(arch[1].area.x + arch[1].area.w <= zone.w);
    }
}

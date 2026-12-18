//! Compile the song edit once. Song time and the two independent, authored
//! clocks meet only in project(), shared with the wordless player.
use super::{
    LoadedLine, LyricStyle, Transport, cinema,
    mad::{self, Part},
    vocal,
};
use crate::music_map::{MusicMap, SyncMap};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shot {
    id: usize,
    at: f64,
    end: f64,
}

pub(super) struct CutList {
    style: LyricStyle,
    offset: f64,
    shots: Vec<Shot>,
}

fn finale(style: LyricStyle) -> usize {
    if style == LyricStyle::Roma { 4 } else { 5 }
}

fn clock(t: f64) -> f64 {
    if t.is_finite() { t.max(0.) } else { 0. }
}

// A map is quantised to 10 ms. Prefer the decoder's exact end, including
// trailing silence. A missing transport can still use the map's own span.
pub(super) fn audio_duration(seconds: f64, music: Option<&MusicMap>) -> f64 {
    let duration = clock(seconds);
    if duration > 0. {
        duration
    } else {
        music.map_or(0., MusicMap::duration)
    }
}

// Avoid consecutive wipes in a dense duet. A finale can also appear earlier
// as a refrain even though the original has no outgoing handle there.
fn overlap(style: LyricStyle, a: Shot, b: Shot) -> f64 {
    let width = cinema::handle(style, a.id) as f64;
    let width = if width > 0. { width } else { 0.85 };
    width.min(0.32 * (a.end - a.at).min(b.end - b.at))
}

fn project(
    style: LyricStyle,
    t: f64,
    prev: Option<Shot>,
    a: Shot,
    next: Option<Shot>,
) -> cinema::Sample {
    let head = prev.map_or(0., |p| overlap(style, p, a));
    let tail = next.map_or(0., |n| overlap(style, a, n));
    let read = |s: Shot, lead: f64| {
        let (start, end, title, ink) = cinema::clip(style, s.id);
        let phase = ((t - s.at + lead) / (s.end - s.at + lead)).clamp(0., 1.) as f32;
        (phase, start + phase * (end - start), title, ink)
    };
    let (phase, now, title, dark_ink) = read(a, head);
    // At the cut the incoming phase is already non-zero. Both branches use
    // exactly the same denominator, even if the next shot is a reprise.
    let (id, incoming, then, join) = if let Some(b) = next {
        let (p, local, _, _) = read(b, tail);
        (
            b.id,
            p,
            local,
            ((t - a.end + tail) / tail).clamp(0., 1.) as f32,
        )
    } else {
        (a.id, phase, now, 0.)
    };
    cinema::Sample {
        shots: [a.id as f32, phase, id as f32, incoming],
        lens: [join, now, 0., then],
        title,
        dark_ink,
    }
}

fn poster(style: LyricStyle) -> cinema::Sample {
    let (_, _, title, dark_ink) = cinema::clip(style, 0);
    cinema::Sample {
        shots: [0.; 4],
        lens: [0., 0., 1., 0.],
        title,
        dark_ink,
    }
}

fn image(style: LyricStyle, text: &str) -> Option<usize> {
    let text = text.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| text.contains(k));
    if style == LyricStyle::Roma {
        if has(&["穹", "仰望", "天空", "祈", "dome", "heaven", "sky"]) {
            return Some(4);
        }
        if has(&["光", "日落", "太阳", "sun", "light"]) {
            return Some(3);
        }
        if has(&["阶", "脚步", "石", "step", "stone"]) {
            return Some(2);
        }
        if has(&["风", "红", "丝", "海", "wind", "ribbon", "sea"]) {
            return Some(1);
        }
        if has(&["廊", "门", "城", "city", "door"]) {
            return Some(0);
        }
    } else {
        if has(&["海", "朝阳", "黎明", "浪", "sunrise", "ocean", "shore"]) {
            return Some(4);
        }
        if has(&["票", "手", "信纸", "ticket", "hand"]) {
            return Some(3);
        }
        if has(&["隧道", "黑暗", "夜", "tunnel", "dark", "night"]) {
            return Some(2);
        }
        if has(&["车", "窗", "列車", "train", "window"]) {
            return Some(1);
        }
        if has(&["桥", "河", "街", "城市", "bridge", "river", "city"]) {
            return Some(0);
        }
    }
    None
}

const HOLD: f64 = 3.;

// Rank starts near a musical phrase boundary. The stronger weight for a
// refrain also keeps a late verse cut from swallowing its first syllable.
#[derive(Clone, Copy)]
struct Cue {
    at: f64,
    weight: f64,
}

impl CutList {
    #[cfg(test)]
    pub(super) fn compile(
        lines: &[LoadedLine],
        style: LyricStyle,
        seed: u64,
        music: Option<&SyncMap>,
    ) -> Self {
        Self::with_transport(lines, style, seed, music, Transport::default())
    }

    pub(super) fn with_transport(
        lines: &[LoadedLine],
        style: LyricStyle,
        seed: u64,
        music: Option<&SyncMap>,
        transport: Transport,
    ) -> Self {
        let offset = music.map_or(transport.offset, |m| m.offset);
        let duration = audio_duration(transport.duration, music.map(|m| m.map.as_ref()));
        let duration = if duration > 0. {
            duration
        } else {
            // Only a bare lyric document needs an inferred ending. A stray
            // tag beyond the recording must never postpone the final shot.
            lines.iter().map(|l| clock(l.start.max(l.end) + offset)).fold(0.1, f64::max)
        };
        let snap = |at: f64| clock(music.map_or(at, |m| m.cut(at)) + offset);
        let mut sections = mad::sections(lines);
        let mut cues = Vec::with_capacity(lines.len() + sections.len());
        let mut returns = Vec::new();
        for s in &mut sections {
            s.at = snap(s.at);
            if s.part == Part::Chorus {
                returns.push(s.at);
            }
            let weight = match s.part {
                Part::Chorus => 12.,
                Part::Lift | Part::Outro => 8.,
                Part::Rest | Part::Bridge => 6.,
                Part::Verse => 4.,
            };
            cues.push(Cue { at: s.at, weight });
        }
        for line in lines.iter().filter(|l| vocal(l)) {
            let at = snap(line.start);
            let accent = music.map_or(0., |m| m.map.sample(at).accent);
            cues.push(Cue {
                at,
                weight: 1. + f64::from(accent),
            });
        }
        cues.sort_unstable_by(|a, b| a.at.total_cmp(&b.at));
        let part = |t| {
            let i = sections.partition_point(|s| s.at <= t);
            if i == 0 {
                Part::Rest
            } else {
                sections[i - 1].part
            }
        };
        let mut shots = Vec::new();
        let mut at = 0.;
        while at < duration {
            let kind = part(at);
            let base = match kind {
                Part::Rest | Part::Outro => 9.,
                Part::Bridge | Part::Verse => 7.,
                Part::Chorus | Part::Lift => 5.6,
            };
            let pace = music
                .and_then(|m| m.hold(at - offset))
                .map_or(base, |beat| 0.25 * base + 0.75 * beat);
            let target = at + pace;
            let first = cues.partition_point(|c| c.at < at + HOLD);
            let cost = |c: &Cue| (c.at - target).abs() - c.weight;
            let candidate = cues[first..]
                .iter()
                .take_while(|c| c.at <= (target + 2.5).min(duration - HOLD))
                .min_by(|a, b| cost(a).total_cmp(&cost(b)))
                .filter(|c| c.weight > 2. || c.at >= target - 2.);
            let end = if let Some(c) = candidate {
                c.at
            } else if duration - target < HOLD {
                duration
            } else {
                // Long intros, interludes or sustained vowels with no onset.
                let beat = if target < offset {
                    target
                } else {
                    snap(target - offset)
                };
                beat.clamp(at + HOLD, duration - HOLD)
            };
            // A verse onset can fall just inside the search window while the
            // following hook is just outside it. Hold the verse to the hook.
            let upcoming = returns.partition_point(|&t| t < end);
            let end = returns
                .get(upcoming)
                .copied()
                .filter(|&t| t - end < HOLD && t <= duration - HOLD)
                .unwrap_or(end);
            // Guard against corrupt, arbitrarily distant timestamps.
            let end = if shots.len() >= 8192 || end <= at {
                duration
            } else {
                end
            };
            shots.push(Shot { id: 0, at, end });
            at = end;
        }

        // Protect a different landmark on each return, and preserve the
        // authored final match (sun on marble to oculus, bridge to open sea).
        let last = shots.len() - 1;
        let finish = finale(style);
        let landmark = |i: usize, t: f64| {
            if i == 0 {
                return Some(0);
            }
            if i == last {
                return Some(finish);
            }
            if i + 1 == last {
                return Some(finish - 1);
            }
            let r = returns.binary_search_by(|v| v.total_cmp(&t)).ok()?;
            if r + 1 == returns.len() && t >= 0.58 * duration {
                Some(4)
            } else {
                Some(if style == LyricStyle::Roma { 1 } else { 2 } + r % 2)
            }
        };
        for i in 1..=last {
            let Shot { at, end, .. } = shots[i];
            let prior = shots[i - 1].id;
            let before = i.checked_sub(2).map(|j| shots[j].id);
            let following = shots.get(i + 1).and_then(|s| landmark(i + 1, s.at));
            let first = lines.partition_point(|l| l.start + offset < at);
            let word = lines[first..]
                .iter()
                .take_while(|l| l.start + offset < end)
                .filter(|l| vocal(l))
                .find_map(|l| {
                    image(style, &l.text)
                        .or_else(|| l.translation.as_deref().and_then(|s| image(style, s)))
                });
            let motion = music.map(|m| m.map.sample(at));
            let mood = match part(at) {
                Part::Rest | Part::Bridge => {
                    if style == LyricStyle::Roma {
                        2
                    } else {
                        0
                    }
                }
                Part::Lift => 3,
                Part::Chorus | Part::Outro => 4,
                Part::Verse if motion.is_some_and(|m| m.quiet > 0.6) => 0,
                Part::Verse if motion.is_some_and(|m| m.energy > 0.7) => 2,
                Part::Verse => 1,
            };
            // Distribute incidental views using the recording, not a mutable
            // random stream. Predicting adjacent anchors prevents a repeated
            // view from snapping back to the beginning of its animation.
            let key = seed
                .wrapping_mul(0x9e3779b97f4a7c15)
                .rotate_left((i * 13) as u32);
            let pick = landmark(i, at)
                .filter(|&id| id != prior && Some(id) != following)
                .or_else(|| word.filter(|&id| id != prior && Some(id) != following))
                .unwrap_or_else(|| {
                    // Keep the open sea out of the incidental views until
                    // the first chorus. A direct lyric cue can reveal it.
                    let reveal = returns.first().copied().unwrap_or(duration * 0.55);
                    let pool = if at < reveal { 4 } else { finish };
                    (0..pool)
                        .filter(|&id| id != prior && Some(id) != following)
                        .max_by_key(|&id| {
                            let jitter = ((key >> (id * 8)) & 255) as i32;
                            jitter + 120 * i32::from(id == mood)
                                - 320 * i32::from(Some(id) == before)
                        })
                        .unwrap()
                });
            shots[i].id = pick;
        }
        Self {
            style,
            offset,
            shots,
        }
    }

    pub(super) fn progress(&self, time: f64) -> f32 {
        (clock(time + self.offset) / self.shots.last().unwrap().end).min(1.) as f32
    }

    pub(super) fn at(&self, time: f64, reduced: bool) -> cinema::Sample {
        if reduced {
            return poster(self.style);
        }
        let t = clock(time + self.offset);
        let i = self.shots.partition_point(|s| s.at <= t).saturating_sub(1);
        let prev = i.checked_sub(1).map(|j| self.shots[j]);
        project(
            self.style,
            t,
            prev,
            self.shots[i],
            self.shots.get(i + 1).copied(),
        )
    }
}

// Decoder phrases are already indexed. Fetch only the current interval and
// its two neighbours; no per-frame allocation or scan of the audio bins.
pub(super) fn instrumental(
    style: LyricStyle,
    time: f64,
    duration: f64,
    music: Option<&MusicMap>,
    reduced: bool,
) -> cinema::Sample {
    if reduced {
        return poster(style);
    }
    let finish = finale(style);
    let duration = audio_duration(duration, music);
    let t = if duration > 0. { clock(time).min(duration) } else { clock(time) };
    let period = if style == LyricStyle::Roma { 6. } else { 7. };
    // One uninterrupted drone still gets a beginning and an ending.
    // A partial analysis cannot place the finale of a longer recording.
    let map = music.filter(|m| {
        (m.duration() - duration).abs() <= 0.05 && m.phrases_at(0.).2.is_some()
    });
    let count = if duration > 0. {
        (duration / period).round().max(1.)
    } else {
        f64::INFINITY
    };
    let width = if duration > 0. {
        duration / count
    } else {
        period
    };
    let last = map.map_or((count - 1.) as usize, |m| m.phrases_at(duration).0);
    let shot = |time: f64| {
        let (i, at, end, bright) = if let Some(m) = map {
            let (i, p, next) = m.phrases_at(time);
            (
                i,
                p.at,
                next.map_or(duration, |p| p.at),
                p.pulsed && p.energy >= 125,
            )
        } else {
            let i = ((time / width).floor() as usize).min(last);
            (i, i as f64 * width, (i as f64 + 1.) * width, i % 4 < 2)
        };
        let id = if i == 0 {
            0
        } else if i == last {
            finish
        } else if i + 1 == last {
            finish - 1
        } else if i % 2 == 0 {
            if bright { 2 } else { 0 }
        } else if bright && !(finish == 4 && i + 2 == last) {
            3
        } else {
            1
        };
        Shot { id, at, end }
    };
    let a = shot(t);
    let prev = (a.at > 0.).then(|| shot(a.at - 1e-6));
    let next = (duration == 0. || a.end + 1e-6 < duration).then(|| shot(a.end + 1e-6));
    project(style, t, prev, a, next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music_map::tests::pulses;
    use LyricStyle::{Coast, Roma};

    fn lyrics(n: usize, spacing: f64) -> Vec<LoadedLine> {
        (0..n)
            .map(|i| LoadedLine {
                start: i as f64 * spacing,
                end: (i + 1) as f64 * spacing,
                text: format!("第{i}句").into(),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn labelled_and_inferred_refrains_reveal_new_views_before_the_coda() {
        for labelled in [false, true] {
            let mut lines = lyrics(36, 4.);
            for i in [4, 14, 26] {
                if labelled {
                    lines[i].song_part = Some("Chorus".into());
                    lines[i + 1].song_part = Some("副歌".into());
                } else {
                    lines[i].text = "你曾经来过".into();
                    lines[i + 1].text = "我还记得".into();
                }
            }
            for (style, ids) in [(Roma, [1., 2., 4.]), (Coast, [2., 3., 4.])] {
                let edit = CutList::compile(&lines, style, 123, None);
                assert_eq!([16., 56., 104.].map(|t| edit.at(t, false).shots[0]), ids);
                assert_eq!(edit.shots[0].id, 0);
                let n = edit.shots.len();
                assert_eq!(edit.shots[n - 2].id, finale(style) - 1);
                assert_eq!(edit.shots[n - 1].id, finale(style));
                assert_eq!(edit.at(144., false).shots[1], 1.);
            }
        }
    }

    #[test]
    fn seek_on_a_cut_continues_both_the_incoming_clock_and_phase() {
        for style in [Coast, Roma] {
            let edit = CutList::compile(&lyrics(34, 3.2), style, 57, None);
            for pair in edit.shots.windows(2) {
                let a = pair[0];
                let b = pair[1];
                assert_ne!(a.id, b.id);
                let t = a.end - 0.5 * overlap(style, a, b);
                let middle = edit.at(t, false);
                assert!((middle.lens[0] - 0.5).abs() < 0.00001);
                let (start, _, title, ink) = cinema::clip(style, b.id);
                let before = edit.at(b.at - 1e-7, false);
                let after = edit.at(b.at, false);
                assert_eq!(before.shots[2], after.shots[0]);
                assert!((before.shots[3] - after.shots[1]).abs() < 1e-5);
                assert!((before.lens[3] - after.lens[1]).abs() < 1e-5);
                assert!(middle.lens[3] > start && middle.lens[3] < after.lens[1]);
                assert!(middle.lens[1] < before.lens[1]);
                assert_eq!(after.title, title);
                assert_eq!(after.dark_ink, ink);
                assert_eq!(middle, edit.at(t, false));
            }
        }
    }

    #[test]
    fn a_verse_just_before_a_hook_does_not_steal_its_cut() {
        let mut lines = lyrics(18, 4.);
        lines[2].end = 10.4;
        lines[3].start = 10.4;
        lines[3].is_chorus = true;
        let edit = CutList::compile(&lines, Roma, 22, None);
        assert_eq!(edit.shots[0].end, 10.4);
        assert_eq!(edit.shots[1].id, 1);
    }

    #[test]
    fn word_images_and_song_seed_choose_incidental_views() {
        let mut lines = lyrics(24, 4.);
        for (style, word, id) in [
            (Roma, "石阶", 2.),
            (Roma, "丝带", 1.),
            (Coast, "Ticket", 3.),
            (Coast, "隧道", 2.),
        ] {
            lines[2].text = word.into();
            let edit = CutList::compile(&lines, style, 33, None);
            assert_eq!(edit.at(8., false).shots[0], id);
        }
        lines[2].text = "風が吹く".into();
        lines[2].translation = Some("风吹过石阶".into());
        let translated = CutList::compile(&lines, Roma, 4, None);
        assert_eq!(translated.at(8., false).shots[0], 2.);
        let build = |seed| CutList::compile(&lines, Coast, seed, None).shots;
        assert_eq!(build(3), build(3));
        assert_ne!(build(3), build(7));
    }

    #[test]
    fn breaths_are_anchors_and_fast_lyrics_do_not_flicker() {
        let mut lines = lyrics(192, 0.25);
        lines.drain(25..60);
        let edit = CutList::compile(&lines, Roma, 5, None);
        assert!(edit.shots.iter().any(|s| s.at == 6.25));
        assert!(edit.shots.iter().any(|s| s.at == 15.));
        assert!(edit.shots.iter().all(|s| s.end - s.at >= HOLD));
        assert!(
            edit.shots
                .windows(2)
                .all(|p| p[0].end == p[1].at && p[0].id != p[1].id)
        );
    }

    #[test]
    fn beat_spacing_and_offset_affect_the_edit_exactly_once() {
        let mut fast = pulses(40);
        let slow = pulses(67);
        let lines = lyrics(48, 0.5);
        let first = |m| CutList::compile(&lines, Coast, 9, Some(m)).shots[0].end;
        assert!(first(&fast) < first(&slow));
        fast.offset = 0.1;
        let mut lines = lyrics(5, 4.13);
        lines[1].is_chorus = true;
        let edit = CutList::compile(&lines, Roma, 4, Some(&fast));
        assert!((edit.shots[0].end - 4.1).abs() < 1e-6);
        assert_eq!(edit.at(3.999, false).shots[0], 0.);
        assert_eq!(edit.at(4.001, false).shots[0], 1.);
        assert_eq!(edit.shots.last().unwrap().end, fast.map.duration());
    }

    #[test]
    fn streams_keep_editing_through_the_outro_with_the_lyric_offset_applied_once() {
        let lines = lyrics(3, 4.);
        for style in [Coast, Roma] {
            for offset in [0.25, -0.5] {
                let transport = Transport { duration: 96., offset };
                let edit = CutList::with_transport(&lines, style, 42, None, transport);
                assert_eq!(edit.progress(48. - offset), 0.5);
                let a = edit.at(72. - offset, false);
                assert_ne!(a, edit.at(73. - offset, false));
                let end = edit.at(96. - offset, false);
                assert_eq!(end.shots[0], finale(style) as f32);
                assert_eq!(end.shots[1], 1.);
                assert_eq!(a, edit.at(72. - offset, false));
            }
        }
    }

    #[test]
    fn recording_bounds_win_over_bad_tags_and_partial_maps() {
        let sync = pulses(40);
        let mut lines = lyrics(4, 3.);
        lines[3].end = 99_999.;
        for style in [Coast, Roma] {
            let from_map = CutList::compile(&lines, style, 8, Some(&sync));
            assert_eq!(from_map.shots.last().unwrap().end, sync.map.duration());
            for duration in [17.012, 93.25] {
                let transport = Transport { duration, offset: 0. };
                for music in [None, Some(&sync)] {
                    let edit = CutList::with_transport(&lines, style, 8, music, transport);
                    assert_eq!(edit.shots.last().unwrap().end, duration);
                    assert_eq!(edit.at(duration, false).shots[1], 1.);
                    let map = music.map(|m| m.map.as_ref());
                    let end = instrumental(style, duration, duration, map, false);
                    assert_eq!(end.shots[0], finale(style) as f32);
                    assert_eq!(end.shots[1], 1.);
                    assert_ne!(instrumental(style, duration - 1., duration, map, false), end);
                }
            }
        }
    }

    #[test]
    fn instrumental_edits_follow_indexed_phrases_and_respect_their_handles() {
        let sync = pulses(40);
        let map = &*sync.map;
        let cut = map.phrases_at(0.).2.unwrap().at;
        for style in [Coast, Roma] {
            let sample = |t| instrumental(style, t, 0., Some(map), false);
            let before = sample(cut - 1e-7);
            let after = sample(cut);
            assert_eq!(before.shots[0], 0.);
            assert_ne!(before.shots[0], after.shots[0]);
            assert_eq!(before.shots[2], after.shots[0]);
            assert!((before.lens[3] - after.lens[1]).abs() < 1e-5);
            assert_eq!(sample(map.duration()).shots[0], finale(style) as f32);
            assert_eq!(before, sample(cut - 1e-7));
            let end = instrumental(style, 150., 147.2, None, false);
            assert_eq!(end.shots[0], finale(style) as f32);
            assert_eq!(end.shots[1], 1.);
        }
    }

    #[test]
    fn poster_is_invariant_and_bad_times_never_reach_the_shader() {
        for style in [Coast, Roma] {
            let edit = CutList::compile(&[], style, 7, None);
            for t in [-1., 0., 0.03, 44., f64::NAN, f64::INFINITY] {
                assert_eq!(edit.at(t, true), poster(style));
                assert_eq!(instrumental(style, t, 75., None, true), poster(style));
                for frame in [edit.at(t, false), instrumental(style, t, 0., None, false)] {
                    assert!(frame.lens.iter().chain(&frame.shots).all(|v| v.is_finite()));
                }
            }
        }
    }
}

//! Offline art-direction studies. Ordinary builds keep the shipped edit.
//! Anchors and transitions are compiled once, in track seconds, including the
//! pickup before a syllable. A seek is a binary search, never a simulation.
use super::{
    LoadedLine, Take,
    mad::{self, Part},
    smooth, vocal,
};
use crate::music_map::SyncMap;

#[derive(Debug, Clone, Copy)]
struct Cut {
    at: f64,
    scene: u8,
    flip: bool,
    join: u8,
    bias: f32,
}

/// Plate IDs refer to type treatments, independent of the background shot.
fn type_plate(scene: u8) -> u8 {
    match scene {
        0 | 2 => 0,
        3 | 12 => mad::FRACTURE,
        4 | 14 => mad::REST,
        5 | 15 => mad::DAYLIGHT,
        6 | 9 => mad::HORIZON,
        7 | 8 | 10 => 9, // standing columns of type
        13 => 2,
        _ => 1,
    }
}

pub(super) struct Story {
    shots: Vec<Cut>,
    end: f64,
}

impl Story {
    pub(super) fn edit(lines: &[LoadedLine], seed: u64, music: &SyncMap, end: f64) -> Option<Self> {
        let sections = mad::sections(lines);
        let mut beats: Vec<f64> = lines
            .iter()
            .filter(|l| vocal(l))
            .flat_map(|l| {
                l.words.iter().filter_map(|(start, end, text)| {
                    let d = (end - start) / text.chars().count().max(1) as f64;
                    (d >= 0.075 && d <= 2.).then_some(d)
                })
            })
            .collect();
        // A line-only source has no trusted syllable clock. Keep the
        // normal MAD director for material outside the study.
        if beats.len() < 8 || sections.is_empty() {
            return None;
        }
        beats.sort_unstable_by(f64::total_cmp);
        let tempo = beats[beats.len() / 2];
        let air = tempo > 0.62;
        let fast = tempo < 0.424;
        let mut shots: Vec<Cut> = Vec::new();
        let mut chorus = 0usize;
        let mut verse = 0usize;
        let mut lift = 0usize;
        for (n, l) in lines.iter().enumerate() {
            let index = sections
                .partition_point(|s| s.at <= l.start)
                .saturating_sub(1);
            let part = sections[index].part;
            let key = seed.rotate_left((n * 13) as u32);
            let snap = music.cut(l.start).max(l.start - 0.125);
            let at = if shots.is_empty() { 0. } else { snap };
            if let Some(last) = shots.last() {
                let gap = at - last.at;
                if gap < 1.10
                    || (gap < 1.95 && part == Part::Verse && music.motion(at).accent < 0.4)
                {
                    continue;
                }
            }
            // Put the strongest accents on tight shots. The score seed
            // breaks ties without rerolling the composition on every seek.
            let hit = music.motion(at);
            let bias = ((((key >> 16) & 65535) as f32 / 32767.5 - 1.) * 0.63
                + (hit.energy - 0.48) * 0.5
                + hit.accent * 0.17)
                .clamp(-1., 1.);
            let branch = usize::from(bias < -0.21);
            let scene = if air {
                match part {
                    Part::Verse => [6, 7, 8][verse % 3],
                    Part::Lift => 8,
                    Part::Chorus => [9, 6, 8][(chorus + branch * usize::from(chorus > 0)) % 3],
                    Part::Rest | Part::Bridge => 6,
                    Part::Outro => 10,
                }
            } else if fast {
                match part {
                    Part::Verse => [11, 12, 13][verse % 3],
                    Part::Lift => [13, 11][lift % 2],
                    Part::Chorus => [12, 11, 13][(chorus + branch * usize::from(chorus == 1)) % 3],
                    Part::Rest | Part::Bridge => 14,
                    Part::Outro => 15,
                }
            } else {
                match part {
                    Part::Verse => [0, 1, 2][verse % 3],
                    Part::Lift => 2,
                    Part::Chorus => [3, 1, 0][(chorus + branch * usize::from(chorus == 1)) % 3],
                    Part::Rest | Part::Bridge => 4,
                    Part::Outro => 5,
                }
            };
            match part {
                Part::Chorus => chorus += 1,
                Part::Verse => verse += 1,
                Part::Lift => lift += 1,
                _ => {}
            }
            let join = match scene {
                0 | 2 | 4 => {
                    if n > 2 && bias > 0.41 {
                        3
                    } else {
                        0
                    }
                }
                1 | 3 | 5 => 1,
                8 | 10 => 5, // retreat from the last picture into the next
                6 | 7 | 9 => 2,
                11 if n > 1 && bias < 0. => 3,
                11 | 15 => 4,
                13 => 1,
                _ => 3,
            };
            let flip = key & 0x40 != 0;
            if shots
                .last()
                .is_some_and(|p| p.scene == scene && p.flip == flip)
            {
                continue;
            }
            shots.push(Cut {
                at,
                scene,
                flip,
                join,
                bias,
            });
        }
        if shots.is_empty() {
            return None;
        }
        #[cfg(test)]
        if std::env::var_os("FORMA_PV_REEL").is_some() {
            println!(
                "Vocal median {tempo:0.3} · shots {:?}",
                shots
                    .iter()
                    .map(|c| (c.at, c.scene, c.flip))
                    .collect::<Vec<_>>()
            );
        }
        Some(Self { shots, end })
    }

    fn index(&self, t: f64) -> usize {
        self.shots.partition_point(|c| c.at <= t).saturating_sub(1)
    }
    pub(super) fn plate(&self, t: f64) -> u8 {
        type_plate(self.shots[self.index(t)].scene)
    }
    pub(super) fn sample(&self, t: f64, reduced: bool, music: Option<&SyncMap>) -> Take {
        let i = self.index(t);
        let current = self.shots[i];
        let after = self.shots.get(i + 1);
        let stop = after.map_or(self.end, |c| c.at);
        let sec = t - current.at;
        let mut take = Take {
            clock: t as f32,
            time: sec as f32,
            song_phase: (t / self.end).clamp(0., 1.) as f32,
            phase: (sec / (stop - current.at).max(0.01)).clamp(0., 1.) as f32,
            study: Some(current.scene),
            study_bias: current.bias,
            study_next: after.map_or(0., |c| {
                if c.flip {
                    -(c.scene as f32)
                } else {
                    c.scene as f32
                }
            }),
            flip: current.flip,
            kind: type_plate(current.scene),
            mapped: true,
            long_form: true,
            ..Default::default()
        };
        if reduced {
            return take;
        }
        if let Some(map) = music {
            take.rhythm = map.motion(t);
        }
        let length = |join| -> f64 {
            match join {
                5 => 1.42,
                2 => 0.67,
                1 => 0.45,
                3 => 0.245,
                4 => 0.285,
                _ => 0.39,
            }
        };
        // The incoming planet is already visible before a matched cut.
        let open = if current.join == 5 {
            0.
        } else {
            length(current.join).min((stop - current.at) * 0.41)
        };
        if i > 0 && sec < open {
            take.shutter = smooth(0., open, sec) - 1.;
            take.destination = current.join;
        } else if let Some(next) = after {
            let close = length(next.join).min((stop - current.at) * 0.49);
            take.shutter = smooth(stop - close, stop, t);
            take.destination = next.join;
        }
        take
    }
}

pub(super) fn composition(scene: u8, t: f32, letters: usize) -> [f32; 4] {
    let f = t * t * (3. - 2. * t);
    match scene {
        0 => [0.708, 0.46, 0.46, 0.73],
        1 => [0.294, 0.51, 0.45, 0.62],
        2 => [0.678, 0.388, 0.53, 0.65],
        3 => [0.5, 0.50, 0.846, 0.87],
        4 => [0.5, 0.5, if letters <= 2 { 0.236 } else { 0.428 }, 0.38],
        5 => [0.296, 0.484, 0.47, 0.55],
        6 => [0.295, 0.676 - 0.057 * f, 0.42, 0.26],
        7 => [0.751, 0.411 + 0.099 * f, 0.292, 0.65],
        8 => [0.236, 0.592 - 0.133 * f, 0.27, 0.61],
        9 => [0.50, 0.51, 0.43 + 0.16 * f, 0.47],
        10 => [0.701, 0.42 - 0.047 * f, 0.27, 0.54],
        11 => [0.281, 0.383, 0.443, 0.48],
        12 => [0.622, 0.403, 0.648, 0.67],
        13 => [0.39, 0.504, 0.59, 0.63],
        14 => [0.5, 0.5, 0.50, 0.57],
        _ => [0.387, 0.37, 0.58, 0.48],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music_map::tests::pulses;

    fn verse(step: f64) -> Vec<LoadedLine> {
        (0..5)
            .map(|i| {
                let t = i as f64 * 6.;
                LoadedLine {
                    start: t,
                    end: t + 5.9,
                    text: "星沉海底".into(),
                    song_part: Some(["Verse", "Verse", "Pre-Chorus", "Chorus", "Outro"][i].into()),
                    words: "星沉海底"
                        .chars()
                        .enumerate()
                        .map(|(j, ch)| {
                            let at = t + step * j as f64;
                            (at, at + step, ch.to_string().into())
                        })
                        .collect(),
                    ..Default::default()
                }
            })
            .collect()
    }

    #[test]
    fn cue_order_and_apertures_survive_seek() {
        let map = pulses(40);
        for (step, first) in [(0.468, 0), (0.875, 6), (0.375, 11)] {
            let story = Story::edit(&verse(step), 119, &map, 30.).unwrap();
            assert_eq!(story.shots[0].scene, first);
            let sample = |t| story.sample(t, false, Some(&map));
            for pair in story.shots.windows(2).rev() {
                let cut = pair[1].at;
                let old = sample(cut - 0.0001);
                let new = sample(cut);
                assert!(old.shutter > 0.999);
                if pair[1].join == 5 {
                    assert_eq!(new.shutter, 0.);
                    assert_eq!(old.study_next.abs() as u8, pair[1].scene);
                } else {
                    assert_eq!(new.shutter, -1.);
                    assert_eq!(old.destination, new.destination);
                }
                assert_eq!(sample(cut - 0.0001), old);
            }
        }
    }

    #[test]
    fn new_recording_changes_framing_inside_one_family() {
        let map = pulses(44);
        let edit = |seed| Story::edit(&verse(0.41), seed, &map, 30.).unwrap();
        let a = edit(0x5e3fac87);
        let b = edit(0xa61ef153);
        assert_ne!(
            a.sample(2., false, Some(&map)).study_bias,
            b.sample(2., false, Some(&map)).study_bias
        );
        assert_ne!(
            super::super::cache_slot(super::super::LyricStyle::Mad),
            super::super::cache_slot(super::super::LyricStyle::Coast)
        );
    }
}

//! Audio neighbourhoods. The geometry never depends on the current player,
//! selection, scan completion order, cover art, or window dimensions.
use super::{Profile, tags};
use std::collections::BTreeMap;

pub(super) type Pt = [f32; 2];
type Voice = [f32; 8];

pub(super) struct Entry {
    pub song: usize,
    pub p: Profile,
    pub genre: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(super) struct Region {
    pub center: Pt,
    pub axes: Pt,
    // Keep the canonical name stable for layout, matching and custom names.
    pub name: String,
    pub default_en: Option<&'static str>,
    pub source_count: Option<usize>,
    pub genre: Option<String>,
    pub anchors: Vec<u64>,
    pub bpm: Option<u16>,
    pub members: Vec<usize>,
    pub color: usize,
}
impl Region {
    pub fn default_name(&self) -> &str {
        match self.default_en {
            Some(name) if crate::i18n::wide() => crate::i18n::text("", name),
            _ => &self.name,
        }
    }
}

#[derive(Debug, PartialEq, Default)]
pub(super) struct World {
    pub regions: Vec<Region>,
    pub points: Vec<Option<(usize, Pt)>>,
    pub count: usize,
}

fn vector(p: Profile) -> Voice {
    let tempo = if p.bpm > 0. {
        (p.bpm / 110.).log2()
    } else {
        0.
    };
    [
        p.energy * 0.64,
        p.attacks * 1.03,
        p.pulse * 0.90,
        p.dynamics * 0.76,
        p.quiet * 0.78,
        tempo * 0.73,
        p.bass * 1.08,
        p.brightness * 1.20,
    ]
}
fn dist(a: Voice, b: Voice) -> f32 {
    (0..8).map(|j| (a[j] - b[j]).powi(2)).sum()
}
fn drive(a: Voice) -> f32 {
    a[0] * 0.48 + a[1] + a[5] * 0.6 - a[4] * 0.62
}
fn cluster(v: &[Voice]) -> (Vec<Voice>, Vec<usize>) {
    let n = v.len();
    let target = match n {
        0..=2 => 1,
        3..=5 => 2,
        6..=9 => 3,
        10..=22 => 4,
        23..=44 => 5,
        45..=119 => 6,
        120..=599 => 7,
        _ => 8,
    };
    let first = *v
        .iter()
        .min_by(|a, b| drive(**a).total_cmp(&drive(**b)))
        .unwrap();
    let mut means = vec![first];
    // Deterministic farthest-first seeding. Near-identical libraries do not
    // acquire bogus subdivisions just to fill a preset number of regions.
    while means.len() < target {
        let (d, x) = v
            .iter()
            .map(|&a| {
                (
                    means.iter().map(|&b| dist(a, b)).fold(f32::MAX, f32::min),
                    a,
                )
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        if d < 0.012 {
            break;
        }
        means.push(x);
    }
    let mut groups = vec![usize::MAX; n];
    for _ in 0..12 {
        let mut sums = vec![[0.; 8]; means.len()];
        let mut sizes = vec![0; means.len()];
        let mut changed = false;
        for (i, &a) in v.iter().enumerate() {
            let j = (0..means.len())
                .min_by(|&j, &k| dist(a, means[j]).total_cmp(&dist(a, means[k])))
                .unwrap();
            changed |= groups[i] != j;
            groups[i] = j;
            for (sum, value) in sums[j].iter_mut().zip(a) {
                *sum += value;
            }
            sizes[j] += 1;
        }
        for (j, mean) in means.iter_mut().enumerate() {
            if sizes[j] > 0 {
                *mean = sums[j].map(|x| x / sizes[j] as f32);
            }
        }
        if !changed {
            break;
        }
    }
    (means, groups)
}

fn widest<const N: usize>(values: impl Iterator<Item = [f32; N]>) -> (usize, f32, f32) {
    let mut lo = [f32::MAX; N];
    let mut hi = [f32::MIN; N];
    for v in values {
        for j in 0..N {
            lo[j] = lo[j].min(v[j]);
            hi[j] = hi[j].max(v[j]);
        }
    }
    let span = |i: usize| hi[i] - lo[i];
    let axis = (0..N).max_by(|&i, &j| span(i).total_cmp(&span(j))).unwrap();
    (axis, lo[axis], hi[axis])
}

// Recursively pair a block of similar recordings with a contiguous patch of
// the island. Split near the midpoint of the most varied acoustic feature,
// limiting skew to 3:1 so that even a long tail of outliers costs O(n log n).
fn place_neighbours(voices: &[Voice], ids: &mut [usize], sites: &mut [Pt], pull_left: f32) {
    if ids.len() < 2 {
        return;
    }
    let (feature, lo, hi) = widest(ids.iter().map(|&i| voices[i]));
    if lo == hi {
        return; // Identical recordings still have separate sites.
    }
    let value = |i: usize| voices[i][feature];
    let min_size = ids.len().div_ceil(4);
    let cut = ids
        .iter()
        .filter(|&&i| value(i) < (lo + hi) * 0.5)
        .count()
        .clamp(min_size, ids.len() - min_size);
    ids.select_nth_unstable_by(cut, |&i, &j| {
        value(i)
            .total_cmp(&value(j))
            .then_with(|| voices[i].partial_cmp(&voices[j]).unwrap())
            .then(i.cmp(&j))
    });
    let (axis, _, _) = widest(sites.iter().copied());
    sites.select_nth_unstable_by(cut, |a, b| {
        a[axis]
            .total_cmp(&b[axis])
            .then_with(|| a[1 - axis].total_cmp(&b[1 - axis]))
    });
    let (low, high) = ids.split_at_mut(cut);
    let (left, right) = sites.split_at_mut(cut);
    // A clear break between sounds opens space between their two patches.
    // Bound the cumulative contraction to keep individual pins selectable.
    let gap = value(high[0]) - low.iter().map(|&i| value(i)).fold(lo, f32::max);
    let pull = (2. * gap).min(pull_left);
    for (group, patch) in [(low, left), (high, right)] {
        if pull > 0. && patch.len() > 1 {
            for j in 0..2 {
                let mean = patch.iter().map(|p| p[j]).sum::<f32>() / patch.len() as f32;
                for p in patch.iter_mut() {
                    p[j] += (mean - p[j]) * pull;
                }
            }
        }
        place_neighbours(voices, group, patch, pull_left - pull);
    }
}

pub(super) fn anchors(n: usize) -> Vec<Pt> {
    match n {
        1 => vec![[0.5, 0.5]],
        2 => vec![[0.28, 0.57], [0.72, 0.43]],
        3 => vec![[0.19, 0.45], [0.5, 0.63], [0.81, 0.39]],
        4 => vec![[0.16, 0.56], [0.394, 0.315], [0.593, 0.696], [0.828, 0.405]],
        5 => vec![
            [0.135, 0.45],
            [0.325, 0.70],
            [0.48, 0.286],
            [0.673, 0.62],
            [0.86, 0.354],
        ],
        _ => (0..n)
            .map(|i| {
                [
                    (0.73 + i as f32) / (n as f32 + 0.46),
                    if i % 2 == 0 {
                        0.63 + (i as f32 * 1.6).sin() * 0.067
                    } else {
                        0.316 + (i as f32 * 1.45).cos() * 0.054
                    },
                ]
            })
            .collect(),
    }
}

fn genre(entries: &[Entry], ids: &[usize]) -> Option<String> {
    let mut genres = BTreeMap::<&str, usize>::new();
    for &i in ids {
        if let Some(g) = entries[i].genre.as_deref() {
            let name = g.trim();
            if !name.is_empty()
                && name.chars().count() <= 15
                && !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "other" | "unknown" | "未知" | "其它" | "其他"
                )
            {
                *genres.entry(name).or_default() += 1;
            }
        }
    }
    genres
        .into_iter()
        .find_map(|(name, k)| (k * 2 > ids.len()).then(|| name.to_owned()))
}

// Keep the label distinct from actual genre tags and BPM metadata.
fn title(mean: Voice, used: &[Region]) -> (String, &'static str) {
    let available = |name: &str| !used.iter().any(|r| r.name == name);
    let [energy, attack, pulse, dynamic, quiet, tempo, bass, treble] = mean;
    let mut names = [
        ("云汀", "Cloudbank", 0.78 - attack),
        ("星雨屿", "Starfall", attack * 1.5 - 0.28),
        ("潮生湾", "Tide Bay", pulse + attack * 0.45 - 0.15),
        ("晴川", "Sun River", tempo + 0.23 + pulse * 0.41),
        ("月泊", "Moon Bay", 0.15 - tempo * 1.7),
        ("沉鲸海", "Whale Sea", bass * 1.5 - 0.39),
        ("拾光岛", "Daybreak", treble * 2.25),
        ("回声岬", "Echo Cape", dynamic * 1.08),
        ("薄雾洲", "Mist Isle", 0.92 - energy * 0.74),
        ("焰火港", "Fire Port", energy * 1.42 - 0.62),
        ("空山", "Still Peak", quiet * 1.7),
        ("镜湖", "Mirror Lake", 0.53 - dynamic * 0.6),
    ];
    names.sort_by(|a, b| b.2.total_cmp(&a.2));
    let (name, english, _) = names.into_iter().find(|entry| available(entry.0)).unwrap();
    (name.to_owned(), english)
}

struct Category {
    name: String,
    en: Option<&'static str>,
    color: usize,
    anchor: u64,
}

// The native renderer supports eight regions. Keep the long tail reachable
// by tag filters. Never confuse it with tracks which have no tags at all.
fn categorize(
    entries: &[Entry],
    tags: &tags::Index,
    preferred: &[usize],
    voices: &mut [Voice],
) -> (Vec<Voice>, Vec<usize>, Vec<Category>) {
    let mut freq = vec![0_usize; tags.tags.len()];
    let mut missing = false;
    let ids: Vec<_> = entries
        .iter()
        .map(|entry| {
            let id = preferred
                .iter()
                .copied()
                .find(|&id| tags.contains(entry.song, id))
                .or_else(|| tags.primary(entry.song));
            if let Some(id) = id {
                freq[id] += 1;
            } else {
                missing = true;
            }
            id
        })
        .collect();
    let mut sorted: Vec<_> = tags
        .order
        .iter()
        .copied()
        .filter(|&id| freq[id] > 0)
        .collect();
    sorted.sort_by_key(|&id| std::cmp::Reverse(freq[id]));
    let limit = 8 - usize::from(missing);
    let overflow = sorted.len() > limit;
    sorted.truncate(limit - usize::from(overflow));
    let mut categories: Vec<_> = sorted
        .iter()
        .map(|&id| {
            let tag = &tags.tags[id];
            Category {
                name: tag.title.clone(),
                en: tag.en,
                color: tag.color,
                anchor: tags::stable_id(&tag.key),
            }
        })
        .collect();
    if overflow {
        categories.push(Category {
            name: "更多标签".into(),
            en: Some("More tags"),
            color: 6,
            anchor: tags::stable_id("\0more"),
        });
    }
    if missing {
        categories.push(Category {
            name: "未标注".into(),
            en: Some("Untagged"),
            color: 7,
            anchor: tags::stable_id("\0untagged"),
        });
    }
    let mut groups = Vec::with_capacity(entries.len());
    let mut means = vec![[0.; 8]; categories.len()];
    let mut sizes = vec![0usize; categories.len()];
    for (i, id) in ids.iter().enumerate() {
        let k = id.map_or(categories.len() - 1, |id| {
            sorted.iter().position(|&x| x == id).unwrap_or(sorted.len())
        });
        groups.push(k);
        if entries[i].p.energy > 0. {
            for (total, value) in means[k].iter_mut().zip(voices[i]) {
                *total += value;
            }
            sizes[k] += 1;
        }
    }
    for (m, n) in means.iter_mut().zip(sizes) {
        *m = m.map(|v| v / n.max(1) as f32);
    }
    // Unmeasured tracks have no sound distance. Do not place them at the
    // "quiet" extreme or use them in the tempo / sound averages.
    for (i, voice) in voices.iter_mut().enumerate() {
        if entries[i].p.energy <= 0. {
            *voice = means[groups[i]];
        }
    }
    (means, groups, categories)
}

impl World {
    pub fn locate(&self, i: usize) -> Option<(usize, Pt)> {
        self.points.get(i).copied().flatten()
    }
    pub fn build(e: Vec<Entry>) -> Self {
        Self::layout(e, None)
    }
    pub fn tagged(e: Vec<Entry>, index: &tags::Index, preferred: &[usize]) -> Self {
        Self::layout(e, Some((index, preferred)))
    }
    fn layout(mut e: Vec<Entry>, index: Option<(&tags::Index, &[usize])>) -> Self {
        if e.is_empty() {
            return Self::default();
        }
        e.sort_unstable_by_key(|x| x.song);
        let mut voices: Vec<_> = e.iter().map(|s| vector(s.p)).collect();
        let (means, groups, categories) = if let Some((tags, preferred)) = index {
            categorize(&e, tags, preferred, &mut voices)
        } else {
            let (means, groups) = cluster(&voices);
            (means, groups, vec![])
        };
        let mut left: Vec<_> = (0..means.len()).filter(|j| groups.contains(j)).collect();
        let slots = anchors(left.len());
        let mut regions: Vec<Region> = Vec::new();
        let mut points = vec![None; e.last().unwrap().song + 1];
        // Adjacent islands follow a nearest-neighbour walk through centroid
        // space. Within each island the most representative tracks come first.
        let mut prev = None;
        for (k, center) in slots.iter().copied().enumerate() {
            let cost = |j: usize| prev.map_or(drive(means[j]), |v| dist(means[j], v));
            let pos = if !categories.is_empty() {
                0
            } else {
                (0..left.len())
                    .min_by(|&i, &j| cost(left[i]).total_cmp(&cost(left[j])))
                    .unwrap()
            };
            let j = left.remove(pos);
            let m = means[j];
            prev = Some(m);
            let mut ids: Vec<_> = (0..e.len()).filter(|&i| groups[i] == j).collect();
            ids.sort_by(|&a, &b| dist(voices[a], m).total_cmp(&dist(voices[b], m)));
            let category = categories.get(j);
            let (name, english, color, genre) = if let Some(c) = category {
                (c.name.clone(), c.en, c.color, None)
            } else {
                let (name, english) = title(m, &regions);
                (
                    name,
                    Some(english),
                    [0, 1, 2, 3, 4, 2, 0, 1][k],
                    genre(&e, &ids),
                )
            };
            // Save a small, deterministic sample of the nearest distinct
            // recordings. A cover, path, song index or island slot can change.
            let mut anchors = Vec::new();
            if let Some(c) = category {
                // A genre name follows its tag across reordering and filters.
                // Keep the acoustic district's custom name in its own domain.
                anchors.push(c.anchor);
            } else {
                for &i in &ids {
                    let id = e[i].p.recording;
                    if id != 0 && !anchors.contains(&id) {
                        anchors.push(id);
                        if anchors.len() == 32 {
                            break;
                        }
                    }
                }
            }
            let mut tempos: Vec<_> = ids
                .iter()
                .filter_map(|&i| (e[i].p.bpm > 0.).then_some(e[i].p.bpm as u16))
                .collect();
            tempos.sort_unstable();
            let bpm = tempos.get(tempos.len() / 2).copied();
            let scale = (0.83
                + 0.22 * (ids.len() as f32 * slots.len() as f32 / e.len() as f32).sqrt())
            .clamp(0.86, 1.15);
            let span = match slots.len() {
                1 => 0.34,
                2 => 0.19,
                3 => 0.153,
                4 => 0.128,
                5 => 0.111,
                6 => 0.102,
                7 => 0.095,
                _ => 0.083,
            };
            let axes = [span * scale * 0.92, (span * 1.72 * scale).min(0.336)];
            // Use a disk for evenly spaced sites only. Acoustic neighbourhoods
            // determine their occupants independently of playback order.
            let members = ids.iter().map(|&i| e[i].song).collect();
            let n = ids.len();
            let mut sites: Vec<Pt> = (0..n)
                .map(|rank| {
                    let angle = rank as f64 * 2.399963229728653 + 0.8 * k as f64 + 0.5;
                    let radius = if n == 1 {
                        0.
                    } else {
                        0.74 * ((rank as f32 + 0.65) / n as f32).sqrt()
                    };
                    let (y, x) = angle.sin_cos();
                    [x as f32 * radius, y as f32 * radius]
                })
                .collect();
            place_neighbours(&voices, &mut ids, &mut sites, 0.16);
            for (i, [x, y]) in ids.into_iter().zip(sites) {
                let xy = [center[0] + axes[0] * x, center[1] + axes[1] * y];
                points[e[i].song] = Some((k, xy));
            }
            regions.push(Region {
                center,
                axes,
                name,
                default_en: english,
                source_count: None,
                genre,
                anchors,
                bpm,
                members,
                color,
            });
        }
        Self {
            regions,
            points,
            count: e.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: usize, bass: f32, brightness: f32) -> Entry {
        Entry {
            song: id,
            p: Profile {
                energy: 0.5,
                bass,
                brightness,
                ..Profile::default()
            },
            genre: None,
        }
    }

    #[test]
    fn matching_levels_still_separate_styles_and_keep_the_long_tail_and_untagged() {
        let mut index = tags::Index::default();
        let mut entries = Vec::new();
        for (i, genre) in [
            "爵士",
            "Jazz",
            "Rock",
            "摇滚",
            "Folk",
            "Pop",
            "Classical",
            "Electronic",
            "Soul",
            "Blues",
            "Hip-Hop",
            "Unknown",
        ]
        .into_iter()
        .enumerate()
        {
            index.push(&[], None, Some(genre));
            entries.push(song(i, 0.35, 0.2));
        }
        index.finish();
        let world = World::tagged(entries, &index, &[]);
        assert_eq!(world.regions.len(), 8);
        assert_eq!(world.count, 12);
        assert_eq!(world.locate(0).unwrap().0, world.locate(1).unwrap().0);
        assert_ne!(world.locate(0).unwrap().0, world.locate(2).unwrap().0);
        assert!(
            world
                .regions
                .iter()
                .any(|r| r.default_en == Some("More tags") && r.members.len() == 3)
        );
        assert!(
            world
                .regions
                .iter()
                .any(|r| r.default_en == Some("Untagged") && r.members == [11])
        );
        assert!(world.points.iter().all(Option::is_some));
    }

    #[test]
    fn unanalysed_tracks_follow_the_requested_secondary_tag_without_a_fake_tempo() {
        let mut index = tags::Index::default();
        index.push(&["Night".into()], None, Some("Rock"));
        index.finish();
        let map = World::tagged(
            vec![Entry {
                song: 0,
                p: Profile::default(),
                genre: None,
            }],
            &index,
            &[index.id("night").unwrap()],
        );
        assert_eq!(map.regions[0].name, "Night");
        assert!(map.regions[0].bpm.is_none());
    }

    #[test]
    fn similar_timbres_are_neighbours_even_at_equal_distance_from_the_mean() {
        // Four subtly different timbres interleaved by catalog ID. The spread
        // is intentionally too small to trigger separate islands.
        let level = |bit: usize| if bit == 0 { 0.48 } else { 0.52 };
        let map = World::build(
            (0..128)
                .map(|i| song(i, level(i & 1), level(i & 2)))
                .collect(),
        );
        assert_eq!(map.regions.len(), 1);
        let region = &map.regions[0];
        let mut matches = 0;
        for i in 0..map.count {
            let (_, p) = map.locate(i).unwrap();
            let mut neighbours: Vec<_> = (0..map.count)
                .filter(|&j| i != j)
                .map(|j| {
                    let (_, q) = map.locate(j).unwrap();
                    let d = ((p[0] - q[0]) / region.axes[0]).hypot((p[1] - q[1]) / region.axes[1]);
                    (d, j)
                })
                .collect();
            neighbours.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            matches += neighbours[..3]
                .iter()
                .filter(|(_, j)| j % 4 == i % 4)
                .count();
        }
        assert!(
            matches > map.count * 3 * 4 / 5,
            "{matches} matching neighbours"
        );
    }

    #[test]
    fn sparse_catalogue_maps_every_song_once_regardless_of_analysis_order() {
        let entry = |i: usize| song(2 * i + 1, (i % 7) as f32 * 0.15, (i % 29) as f32 / 29.);
        let map = World::build((0..1024).map(entry).collect());
        assert_eq!(map, World::build((0..1024).rev().map(entry).collect()));
        assert_eq!(map.count, 1024);
        assert!(map.regions.len() > 1);
        assert!(map.locate(0).is_none() && map.locate(2048).is_none());
        let mut seen = std::collections::BTreeSet::new();
        for (k, r) in map.regions.iter().enumerate() {
            for &i in &r.members {
                assert!(i % 2 == 1 && seen.insert(i));
                let (region, p) = map.locate(i).unwrap();
                assert_eq!(region, k);
                assert!(p.iter().all(|x| (0.0..1.0).contains(x)));
                let rel = |j: usize| (p[j] - r.center[j]) / r.axes[j];
                assert!(rel(0).hypot(rel(1)) <= 0.741);
            }
        }
        assert_eq!(seen.len(), map.count);
    }

    #[test]
    fn identical_recordings_keep_distinct_sites_in_a_dense_library() {
        let map = World::build((0..20_000).map(|i| song(i, 0.35, 0.15)).collect());
        assert_eq!(map.regions.len(), 1);
        let sites: std::collections::BTreeSet<_> = (0..20_000)
            .map(|i| map.locate(i).unwrap().1.map(|x| (x * 1000.) as u32))
            .collect();
        assert_eq!(sites.len(), 20_000);
    }
}

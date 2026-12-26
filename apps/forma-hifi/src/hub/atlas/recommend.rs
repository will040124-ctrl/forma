//! On-demand local recommendations. Keep the seed and result order fixed while
//! the listener auditions tracks. Generate display strings at render time.
use super::*;
use std::collections::{HashMap, HashSet};

const LIMIT: usize = 24;

#[derive(Default, Clone, Copy)]
pub(in crate::hub) struct Signal {
    pub(in crate::hub) favorite: bool,
    pub(in crate::hub) count: usize,
    pub(in crate::hub) completed: bool,
    pub(in crate::hub) unplayed: bool,
}

impl Signal {
    fn weight(self) -> f32 {
        let favorite = if self.favorite { 3.0 } else { 0. };
        // A partial play alone is not positive feedback.
        let complete = if self.completed {
            1. + (self.count.min(8) as f32).ln_1p()
        } else {
            0.
        };
        favorite + complete
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    Related,
    #[default]
    Balanced,
    Explore,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Why {
    Shared(usize),
    Preference(usize),
    SameArtist,
    Artist,
    Sound,
    Favorite,
    Unplayed,
    Library,
}

impl Why {
    fn text(self, tags: &tags::Index) -> String {
        match self {
            Self::Shared(id) => {
                crate::ui_format!("同标签 · {}", "Shared tag · {}", tags.tags[id].label())
            }
            Self::Preference(id) => {
                crate::ui_format!("偏好 · {}", "Your taste · {}", tags.tags[id].label())
            }
            Self::SameArtist => t("同一歌手", "Same artist").into(),
            Self::Artist => t("常听或收藏的歌手", "Artist you play or like").into(),
            Self::Sound => t("综合听感邻近", "Similar overall sound").into(),
            Self::Favorite => t("已收藏", "In favorites").into(),
            Self::Unplayed => t("入库后未播放", "Unplayed since import").into(),
            Self::Library => t("曲库探索", "Library discovery").into(),
        }
    }
}

struct Song<'a> {
    title: &'a str,
    artist: &'a str,
    signal: Signal,
    profile: Option<Profile>,
}

struct Candidate {
    song: usize,
    score: f32,
    reason: Why,
}

fn rank(
    songs: &[Song<'_>],
    tags: &tags::Index,
    scope: Option<&[usize]>,
    seed: Option<usize>,
    mode: Mode,
) -> Vec<(usize, Why)> {
    let base = seed.and_then(|i| songs.get(i));
    let seed_tags = seed.map(|id| tags.row(id)).unwrap_or_default();
    let mut artist_weight = HashMap::<&str, f32>::new();
    let mut tag_weight = vec![0_f32; tags.tags.len()];
    for (i, track) in songs.iter().enumerate() {
        let weight = track.signal.weight();
        if weight <= 0. {
            continue;
        }
        if !track.artist.is_empty() {
            *artist_weight.entry(track.artist).or_default() += weight;
        }
        let row = tags.row(i);
        for tag in row {
            tag_weight[tag.id] += weight * tag.source.weight() / (row.len() as f32).sqrt();
        }
    }
    let mut candidates = Vec::with_capacity(scope.map_or(songs.len(), |s| s.len()));
    let mut recordings = HashSet::new();
    let mut identities = HashSet::new();
    if let Some(base) = base {
        if let Some(p) = base.profile.filter(|p| p.recording != 0) {
            recordings.insert(p.recording);
        }
        if !base.title.is_empty() && !base.artist.is_empty() {
            identities.insert((
                crate::catalog::normalize(base.artist),
                crate::catalog::normalize(base.title),
            ));
        }
    }
    for row_no in 0..scope.map_or(songs.len(), |s| s.len()) {
        let i = scope.map_or(row_no, |ids| ids[row_no]);
        if seed == Some(i) {
            continue;
        }
        let Some(song) = songs.get(i) else { continue };
        let mut shared = 0_f32;
        let mut familiar = 0_f32;
        let mut best_shared = (0_f32, None);
        let mut best_preference = (0_f32, None);
        let row = tags.row(i);
        let own = song.signal.weight();
        for m in row {
            if let Some(s) = seed_tags.iter().find(|s| s.id == m.id) {
                let value = s.source.weight() * m.source.weight();
                shared += value;
                if value > best_shared.0 {
                    best_shared = (value, Some(m.id));
                }
            }
            // A favorite must not recommend itself as the only evidence
            // that a given artist or tag is liked.
            let evidence =
                (tag_weight[m.id] - own * m.source.weight() / (row.len() as f32).sqrt()).max(0.);
            let value = m.source.weight() * evidence / (evidence + 3.);
            familiar += value;
            if value > best_preference.0 {
                best_preference = (value, Some(m.id));
            }
        }
        shared /= (row.len().max(1) as f32 * seed_tags.len().max(1) as f32).sqrt();
        familiar = (familiar / (row.len().max(1) as f32).sqrt()).min(1.);
        let artist = (artist_weight.get(song.artist).copied().unwrap_or(0.) - own).max(0.);
        let same = !song.artist.is_empty() && base.is_some_and(|b| b.artist == song.artist);
        let sound = base.and_then(|b| b.profile).zip(song.profile);
        let similar = sound.map_or(0., |(a, b)| a.similarity(b));
        let novelty = if song.signal.unplayed {
            1.
        } else {
            1. / (2. + song.signal.count.min(32) as f32)
        };
        let preference = familiar * 0.76 + artist / (artist + 3.) * 0.24;
        let relation = shared * 1.5 + similar * 0.29 + if same { 0.19 } else { 0. };
        let score = match mode {
            Mode::Related => relation + preference * 0.31 + novelty * 0.04,
            Mode::Balanced => relation * 0.74 + preference * 0.62 + novelty * 0.23,
            Mode::Explore => {
                relation * 0.32 + preference * 0.35 + novelty * 0.83 - if same { 0.18 } else { 0. }
            }
        };
        let reason = if mode == Mode::Explore && song.signal.unplayed {
            Why::Unplayed
        } else if let Some(id) = best_shared.1 {
            Why::Shared(id)
        } else if let Some(id) = best_preference.1 {
            Why::Preference(id)
        } else if same {
            Why::SameArtist
        } else if sound.is_some() && similar >= 0.68 {
            Why::Sound
        } else if song.signal.favorite {
            Why::Favorite
        } else if artist > 0. {
            Why::Artist
        } else if song.signal.unplayed {
            Why::Unplayed
        } else {
            Why::Library
        };
        candidates.push(Candidate {
            song: i,
            score,
            reason,
        });
    }
    candidates.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then(a.song.cmp(&b.song)));
    // Give other artists a turn before filling from one album. The final
    // pass relaxes the cap for a small or single-artist collection.
    let mut chosen = Vec::new();
    let mut seen = HashSet::new();
    let mut per_artist = HashMap::<&str, usize>::new();
    for cap in [1, 2, LIMIT] {
        for c in &candidates {
            let song = &songs[c.song];
            if seen.contains(&c.song)
                || (!song.artist.is_empty()
                    && per_artist.get(song.artist).copied().unwrap_or(0) >= cap)
            {
                continue;
            }
            let recording = song.profile.map_or(0, |p| p.recording);
            if recording != 0 && recordings.contains(&recording) {
                continue;
            }
            if !song.title.is_empty()
                && !song.artist.is_empty()
                && !identities.insert((
                    crate::catalog::normalize(song.artist),
                    crate::catalog::normalize(song.title),
                ))
            {
                continue;
            }
            if recording != 0 {
                recordings.insert(recording);
            }
            seen.insert(c.song);
            *per_artist.entry(song.artist).or_default() += 1;
            chosen.push((c.song, c.reason));
            if chosen.len() == LIMIT {
                return chosen;
            }
        }
    }
    chosen
}

pub(super) struct Panel {
    seed: Option<usize>,
    mode: Mode,
    pub(super) songs: Rc<Vec<usize>>,
    reasons: HashMap<usize, Why>,
}

impl Panel {
    pub(super) fn reason(&self, i: usize, tags: &tags::Index, state: &AppState) -> Option<String> {
        let reason = self.reasons.get(&i)?;
        if matches!(reason, Why::Sound)
            && let Some(a) = self.seed.and_then(|s| state.sonic.profile(s))
            && let Some(b) = state.sonic.profile(i)
        {
            return Some(a.reason(b).into());
        }
        Some(reason.text(tags))
    }
}

impl AppState {
    fn atlas_signal_rows(&self, signals: &[Signal]) -> Vec<Song<'_>> {
        self.tracks
            .iter()
            .enumerate()
            .map(|(i, track)| Song {
                title: track.title.trim(),
                artist: track.artist.trim(),
                signal: signals.get(i).copied().unwrap_or_default(),
                profile: self.sonic.profile(i),
            })
            .collect()
    }

    pub(in crate::hub) fn local_tag_mix(
        &self,
        signals: &[Signal],
    ) -> Option<(String, Rc<Vec<usize>>)> {
        if self.tracks.len() < 2 || !signals.iter().any(|s| s.weight() > 0.) {
            return None;
        }
        let tags = self.atlas_tags();
        let rows = self.atlas_signal_rows(signals);
        let picks = rank(&rows, &tags, None, None, Mode::Balanced);
        let mut matched = picks
            .into_iter()
            .filter(|(_, reason)| matches!(reason, Why::Preference(_) | Why::Artist));
        let (first, why) = matched.next()?;
        let ids: Vec<_> = std::iter::once(first)
            .chain(matched.map(|(i, _)| i))
            .collect();
        let reason = format!("{} · {}", why.text(&tags), crate::i18n::tracks(ids.len()));
        Some((reason, Rc::new(ids)))
    }

    fn update_atlas_picks(&mut self, seed: Option<usize>, mode: Mode) {
        let mut signals: Vec<_> = self
            .listening_stats()
            .into_iter()
            .map(|stat| Signal {
                favorite: false,
                count: stat.count,
                unplayed: stat.unplayed,
                completed: stat.completed,
            })
            .collect();
        signals.resize(self.tracks.len(), Signal::default());
        for i in self.resolved_favorite_indices() {
            if let Some(s) = signals.get_mut(i) {
                s.favorite = true;
            }
        }
        let picks = rank(
            &self.atlas_signal_rows(&signals),
            &self.atlas_tags(),
            self.atlas
                .filters
                .scope
                .as_ref()
                .map(|scope| scope.as_slice()),
            seed,
            mode,
        );
        self.atlas.recommendations = Some(Panel {
            seed,
            mode,
            songs: Rc::new(picks.iter().map(|p| p.0).collect()),
            reasons: picks.into_iter().collect(),
        });
        self.atlas.hover = None;
        self.atlas.search.clear();
        self.atlas.catalog = true;
        self.atlas.selection_only = false;
    }

    pub(super) fn toggle_atlas_picks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.atlas.recommendations.take().is_some() {
            self.atlas.catalog = false;
        } else {
            let seed = match self.atlas.choice.as_slice() {
                [song] => Some(*song),
                _ => self.atlas_current(),
            };
            self.update_atlas_picks(seed, Mode::Balanced);
        }
        self.hub_focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn atlas_pick_controls(&self, panel: &Panel, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let seed = panel.seed;
        let title = seed
            .and_then(|i| self.tracks.get(i))
            .map(|song| crate::ui_format!("相似 · {}", "Similar · {}", song.title))
            .unwrap_or_else(|| t("为你推荐", "For you").to_owned());
        let mut modes = div()
            .id("atlas:pick-modes")
            .flex()
            .items_center()
            .w_full()
            .overflow_x_scroll()
            .gap(px(3.));
        for (mode, label) in [
            (Mode::Related, t("相似", "Similar")),
            (Mode::Balanced, t("平衡", "Mix")),
            (Mode::Explore, t("探索", "Explore")),
        ] {
            modes = modes.child(
                collection_filter_chip(
                    format!("atlas:picks:{}", mode as u8),
                    label,
                    panel.mode == mode,
                    true,
                    p,
                    self.reduced,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.update_atlas_picks(seed, mode);
                    cx.notify();
                })),
            );
        }
        let songs = panel.songs.clone();
        let queue = songs.clone();
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(title),
                    )
                    .when(!songs.is_empty(), |d| {
                        d.child(self.atlas_button(
                            "atlas:play-picks",
                            t("播放", "Play"),
                            ButtonVariant::Tinted,
                            move |s, _, cx| s.start_map_route(&songs, cx),
                            cx,
                        ))
                        .child(self.atlas_button(
                            "atlas:queue-picks",
                            "+",
                            ButtonVariant::Ghost,
                            move |s, _, cx| s.queue_map_selection(&queue, cx),
                            cx,
                        ))
                    }),
            )
            .child(modes)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song<'a>(title: &'a str, artist: &'a str) -> Song<'a> {
        Song {
            title,
            artist,
            signal: Signal::default(),
            profile: None,
        }
    }

    #[test]
    fn shared_tags_win_even_at_equal_energy_and_artist_repeats_are_spaced() {
        let mut songs = vec![
            song("Seed", "A"),
            song("I", "A"),
            song("II", "A"),
            song("III", "B"),
            song("IV", "C"),
        ];
        let mut tags = tags::Index::default();
        for genre in ["摇滚", "Rock", "Rock", "rock", "Pop"] {
            tags.push(&[], None, Some(genre));
        }
        tags.finish();
        for s in &mut songs {
            s.profile = Some(Profile {
                energy: 0.5,
                ..Default::default()
            });
        }
        let picks = rank(&songs, &tags, None, Some(0), Mode::Related);
        assert_eq!(picks[0].1, Why::Shared(tags.id("Rock").unwrap()));
        assert_eq!(picks[1].0, 3);
        assert!(picks.iter().all(|(i, _)| *i != 0));
        assert_eq!(picks.last().unwrap().0, 2);
        assert!(rank(&songs, &tags, Some(&[]), Some(0), Mode::Balanced).is_empty());
    }

    #[test]
    fn favorite_guides_the_mix_unknown_history_is_not_mislabeled_and_duplicates_are_skipped() {
        let mut songs = vec![
            song("Seed", "A"),
            song("First", "B"),
            song("Second", "C"),
            song("first", "b"),
            song("Last", "D"),
        ];
        songs[0].signal.favorite = true;
        songs[2].signal.unplayed = true;
        let mut tags = tags::Index::default();
        for genre in ["JAZZ", "爵士", "", "Jazz", ""] {
            tags.push(&[], None, Some(genre));
        }
        tags.finish();
        let picks = rank(&songs, &tags, Some(&[1, 2, 3, 4]), None, Mode::Related);
        assert_eq!(
            picks,
            vec![
                (1, Why::Preference(tags.id("Jazz").unwrap())),
                (2, Why::Unplayed),
                (4, Why::Library)
            ]
        );
        assert_eq!(
            rank(&songs, &tags, Some(&[1, 2]), None, Mode::Explore)[0],
            (2, Why::Unplayed)
        );
    }
}

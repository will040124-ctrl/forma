use forma_ui::ControlFeedback as _;
use super::*;
use super::atlas::recommend::Signal;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const DAY: u64 = 86400;
type Playlist = (&'static str, &'static str, std::sync::Arc<Vec<usize>>, bool, bool);
type Pick = (String, String, Rc<Vec<usize>>);

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Rules {
    any: bool,
    favorite: bool,
    recent: bool,
    dormant: bool,
    count: u8,
    genre: Option<String>,
    quality: u8,
}

fn matches_rules(any: bool, conditions: &[Option<bool>]) -> bool {
    let mut active = conditions.iter().flatten();
    if any {
        active.any(|v| *v)
    } else {
        active.all(|v| *v)
    }
}

struct Discovery {
    key: (gpui::EntityId, u64, usize, u64, u64, u64, usize, crate::i18n::Language),
    rules: Rules,
    genres: Vec<String>,
    playlists: Vec<Playlist>,
    picks: Vec<Pick>,
}
impl gpui::Global for Discovery {}

impl AppState {
    fn discovery<'a>(&self, cx: &'a mut Context<Self>) -> &'a Discovery {
        let now = chrono::Utc::now().timestamp().max(0) as u64;
        let key = (
            cx.entity_id(),
            self.listening_revision(),
            self.playlist_store.favorites.len(),
            now / 60,
            self.album_info_revision(),
            self.atlas.tag_revision,
            std::sync::Arc::as_ptr(&self.album_shelf) as usize,
            crate::i18n::current(),
        );
        if cx
            .try_global::<Discovery>()
            .is_none_or(|old| old.key != key)
        {
            let rules: Rules = cx
                .try_global::<Discovery>()
                .map(|old| old.rules.clone())
                .unwrap_or_else(Self::load_smart_rules);
            let stats = self.listening_stats();
            let tags = self.atlas_tags();
            let selected_tag = rules.genre.as_deref().and_then(|g| tags.id(g));
            let mut genres = tags.tags.iter().map(|tag| tag.key.clone()).collect::<Vec<_>>();
            genres.sort_unstable();
            let mut signals = Vec::with_capacity(self.tracks.len());
            let mut custom = Vec::new();
            let mut new = Vec::new();
            let mut revisit = Vec::new();
            let mut rediscover = Vec::new();
            let mut samples = Vec::new();
            let mut last_track = None;
            let mut last_id = 0;
            let favorites: HashSet<_> = self
                .playlist_store
                .favorites
                .iter()
                .map(|k| {
                    (
                        k.path.as_str(),
                        k.cue_start.map(|t| (t * 1000.).round() as i64),
                    )
                })
                .collect();
            for (i, t) in self.tracks.iter().enumerate() {
                let stat = stats.get(i).copied().unwrap_or_default();
                let favorite = !favorites.is_empty() && {
                    let id = forma_library::TrackKey::from_track(t);
                    favorites.contains(&(
                        id.path.as_str(),
                        id.cue_start.map(|t| (t * 1000.).round() as i64),
                    ))
                };
                signals.push(Signal {
                    favorite, count: stat.count, completed: stat.completed, unplayed: stat.unplayed,
                });
                let fresh = stat.added > 0 && now.saturating_sub(stat.added) < 30 * DAY;
                let old = stat.last > 0 && now.saturating_sub(stat.last) >= 90 * DAY;
                if stat.last_id > last_id {
                    last_track = Some(i);
                    last_id = stat.last_id;
                }
                if old {
                    rediscover.push(i);
                    if favorite {
                        revisit.push(i);
                    }
                }
                if fresh && stat.unplayed {
                    new.push(i);
                }
                if stat.count > 0 && !stat.completed && !stat.legacy {
                    samples.push(i);
                }
                if matches_rules(
                    rules.any,
                    &[
                        rules.favorite.then_some(favorite),
                        rules.recent.then_some(fresh),
                        rules.dormant.then_some(old),
                        match rules.count {
                            1 => Some(stat.unplayed),
                            2 => Some(stat.count >= 3),
                            _ => None,
                        },
                        rules.genre.as_deref().map(|g| selected_tag.map_or_else(
                            || self.effective_genre(i).is_some_and(|raw| raw.trim() == g),
                            |id| tags.contains(i, id),
                        )),
                        match rules.quality {
                            1 => Some(t.lossless),
                            2 => Some(t.is_hires()),
                            3 => Some(!t.lossless),
                            _ => None,
                        },
                    ],
                ) {
                    custom.push(i);
                }
            }
            let mut picks = Vec::new();
            if let Some((reason, tracks)) = self.local_tag_mix(&signals) {
                picks.push((phrase("根据收藏与完整收听", "From likes and full plays").into(), reason, tracks));
            }
            if let Some(i) = last_track
                && let Some(album) = self.album_shelf.iter().find(|a| a.indices.contains(&i))
            {
                let index = album.indices.iter().position(|&j| j == i).unwrap_or(0)
                    + usize::from(stats[i].last_complete);
                if index < album.indices.len() {
                    picks.push((
                        crate::ui_format!("继续听这张 · {}", "Resume album · {}", album.title),
                        crate::ui_format!(
                            "上次听到《{}》 · 从第 {} 首播放", "Last played “{}” · Resume at track {}",
                            self.tracks[i].title,
                            index + 1
                        ),
                        Rc::new(album.indices[index..].to_vec()),
                    ));
                }
            }
            if !rediscover.is_empty() {
                picks.push((
                    phrase("很久没听", "Rediscover").into(),
                    format!("{} · {}", crate::i18n::tracks(rediscover.len()), phrase("距上次播放至少 90 天", "Last played 90+ days ago")),
                    Rc::new(rediscover),
                ));
            }
            if !samples.is_empty() {
                picks.push((
                    phrase("从未完整听过", "Unfinished listens").into(),
                    format!("{} · {}", crate::i18n::tracks(samples.len()), phrase("本地记录中只有试听", "Partial plays only")),
                    Rc::new(samples),
                ));
            }
            if picks.is_empty() {
                for album in self
                    .album_shelf
                    .iter()
                    .filter(|a| !a.indices.is_empty())
                    .take(3)
                {
                    picks.push((
                        if album.title.is_empty() {
                            phrase("本地专辑", "Local album").into()
                        } else {
                            album.title.clone()
                        },
                        format!("{} · {} · {}", album.artist, phrase("本地专辑", "Local album"), crate::i18n::tracks(album.indices.len())),
                        Rc::new(album.indices.clone()),
                    ));
                }
            }
            let mut playlists = smart_playlists(&self.tracks);
            playlists.insert(
                0,
                (
                    phrase("我的组合", "My mix"),
                    if rules.any {
                        phrase("满足任一所选条件", "Match any selected rule")
                    } else {
                        phrase("满足全部所选条件", "Match all selected rules")
                    },
                    custom,
                    false,
                    false,
                ),
            );
            playlists.insert(
                1,
                (phrase("重温收藏", "Revisit favorites"), phrase("收藏且至少 90 天没听", "Favorites last played 90+ days ago"), revisit, false, false),
            );
            playlists.insert(
                2,
                (
                    phrase("新入库未播放", "New and unplayed"),
                    phrase("近 30 天入库且无播放记录", "Added in the last 30 days and never played"),
                    new,
                    false,
                    false,
                ),
            );
            cx.set_global(Discovery {
                key,
                rules,
                genres,
                playlists: playlists.into_iter()
                    .map(|(name, desc, tracks, hires, lossless)| (name, desc, tracks.into(), hires, lossless))
                    .collect(),
                picks,
            });
        }
        cx.global::<Discovery>()
    }

    pub(super) fn listening_playlists(&self, cx: &mut Context<Self>) -> Vec<Playlist> {
        self.discovery(cx).playlists.clone()
    }

    pub(super) fn smart_controls(
        &self,
        cx: &mut Context<Self>,
        compact: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let palette = self.palette();
        let r = self.discovery(cx).rules.clone();
        let tags = self.atlas_tags();
        let genre = r.genre.as_deref().map(|raw| tags.id(raw).map_or(raw, |i| tags.tags[i].label()));
        let mut chips = div()
            .id("smart:filters")
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.))
            .overflow_x_scroll();
        let options = [
            (
                if r.any {
                    phrase("满足任一", "Match any")
                } else {
                    phrase("满足全部", "Match all")
                },
                true,
            ),
            (phrase("收藏", "Favorite"), r.favorite),
            (phrase("近 30 天入库", "Added in past 30 days"), r.recent),
            (phrase("90 天没听", "Not played in 90 days"), r.dormant),
            (
                match r.count {
                    1 => phrase("未播放", "Unplayed"),
                    2 => phrase("播放 ≥ 3 次", "3+ plays"),
                    _ => phrase("次数不限", "Any plays"),
                },
                r.count != 0,
            ),
            (genre.unwrap_or(phrase("标签不限", "Any tag")), r.genre.is_some()),
            (
                match r.quality {
                    1 => phrase("无损", "Lossless"),
                    2 => "Hi-Res",
                    3 => phrase("有损", "Lossy"),
                    _ => phrase("音质不限", "Any quality"),
                },
                r.quality != 0,
            ),
            (phrase("重置", "Reset"), false),
        ];
        for (i, (label, active)) in options.into_iter().enumerate() {
            chips = chips.child(
                collection_filter_chip(format!("smart:rule:{i}"), label, active, compact, palette, self.reduced)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let cache = cx.global_mut::<Discovery>();
                        let r = &mut cache.rules;
                        match i {
                            0 => r.any = !r.any,
                            1 => r.favorite = !r.favorite,
                            2 => r.recent = !r.recent,
                            3 => r.dormant = !r.dormant,
                            4 => r.count = (r.count % 3 + 1) % 3,
                            5 => {
                                r.genre = cache
                                    .genres
                                    .get(
                                        r.genre
                                            .as_ref()
                                            .and_then(|g| cache.genres.iter().position(|x| x == g))
                                            .map_or(0, |n| n + 1),
                                    )
                                    .cloned()
                            }
                            6 => r.quality = (r.quality % 4 + 1) % 4,
                            _ => *r = Rules::default(),
                        }
                        Self::save_smart_rules(r);
                        cache.key.3 = u64::MAX;
                        this.hub_album = None;
                        this.hub_shelf_scroll = gpui::ScrollHandle::new();
                        cx.notify();
                    })),
            );
        }
        chips
    }

    pub(super) fn local_recommendations(
        &self,
        cx: &mut Context<Self>,
        size: f32,
        counts: bool,
        interactive: bool,
        mut lists: gpui::Div,
    ) -> gpui::Div {
        let palette = self.palette();
        for (i, (title, reason, indices)) in
            self.discovery(cx).picks.clone().into_iter().enumerate()
        {
            let cover = self.album_cover_of(&indices[..indices.len().min(4)]);
            let artwork = self.shelf_sleeve(cover, indices.first().copied(), size);
            lists = lists.child(
                div()
                    .id(ElementId::Name(format!("local:recommend:{i}").into()))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .min_w_0()
                    .rounded(px(RadiusScale::CONTROL))
                    .when(interactive, |row| {
                        row.role(gpui::Role::Button)
                            .aria_label(crate::ui_format!("播放 {title}", "Play {title}"))
                            .tab_index(0)
                            .cursor_pointer()
                            .focus_visible(move |s| s.bg(rgb(palette.focus_ring).opacity(0.15)))
                            .feedback_radius(palette.accent, false, self.reduced, RadiusScale::CONTROL)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.play_local_collection(&indices, false, cx);
                            }))
                    })
                    .child(artwork)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(13.))
                                    .text_color(rgb(palette.text))
                                    .child(title),
                            )
                            .when(counts, |row| {
                                row.child(
                                    div()
                                        .truncate()
                                        .text_size(px(10.))
                                        .text_color(rgb(palette.text_muted))
                                        .child(reason),
                                )
                            }),
                    )
                    .child(Icon::builtin(IconKind::Play, 13., palette.text_muted).into_element()),
            );
        }
        lists
    }
}

#[test]
fn smart_rules_distinguish_any_all_and_inactive_conditions() {
    let rules = [Some(true), None, Some(false)];
    assert!(matches_rules(true, &rules));
    assert!(!matches_rules(false, &rules));
    assert!(matches_rules(false, &[None, Some(true)]));
    assert!(!matches_rules(true, &[None]));
}

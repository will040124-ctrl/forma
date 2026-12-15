//! An explicit, offline listening suggestion. Recompute only when the
//! playing song, analysis index, favourites, or listening history changes.
use super::*;

struct Suggestions {
    key: (gpui::EntityId, usize, u64, u64, usize),
    items: Vec<(usize, &'static str)>,
}
impl gpui::Global for Suggestions {}

impl AppState {
    pub(super) fn sound_shelf(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let seed = self.selected.filter(|&i| {
            self.now_online.is_none() && self.pending_online.is_none() && i < self.tracks.len()
        });
        let mut items = Vec::new();
        if let Some(i) = seed.filter(|&i| self.sonic.profile(i).is_some()) {
            let key = (
                cx.entity_id(),
                i,
                self.sonic.revision(),
                self.listening_revision(),
                self.playlist_store.favorites.len(),
            );
            if cx.try_global::<Suggestions>().is_none_or(|s| s.key != key) {
                cx.set_global(Suggestions {
                    key,
                    items: self.sound_picks(i),
                });
            }
            items = cx.global::<Suggestions>().items.clone();
        }
        let narrow = width < 610.;
        let has_matches = !items.is_empty();
        let title = match seed {
            Some(i) if has_matches => format!("与「{}」相似", self.tracks[i].title),
            Some(_) if self.sonic.paused() => "声音分析已暂停".into(),
            Some(_) if self.sonic.pending() > 0 => "正在分析本地音乐".into(),
            Some(_) => "分析更多音乐，发现相似歌曲".into(),
            None => "从音乐地图探索曲库".into(),
        };
        let start = seed.filter(|_| has_matches);
        let button = Button::new(
            "sound:launch".into(),
            if start.is_some() {
                "私人电台"
            } else {
                "音乐地图"
            },
        )
        .leading_icon(IconSource::builtin(IconKind::WaveScan), 14.)
        .pill()
        .variant(ButtonVariant::Tinted)
        .on_click(cx.listener(move |s, _, _, cx| {
            cx.stop_propagation();
            if let Some(i) = start {
                s.radio_from_track(i, cx);
            } else {
                s.open_atlas(cx);
            }
        }))
        .into_element(p, self.metrics())
        .h(px(30.))
        .py_0()
        .flex_none();
        let head = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(if narrow { 14. } else { 16. }))
                    .text_color(rgb(p.text))
                    .child(title),
            )
            .child(button);
        let mut picks = div().w_full().flex().gap(px(8.));
        let n = if width > 960. {
            4
        } else if width > 740. {
            3
        } else if width > 395. {
            2
        } else {
            1
        };
        for (i, why) in items.into_iter().take(n) {
            let Some(song) = self.tracks.get(i) else {
                continue;
            };
            let title = song.title.clone();
            let artist = song.artist.clone();
            let art = self.shelf_sleeve(self.cover_of(i), Some(i), if narrow { 36. } else { 48. });
            picks = picks.child(
                div()
                    .id(ElementId::named_usize("sound:similar", i))
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .aria_label(format!("试听 {title}，{why}"))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .cursor_pointer()
                    .p(px(8.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(rgba(p.elevation().hairline))
                    .bg(rgba(p.elevation().cap_bg))
                    .hover(move |d| d.bg(rgba(p.elevation().cap_hover)))
                    .focus_visible(move |d| d.border_color(rgb(p.focus_ring)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.start_map_route(&[i], cx);
                    }))
                    .child(art)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.text))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(rgb(p.accent))
                                    .child(why),
                            )
                            .when(!narrow && !artist.is_empty(), |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.))
                                        .text_color(rgb(p.text_muted))
                                        .child(artist),
                                )
                            }),
                    )
                    .when(width > 710., |d| {
                        d.child(Icon::builtin(IconKind::Play, 12., p.text_muted).into_element())
                    }),
            );
        }
        div()
            .w_full()
            .flex_none()
            .p(px(if narrow { 9. } else { 13. }))
            .rounded(px(18.))
            .bg(color_alpha(p.accent, 19))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(head)
            .when(has_matches, |d| d.child(picks))
            .mb(px(7.))
            .into_any_element()
    }
}

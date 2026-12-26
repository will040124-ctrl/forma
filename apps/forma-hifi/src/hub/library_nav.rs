//! Direct navigation without taking any space from the music canvas.
use super::*;
use crate::state::studio::{RecordingIndex as Song, Section};
use forma_ui::{ControlFeedback, ReliefKind, ReliefMotion};
use std::sync::Arc;
mod columns;
mod labels;
mod row;
use columns::Columns;

#[derive(Default)]
pub(crate) struct Navigation {
    pub(super) songs: bool,
    pub(super) scroll: gpui::UniformListScrollHandle,
    pub(super) shelf_filters: gpui::ScrollHandle,
    pub(super) menu: Option<usize>,
    return_focus: Option<gpui::FocusHandle>,
    filter: SongFilter,
    pub(super) input: Option<gpui::Entity<forma_ui::SearchInput>>,
    query: String,
    cache: Option<SongCache>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SongFilter {
    #[default]
    All,
    Local,
    Online,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Destination {
    Home,
    Explore,
    Saved,
    Songs,
    Albums,
    Artists,
    Playlists,
    History,
    Offline,
    Downloads,
    Atlas,
    Settings,
}
use Destination::*;
const COLUMNS: usize = 3;
const LINKS: [(Destination, IconKind, &str, &str); 12] = [
    (Home, IconKind::MiniPlayer, "首页", "Home"),
    (Explore, IconKind::Compass, "探索", "Explore"),
    (History, IconKind::Refresh, "最近播放", "History"),
    (Songs, IconKind::Queue, "全部歌曲", "All songs"),
    (Albums, IconKind::Disc, "专辑", "Albums"),
    (Artists, IconKind::Artist, "艺术家", "Artists"),
    (Saved, IconKind::Heart, "我喜欢的音乐", "Liked songs"),
    (Playlists, IconKind::Playlist, "我的歌单", "My playlists"),
    (Atlas, IconKind::MusicMap, "音乐地图", "Music Map"),
    (Offline, IconKind::Folder, "离线音乐", "Offline music"),
    (Downloads, IconKind::Download, "下载中心", "Downloads"),
    (Settings, IconKind::Settings, "设置", "Settings"),
];

impl AppState {
    fn active_destination(&self, cx: &gpui::App) -> Option<Destination> {
        if !self.hub_page_open {
            return Some(Home);
        }
        Some(match self.page_owner()? {
            0 if self.history_visible(cx) => History,
            1 if self.atlas.open => Atlas,
            1 if self.library_nav.songs => Songs,
            1 => match self.collection_view {
                CollectionView::Artists => Artists,
                CollectionView::LocalPlaylists | CollectionView::SmartPlaylists => Playlists,
                _ => Albums,
            },
            3 if self.settings_section == 6 => {
                if self.downloads.view == crate::downloads::View::Local {
                    Offline
                } else {
                    Downloads
                }
            }
            3 => Settings,
            RECOMMENDATIONS if self.studio.section == Section::Saved => Saved,
            RECOMMENDATIONS => Explore,
            _ => return None,
        })
    }
    pub(super) fn navigate_library(
        &mut self,
        target: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.library_nav.dismiss_menu();
        if self.immersive.stage_visible() {
            self.set_immersive(false, w, cx);
        }
        self.hub_focus.focus(w, cx);
        if target == Playlists {
            self.open_playlist_manager(cx);
            return;
        }
        self.play_return = None;
        self.hub_play_handoff = None;
        self.hub_album = None;
        self.hub_playlist = None;
        self.hub_detail_closing = false;
        self.pl_mix.jump_to(0.);
        self.atlas.open = false;
        // A cross-page exchange still paints the outgoing library. Let
        // open_canvas_page capture that view before switching destinations.
        if matches!(target, Songs | Albums | Artists | Atlas) {
            self.library_nav.songs = target == Songs;
            self.library_nav.release_unused_rows();
        }
        match target {
            Home => {
                self.unfocus(cx);
                self.recenter_overview(cx);
            }
            Explore => self.show_studio(Section::Today, cx),
            Saved => self.show_studio(Section::Saved, cx),
            Songs | Albums | Artists => {
                self.collection_view = if target == Artists {
                    CollectionView::Artists
                } else {
                    CollectionView::Albums
                };
                self.reset_collection_filters(cx);
                self.open_canvas_page(1, cx);
            }
            History => {
                self.show_history(true, cx);
                self.open_canvas_page(0, cx);
            }
            Offline | Downloads => {
                self.open_download_center(w, cx);
                self.reset_download_filters(cx);
                if target == Offline {
                    self.downloads.view = crate::downloads::View::Local;
                }
            }
            Atlas => self.open_atlas(cx),
            Settings => self.open_sound_preferences(w, cx),
            Playlists => unreachable!(),
        }
        cx.notify();
    }
    fn toggle_navigation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library_nav.menu.take().is_some() {
            self.library_nav.return_focus.take().as_ref()
                .unwrap_or(&self.hub_focus).focus(window, cx);
        } else if !self.immersive.enabled
            && !self.immersive.sheet_open
            && !self.search_open
            && !self.login_open
            && !self.editor.open
            && !self.has_library_modal_open()
            && !self.overlay.read(cx).is_visible()
        {
            let active = self.active_destination(cx);
            self.library_nav.return_focus = window.focused(cx);
            self.library_nav.menu = Some(
                LINKS
                    .iter()
                    .position(|link| Some(link.0) == active)
                    .unwrap_or(0),
            );
            self.focus.get("library:menu", cx).focus(window, cx);
        }
        cx.notify();
    }

    #[cfg(windows)]
    pub(crate) fn navigation_trigger(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let chevron = if self.hub_playback_exposes_desktop() {
            p.glass_text_muted()
        } else {
            p.text_muted
        };
        let open = self.library_nav.menu.is_some();
        let label = phrase("前往", "Go to");
        let motion = ReliefMotion::default();
        let arrow = if open { IconKind::ChevronUp } else { IconKind::ChevronDown };
        let content = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(motion.lettering(label, if open { p.accent } else { p.text }, p))
            .child(Icon::builtin(arrow, 12., chevron).relief(motion.clone(), p).into_element());
        div()
            .id("library:trigger")
            .relative()
            .role(gpui::Role::Button)
            .tab_index(0)
            .aria_label(label)
            .aria_expanded(open)
            .aria_keyshortcuts("Alt+M")
            .w(px(70.))
            .h(px(30.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.))
            .border_1()
            .border_color(rgba(0))
            .text_size(px(if crate::i18n::wide() { 12. } else { 13. }))
            .text_color(rgb(if open { p.accent } else { p.text }))
            .cursor_pointer()
            .relief_feedback(p, open, self.reduced, ReliefKind::Inscription, motion.clone())
            .focus_visible(move |d| d.border_color(rgb(p.focus_ring)))
            .on_click(cx.listener(|s, _, w, cx| {
                cx.stop_propagation();
                s.toggle_navigation(w, cx);
            }))
            .child(motion.wrap(content))
            .into_any_element()
    }

    pub(crate) fn navigation_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        if key.modifiers.alt && !key.modifiers.control && key.key.eq_ignore_ascii_case("m") {
            if !event.is_held {
                self.toggle_navigation(w, cx);
            }
            return true;
        }
        let Some(current) = self.library_nav.menu else {
            return false;
        };
        let count = LINKS.len();
        let step = match key.key.as_str() {
            "left" => count - 1,
            "right" => 1,
            "up" => count - COLUMNS,
            "down" => COLUMNS,
            "home" => count - current,
            "end" => count - current - 1,
            "tab" => {
                if key.modifiers.shift {
                    count - 1
                } else {
                    1
                }
            }
            "enter" | "space" => {
                if !event.is_held {
                    self.navigate_library(LINKS[current].0, w, cx);
                }
                return true;
            }
            "escape" | "backspace" => {
                self.toggle_navigation(w, cx);
                return true;
            }
            _ => {
                self.toggle_navigation(w, cx);
                return false;
            }
        };
        self.library_nav.menu = Some((current + step) % count);
        cx.notify();
        true
    }

    pub(crate) fn navigation_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use gpui::{AnimationExt, SpringAnimation, SpringConfig, SpringPlayback};
        let cursor = self.library_nav.menu?;
        let p = self.palette();
        let active = self.active_destination(cx);
        let surface = GlassSheet::new("library:menu:glass".into(), GlassTier::Popover)
            .material_config(self.surfaces.sheet(SurfaceTarget::Navigation, self.reduced))
            .radius(18.).backdrop(self.surface_backdrop(false)).background(p);
        let preferred = if crate::i18n::wide() { 480. } else { 456. };
        let width = (self.vw - 24.).clamp(1., preferred);
        let left = (self.vw - width - 12.).clamp(0., 98.);
        let mut panel = div()
            .id("library:menu")
            .absolute()
            .left(px(left))
            .top(px(6.))
            .w(px(width))
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(18.))
            .child(surface)
            .role(gpui::Role::Menu)
            .aria_label(phrase("前往", "Go to"))
            .occlude()
            .track_focus(&self.focus.get("library:menu", cx))
            .on_click(|_, _, cx| cx.stop_propagation());
        for (row, entries) in LINKS.chunks(COLUMNS).enumerate() {
            let mut line = div().w_full().flex().gap(px(4.));
            for (column, &(target, icon, zh, en)) in entries.iter().enumerate() {
                let label = phrase(zh, en);
                let index = row * COLUMNS + column;
                let selected = active == Some(target);
                let ink = if selected { p.accent } else { p.text };
                let motion = ReliefMotion::default();
                let content = div()
                    .min_w_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::builtin(icon, 16., ink).relief(motion.clone(), p).into_element())
                    .child(div().min_w_0().line_clamp(2).line_height(px(16.)).child(label));
                line = line.child(
                    div()
                        .id(ElementId::named_usize("library:go", index))
                        .relative()
                        .role(gpui::Role::MenuItem)
                        .aria_label(label)
                        .aria_selected(selected)
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .min_h(px(38.))
                        .rounded(px(10.))
                        .px(px(9.))
                        .py(px(4.))
                        .cursor_pointer()
                        .text_color(rgb(ink))
                        .text_size(px(13.))
                        .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .relief_feedback(p, selected, self.reduced, ReliefKind::Inscription, motion.clone())
                        .on_hover(cx.listener(move |s, over: &bool, w, cx| {
                            if *over && !w.last_input_was_keyboard()
                                && s.library_nav.menu.is_some_and(|old| old != index)
                            {
                                s.library_nav.menu = Some(index);
                                cx.notify();
                            }
                        }))
                        .when(cursor == index, |d| {
                            // The current destination owns the recessed key.
                            // The keyboard cursor can move independently.
                            d.aria_active_descendant().child(canvas(
                                |_, _, _| (),
                                move |bounds, _, w, _| {
                                    if w.last_input_was_keyboard() {
                                        w.paint_quad(gpui::outline(bounds, rgb(p.focus_ring), Default::default())
                                            .corner_radii(px(10.)));
                                    }
                                },
                            ).absolute().inset_0())
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            s.navigate_library(target, w, cx);
                        }))
                        .child(motion.wrap(content)),
                );
            }
            panel = panel.child(line);
        }
        Some(
            div()
                .id("library:menu:outside")
                .absolute()
                .top(px(self.content_top))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .on_click(cx.listener(|s, _, w, cx| {
                    cx.stop_propagation();
                    s.toggle_navigation(w, cx);
                }))
                .child(panel.with_spring("library:menu:appear",
                    SpringAnimation::new(SpringConfig::new(515., 45., 1.)).to(1.).from(0.)
                        .playback(if self.reduced { SpringPlayback::Completed } else { SpringPlayback::Running }),
                    |menu, t| menu.opacity(t.clamp(0., 1.)).top(px(6. * t.clamp(0., 1.)))))
                .into_any_element(),
        )
    }
}

struct SongCache {
    stamp: (u64, usize, usize, u64),
    rows: Arc<Vec<Song>>,
}
impl Navigation {
    pub(super) fn dismiss_menu(&mut self) {
        self.menu = None;
        self.return_focus = None;
    }

    pub(super) fn release_unused_rows(&mut self) {
        if !self.songs {
            self.cache = None;
        }
    }

    fn reset(&mut self) {
        self.cache = None;
        self.scroll = Default::default();
    }
}
fn matches_query(query: &str, title: &str, artist: &str, album: &str) -> bool {
    query.is_empty()
        || [title, artist, album]
            .into_iter()
            .any(|field| field.to_lowercase().contains(query))
}
impl AppState {
    fn song_rows(&mut self) -> Arc<Vec<Song>> {
        let stamp = (
            self.album_info_revision(),
            self.tracks.len(),
            self.saved_online().len(),
            self.studio.recording_revision(),
        );
        if let Some(cache) = &self.library_nav.cache
            && cache.stamp == stamp
        {
            return cache.rows.clone();
        }
        let mut rows = Vec::new();
        let query = &self.library_nav.query;
        let filter = self.library_nav.filter;
        if filter != SongFilter::Online {
            rows.extend(
                self.tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| matches_query(query, &t.title, &t.artist, &t.album))
                    .map(|(i, _)| Song::File(i)),
            );
        }
        if filter != SongFilter::Local {
            for (i, t) in self.saved_online().iter().enumerate() {
                // A downloaded version is already in the file list. In the online
                // filter keep its original identity so playback follows user policy.
                if filter == SongFilter::All && self.linked_download(t).is_some() {
                    continue;
                }
                if matches_query(query, &t.title, &t.artist, &t.album) {
                    rows.push(Song::Stream(i))
                }
            }
        }
        if filter == SongFilter::All {
            rows = self.choose_indexed_recordings(rows);
        }
        let rows = Arc::new(rows);
        self.library_nav.cache = Some(SongCache {
            stamp,
            rows: rows.clone(),
        });
        rows
    }
    fn song_track(&self, song: Song) -> Option<QueueTrack> {
        match song {
            Song::File(i) => self
                .tracks
                .get(i)
                .map(|t| QueueTrack::Local(t.path.clone(), t.cue_start)),
            Song::Stream(i) => self.saved_online().get(i).cloned().map(QueueTrack::Online),
        }
    }
    fn play_songs(&mut self, start: usize, cx: &mut Context<Self>) {
        let rows = self.song_rows();
        let mut tracks = Vec::new();
        for &song in rows.iter().skip(start) {
            let Some(track) = self.song_track(song) else {
                continue;
            };
            if let QueueTrack::Online(t) = &track
                && !self.sources.selection.added.contains(&t.provider)
                && self.linked_download(t).is_none()
            {
                continue;
            }
            tracks.push(track);
        }
        if tracks.is_empty() {
            self.show_toast(
                phrase("没有可播放的歌曲，请检查音乐源或曲库目录", "No playable songs. Check your sources and library folders."),
                self.palette().text_muted,
                cx,
            );
        } else {
            self.play_history_queue(tracks, cx);
        }
    }
    pub(super) fn render_all_songs(
        &mut self,
        w: f32,
        h: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        if self.library_nav.input.is_none() {
            let owner = cx.entity().downgrade();
            self.library_nav.input = Some(cx.new(|cx| {
                let mut input = forma_ui::SearchInput::new(
                    "library:query".into(),
                    phrase("搜索歌名、艺术家或专辑", "Song, artist or album"),
                    p,
                    cx,
                );
                input.set_on_change(move |q, _, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        s.library_nav.query = q.trim().to_lowercase();
                        s.library_nav.reset();
                        cx.notify();
                    });
                });
                input
            }));
        }
        let input = self.library_nav.input.clone().unwrap();
        let search_width = if w < 555. {
            (w - 40.).clamp(160., 300.)
        } else {
            (w - 315.).clamp(160., 300.)
        };
        input.update(cx, |input, cx| {
            input.set_palette(p, cx);
            input.set_surface(self.surfaces.get(SurfaceTarget::Library), self.reduced, cx);
            input.set_placeholder(phrase("搜索歌名、艺术家或专辑", "Song, artist or album"), cx);
            input.set_width(search_width, cx);
        });
        let rows = self.song_rows();
        let count = rows.len();
        let mut filters = div().flex().items_center().gap(px(6.)).flex_none();
        for (filter, label) in [
            (SongFilter::All, phrase("全部", "All")),
            (SongFilter::Local, phrase("本地", "Local")),
            (SongFilter::Online, phrase("在线收藏", "Saved online")),
        ] {
            filters = filters.child(
                Button::new(
                    ElementId::named_usize("songs:filter", filter as usize),
                    label,
                )
                .variant(if filter == self.library_nav.filter {
                    ButtonVariant::Tinted
                } else {
                    ButtonVariant::Ghost
                })
                .selected(filter == self.library_nav.filter)
                .on_click(cx.listener(move |s, _, _, cx| {
                    cx.stop_propagation();
                    s.library_nav.filter = filter;
                    s.library_nav.reset();
                    cx.notify();
                }))
                .into_animated_element(p, self.metrics(), self.reduced),
            );
        }
        let padding = if w > 700. { 24. } else { 14. };
        let columns = Columns::new(w - padding * 2., count);
        let now = self.current_online_song();
        let list = uniform_list(
            "library:tracks",
            count,
            cx.processor(move |s, visible: Range<usize>, _, cx| {
                visible
                    .filter_map(|idx| {
                        let item = *rows.get(idx)?;
                        s.song_line(item, idx, columns, now.as_ref(), cx)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.library_nav.scroll)
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .flex_1()
        .min_h_0()
        .w_full();
        div()
            .w(px(w))
            .h(px(h))
            .flex()
            .flex_col()
            .p(px(padding))
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_none()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child(
                                Button::new("songs:back".into(), phrase("返回音乐库", "Back to library"))
                                    .with_icon(IconSource::builtin(IconKind::ChevronLeft), 15.)
                                    .square(true)
                                    .variant(ButtonVariant::Ghost)
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        cx.stop_propagation();
                                        s.navigate_library(Albums, w, cx);
                                    }))
                                    .into_animated_element(p, self.metrics(), self.reduced),
                            )
                            .child(phrase("全部歌曲", "All songs"))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(p.text_muted))
                                    .child(crate::i18n::tracks(count)),
                            ),
                    )
                    .child(
                        Button::new("songs:play".into(), phrase("播放全部", "Play all"))
                            .disabled(count == 0)
                            .variant(ButtonVariant::Primary)
                            .leading_icon(IconSource::builtin(IconKind::Play), 13.)
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.play_songs(0, cx);
                            }))
                            .into_animated_element(p, self.metrics(), self.reduced),
                    ),
            )
            .child(
                div()
                    .flex()
                    .when(w < 555., |d| d.flex_col())
                    .gap(px(8.))
                    .justify_between()
                    .flex_none()
                    .child(filters)
                    .child(div().w(px(search_width)).max_w_full().child(input)),
            )
            .when(count > 0 && columns.album > 0. && h >= 400., |d| {
                d.child(columns.header(p))
            })
            .when(count == 0, |d| {
                d.child(
                    div()
                        .py(px(30.))
                        .text_color(rgb(p.text_muted))
                        .text_size(px(13.))
                        .child(if self.library_nav.query.is_empty() {
                            phrase("添加曲库文件夹或收藏在线歌曲后，就能在这里播放。", "Add a music folder or save an online song to play it here.")
                        } else {
                            phrase("没有匹配的歌曲。", "No matching songs.")
                        }),
                )
            })
            .child(list)
            .into_any_element()
    }
}

#[test]
fn navigation_menu_keeps_every_destination_reachable() {
    assert_eq!(LINKS.len() % COLUMNS, 0);
    for (n, item) in LINKS.iter().enumerate() {
        assert!(
            LINKS[..n]
                .iter()
                .all(|other| other.0 != item.0 && other.2 != item.2)
        );
    }
}

#[cfg(windows)]
#[gpui::test]
fn all_songs_obeys_recording_preferences_filters_and_rebuilds(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    state.update(cx, |s, cx| {
        s.scan_rx = None;
        let mut t = super::native_preview::demo_track();
        t.path = dir.path().join("one.flac");
        t.title = "Misty".into();
        t.artist = "Forma".into();
        t.duration = 180.;
        s.tracks = vec![t];
        s.rebuild_local_shelves();
        let online = crate::catalog::fixture("netease", "121", "Misty", "Forma", 180.);
        s.toggle_saved_song(online.clone(), cx);
        let rows = s.song_rows();
        assert_eq!(rows.as_slice(), [Song::File(0)]);
        assert!(Arc::ptr_eq(&rows, &s.song_rows()));
        s.toggle_preferred_version(QueueTrack::Online(online.clone()), cx);
        assert_eq!(s.song_rows().as_slice(), [Song::Stream(0)]);
        s.toggle_recording_split(&QueueTrack::Online(online), cx);
        assert_eq!(s.song_rows().len(), 2);
        s.library_nav.filter = SongFilter::Local;
        s.library_nav.query = "mist".into();
        s.library_nav.reset();
        assert_eq!(s.song_rows().as_slice(), [Song::File(0)]);
        s.tracks[0].title = "晴日".into();
        s.rebuild_local_shelves();
        assert!(s.song_rows().is_empty());
        s.library_nav.filter = SongFilter::Online;
        s.library_nav.reset();
        assert_eq!(s.song_rows().as_slice(), [Song::Stream(0)]);
    });
}

#[cfg(windows)]
#[gpui::test]
fn indexed_song_groups_match_album_choices_without_cloning_the_full_catalogue(cx:&mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let state = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    state.update(cx, |s,cx| {
        s.scan_rx = None;
        s.tracks = (0..180).map(|i|{
            let mut t=super::native_preview::demo_track();
            t.title=format!("Echo {}",i/4);
            t.path=dir.path().join(format!("{}.flac",i/2));
            t.cue_start=Some((i%2) as f64*180.);
            t.duration=match i%4 { 0=>180.,1=>180.,2=>181.,_=>184. };
            t
        }).collect();
        s.rebuild_local_shelves();
        let stream=crate::catalog::fixture("netease","44","Echo 4","Forma",180.);
        s.toggle_saved_song(stream.clone(),cx);
        for split in [false,true] {
            if split { s.toggle_recording_split(&QueueTrack::Online(stream.clone()),cx); }
            let full=s.tracks.iter().enumerate().map(|(i,t)|crate::state::studio::Pick::from_local(i,t))
                .chain(s.saved_online().iter().map(crate::state::studio::Pick::from_online));
            let (chosen,_)=s.group_recordings(full);
            let expected: Vec<_>=chosen.iter().map(|p|p.local.map(Song::File).unwrap_or(Song::Stream(0))).collect();
            assert_eq!(s.song_rows().as_slice(),expected);
        }
    });
}

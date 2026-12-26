//! Library-wide sound atlas. The camera, playback queue and world layout
//! have independent lifetimes. Playing a song must never shuffle the map.
use forma_ui::{ControlFeedback as _, ReliefKind, ReliefMotion};
use crate::i18n::text as t;
use super::*;
use crate::sonic::Profile;
use chart::{Drag, View};
use controls::MapTool;
use material::Sheet;
use world::{Pt, World};
mod camera;
mod chart;
mod controls;
#[cfg(all(windows, test))]
pub(super) mod input_test;
mod material;
mod layers;
mod playlists;
mod motion;
mod online;
mod names;
#[cfg(windows)]
mod native;
mod search;
pub(in crate::hub) mod tags;
mod filters;
pub(in crate::hub) mod recommend;
mod terrain;
mod world;

#[derive(Default)]
pub(crate) struct Atlas {
    pub(crate) open: bool,
    cloud: Option<std::sync::Arc<online::Cloud>>,
    choice: Vec<usize>,
    catalog: bool,
    selection_only: bool,
    search: search::SearchState,
    tags: tags::Library,
    pub(in crate::hub) tag_revision: u64,
    filters: filters::Filters,
    tagging: Option<filters::TagEditor>,
    recommendations: Option<recommend::Panel>,
    names: names::Names,
    naming: Option<names::Editor>,
    motion: motion::Motion,
    history: camera::History,
    hover: Option<usize>,
    pack: Option<(usize, usize)>,
    over: Option<usize>,
    drag: Option<Drag>,
    origin: Rc<Cell<Pt>>,
    #[cfg(test)]
    dimensions: Cell<Pt>,
    view: View,
    flight: Option<camera::Flight>,
    sheet: Option<Rc<Sheet>>,
    retired: Vec<std::sync::Arc<gpui::RenderImage>>,
    layers: layers::Layers,
    #[cfg(windows)]
    gpu: Rc<native::Renderer>,
    #[cfg(windows)]
    software: bool,
    working: bool,
    rebuild: bool,
    ticket: Rc<()>,
    locating: Option<usize>,
    select_box: bool,
}

impl Atlas {
    pub(crate) fn local_visible(&self) -> bool {
        self.open && self.cloud.is_none()
    }

    pub(crate) fn reset_library(&mut self) {
        self.retire_layers();
        let retired = std::mem::take(&mut self.retired);
        *self = Self {
            open: self.open,
            tag_revision: self.tag_revision.wrapping_add(1),
            motion: std::mem::take(&mut self.motion),
            #[cfg(windows)]
            software: self.software,
            retired,
            ..Default::default()
        };
    }
    fn exploring(&self) -> bool {
        self.view.zoom > 1.01 || self.flight.is_some() || !self.choice.is_empty()
    }
    pub(super) fn back(&mut self) -> bool {
        if self.tagging.take().is_some() {
            return true;
        } else if self.drag.take().is_some() || self.select_box {
            self.select_box = false;
        } else if self.catalog && self.search.clear() {
            return true;
        } else if self.catalog {
            self.catalog = false;
            self.recommendations = None;
            self.selection_only = false;
        } else if !self.choice.is_empty() {
            self.choice.clear();
        } else if self.exploring() {
            self.fly(View::default());
        } else if !self.filters.selected.is_empty() {
            self.clear_filters();
        } else {
            return false;
        }
        true
    }
    fn overview(&mut self) {
        self.naming = None;
        self.tagging = None;
        self.recommendations = None;
        self.history = Default::default();
        self.search.clear();
        self.selection_only = false;
        self.flight = None;
        self.view = View::default();
        self.choice.clear();
        self.drag = None;
        self.hover = None;
        self.over = None;
        self.pack = None;
        self.locating = None;
        self.select_box = false;
    }
    fn focus(&mut self, song: usize) {
        self.recommendations = None;
        self.choice.clear();
        self.drag = None;
        self.hover = None;
        self.over = None;
        self.pack = None;
        self.flight = None;
        self.catalog = false;
        self.selection_only = false;
        self.search.clear();
        if let Some((_, xy)) = self.sheet.as_ref().and_then(|s| s.world.locate(song)) {
            let count = self.sheet.as_ref().unwrap().world.count;
            let zoom = (3.8_f32.max((count as f32).sqrt() * 0.75)).min(128.);
            self.fly(View::new(xy, zoom));
            self.locating = None;
        } else {
            self.rebuild = true;
            self.locating = Some(song);
        }
    }
    fn point(&self, pos: gpui::Point<gpui::Pixels>) -> [f32; 2] {
        let [x, y] = self.origin.get();
        [f32::from(pos.x) - x, f32::from(pos.y) - y]
    }
    fn toggle(&mut self, i: usize) {
        if let Some(at) = self.choice.iter().position(|&n| n == i) {
            self.choice.remove(at);
        } else {
            self.choice.push(i);
        }
    }
}

impl AppState {
    #[cfg(test)]
    pub(crate) fn test_atlas_zoom(&mut self, cx: &mut Context<Self>) {
        let map = &self.atlas.sheet.as_ref().unwrap().world;
        assert_eq!(map.count, self.tracks.len());
        assert_eq!(self.atlas.route().len(), map.count);
        let (k, r) = map
            .regions
            .iter()
            .enumerate()
            .max_by_key(|(_, r)| r.members.len())
            .unwrap();
        let songs = r.members.clone();
        self.atlas.enter_region(k);
        self.atlas.advance(true);
        assert_eq!(self.atlas.route(), songs);
        cx.notify();
    }
    pub(crate) fn open_atlas(&mut self, cx: &mut Context<Self>) {
        self.library_nav.songs = false;
        self.hub_album = None;
        self.hub_playlist = None;
        self.hub_detail_closing = false;
        self.pl_mix.jump_to(0.);
        self.atlas.overview();
        #[cfg(windows)]
        {
            self.atlas.software = std::env::var_os("FORMA_CPU_MATERIAL").is_some();
        }
        self.atlas.open = true;
        self.atlas.catalog = false;
        self.open_canvas_page(1, cx);
        if self.atlas.cloud.is_some() || (self.tracks.is_empty() && self.has_online_points()){
            self.switch_atlas_layer(true,cx);
        }else{
            self.prepare_tag_map();
            self.prepare_atlas(cx);
        }
        cx.notify();
    }

    pub(super) fn radio_from_track(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.tracks.len() {
            return;
        }
        if self.sonic.profile(i).is_none() || self.sonic.indices().len() < 2 {
            if self.atlas.cloud.is_some() {
                self.atlas.reset_library();
            } else if !self.atlas.filters.includes(i) {
                self.atlas.clear_filters();
            }
            self.analyze_tracks(&[i], cx);
            self.open_atlas(cx);
            self.atlas.focus(i);
            self.atlas.choice = vec![i];
            self.show_toast(
                t("声音分析完成后，可在地图下方启动私人电台", "Start your radio below the map once analysis finishes"),
                self.palette().accent,
                cx,
            );
            return;
        }
        self.start_radio(i, &[], cx);
    }

    pub(super) fn close_atlas(&mut self, cx: &mut Context<Self>) {
        self.atlas.naming = None;
        self.atlas.tagging = None;
        self.atlas.recommendations = None;
        self.atlas.open = false;
        self.atlas.drag = None;
        self.atlas.flight = None;
        self.atlas.search.clear();
        self.hub_focus_pending = true;
        cx.notify();
    }

    fn atlas_current(&self) -> Option<usize> {
        self.layer_current(&self.atlas)
    }

    fn layer_current(&self, layer: &Atlas) -> Option<usize> {
        if let Some(cloud)=&layer.cloud{
            let now=self.now_online.as_ref()?;
            return cloud.songs.iter().position(|s|Some(&s.provider)==now.provider.as_ref() && Some(&s.id)==now.id.as_ref());
        }
        self.selected.filter(|&i| {
            self.now_online.is_none() && self.pending_online.is_none() && i < self.tracks.len()
        })
    }

    fn locate_atlas_song(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.atlas_count() {
            return;
        }
        if self.atlas.cloud.is_none() && !self.atlas.filters.tagged && self.sonic.profile(i).is_none() {
            self.analyze_tracks(&[i], cx);
            if self.sonic.paused() {
                self.show_toast(t("恢复分析后将定位这首歌", "The track will be located when analysis resumes"), self.palette().accent, cx);
            }
        }
        self.atlas.focus(i);
        self.atlas.choice = vec![i];
        self.hub_focus_pending = true;
        cx.notify();
    }
    fn atlas_preview(&mut self, i: usize, cx: &mut Context<Self>) {
        if (self.atlas.cloud.is_some() || self.is_map_preview(i))
            && self.atlas_current() == Some(i)
            && self.snapshot_matches_track(&self.snap)
        {
            self.toggle_play_in(false, cx);
        } else {
            if self.atlas.cloud.is_some(){self.online_map_route(self.online_route(&[i]),false,cx);}else{self.start_map_route(&[i], cx);}
        }
    }

    fn atlas_pick(&mut self, i: usize, add: bool, cx: &mut Context<Self>) {
        if i >= self.atlas_count() {
            return;
        }
        if add {
            self.atlas.toggle(i);
        } else {
            self.atlas.choice = vec![i];

            self.atlas_preview(i, cx);
        }
        if self.atlas.cloud.is_none() && !self.atlas.filters.tagged && self.sonic.profile(i).is_none() {
            self.atlas.rebuild = true;
            self.analyze_tracks(&[i], cx);
        }
        cx.notify();
    }

    fn atlas_button(
        &self,
        id: &'static str,
        text: impl Into<String>,
        variant: ButtonVariant,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> AnyElement {
        let main = id == "atlas:radio";
        let nav_label = match id {
            "atlas:prev-name" => Some(t("上一个片区", "Previous district")),
            "atlas:next-name" => Some(t("下一个片区", "Next district")),
            _ => None,
        };
        let text = text.into();
        let icon = match id {
            "atlas:back" => Some(IconKind::ChevronLeft),
            "atlas:list" if self.atlas.catalog => Some(IconKind::Close),
            "atlas:list" => Some(IconKind::Search),
            "atlas:locate" => Some(IconKind::Disc),
            "atlas:station" => Some(IconKind::WaveScan),
            "atlas:refresh" => Some(IconKind::Refresh),
            "atlas:radio" if text == t("暂停", "Pause") => Some(IconKind::Pause),
            "atlas:radio" => Some(IconKind::Play),
            "atlas:queue" => Some(IconKind::Plus),
            _ => None,
        };
        let mut button = Button::new(id.into(), text).variant(variant);
        if nav_label.is_some() {
            let kind = if id == "atlas:prev-name" {
                IconKind::ChevronLeft
            } else {
                IconKind::ChevronRight
            };
            button = button.with_icon(IconSource::builtin(kind), 18.).square(true);
        }
        if let Some(icon) = icon {
            button = button.leading_icon(IconSource::builtin(icon), if main { 14. } else { 13. });
        }
        button
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                action(this, window, cx);
                cx.notify();
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .when_some(nav_label, |b, label| b.aria_label(label))
            .flex_none()
            .h(px(if main { 33. } else { 29. }))
            .px(px(match (main, crate::i18n::wide()) {
                (true, true) => 11.,
                (true, false) => 16.,
                (false, true) => 6.,
                (false, false) => 8.,
            }))
            .py_0()
            .when(nav_label.is_some(), |b| b.w(px(26.)).px(px(0.)))
            .text_size(px(if main { 13. } else { 12. }))
            .when(main, |b| b.font_weight(FontWeight::SEMIBOLD))
            .into_any_element()
    }

    fn atlas_artwork(&self, i: usize, side: f32) -> AnyElement {
        let cover = self.atlas_cover(i);
        if let Some(cloud) = &self.atlas.cloud {
            if let Some(song) = cloud.songs.get(i).filter(|_| cover.is_none()) {
                let glass = super::Sleeve::new(&song.album, &song.title, self.palette().is_dark());
                return Self::glass_cover(glass, side).into_any_element();
            }
            return Self::collection_artwork(cover, side, self.palette());
        }
        self.shelf_sleeve(cover, Some(i), side)
    }

    fn atlas_list(
        &self,
        results: Option<Rc<Vec<usize>>>,
        selecting: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let roomy = self.vw > 920. && self.vh > 575.;
        let sheet = self.atlas.sheet.clone();
        let region = self.atlas.region();
        let searching = results.is_some();
        let picks = self.atlas.recommendations.as_ref().map(|p| p.songs.clone());
        let recommending = picks.is_some();
        let scoped = self.atlas.filters.scope.clone();
        let all = region.is_none() || searching || selecting || recommending;
        let count = if let Some(matches) = &results {
            matches.len()
        } else if let Some(songs) = &picks {
            songs.len()
        } else if selecting {
            self.atlas.choice.len()
        } else {
            region.map_or(self.atlas.filters.count(self.atlas_count()), |r| {
                sheet.as_ref().unwrap().world.regions[r].members.len()
            })
        };
        if count == 0 {
            return div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .text_color(rgb(p.text_muted))
                .child(if recommending { t("没有更多歌曲", "No other tracks") } else { t("没有匹配的歌曲", "No matching songs") })
                .into_any_element();
        }
        let id = if searching {
            ElementId::named_usize("atlas:matches", self.atlas.search.revision)
        } else if recommending {
            "atlas:recommendations".into()
        } else if selecting {
            "atlas:selection".into()
        } else if let Some(k) = region {
            ElementId::named_usize("atlas:region", k)
        } else {
            "atlas:tracks".into()
        };
        let list = uniform_list(
            id,
            count,
            cx.processor(move |this, visible: Range<usize>, _, cx| {
                visible
                    .filter_map(|row| {
                        let i = if let Some(hits) = &results {
                            *hits.get(row)?
                        } else if let Some(songs) = &picks {
                            *songs.get(row)?
                        } else if selecting {
                            *this.atlas.choice.get(row)?
                        } else if let Some(k) = region {
                            *sheet.as_ref()?.world.regions.get(k)?.members.get(row)?
                        } else if let Some(scope) = &scoped {
                            *scope.get(row)?
                        } else {
                            row
                        };
                        let track = this.atlas_label(i)?;
                        let selected = this.atlas.choice.contains(&i);
                        let focused = searching && this.atlas.search.target() == Some(i);
                        let active = this.atlas_current() == Some(i);
                        let status = if let Some(name) = sheet.as_ref().and_then(|p| {
                            p.world
                                .locate(i)
                                .map(|(k, _)| this.atlas.names.title(&p.world.regions[k]))
                        }) {
                            if let Some(cloud)=&this.atlas.cloud{crate::catalog::short(&cloud.songs[i].provider)}else{this.radio_reason(i).unwrap_or(name)}
                        } else if this.atlas.cloud.is_some() { t("在线", "Online") } else if this.sonic.profile(i).is_some() {
                            t("已分析", "Analyzed")
                        } else if this.sonic.is_failed(i) {
                            t("分析失败 · 点选重试", "Analysis failed · Click to retry")
                        } else if this.sonic.unseen(i) {
                            t("未分析", "Not analyzed")
                        } else {
                            t("等待分析", "Waiting for analysis")
                        };
                        let title = track.title.clone();
                        let detail = if let Some(cloud) = &this.atlas.cloud {
                            let tags = cloud.labels(i, 2);
                            if tags.is_empty() { status.to_owned() } else { format!("{tags} · {status}") }
                        } else if let Some(tags) = &this.atlas.filters.index {
                            if let Some(panel) = &this.atlas.recommendations {
                                panel.reason(i, tags, this).unwrap_or_else(|| status.to_string())
                            } else if let Some(first) = tags.row(i).first() {
                                if first.source.is_auto() {
                                    format!("{} · {}", first.source.label(), tags.labels(i, 3))
                                } else {
                                    tags.labels(i, 3)
                                }
                            } else if this.atlas.filters.tagged {
                                t("未标注", "Untagged").to_owned()
                            } else {
                                status.to_string()
                            }
                        } else {
                            status.to_string()
                        };
                        let subtitle = if track.artist.trim().is_empty() {
                            detail.clone()
                        } else {
                            format!("{detail} · {}", track.artist)
                        };
                        let row_key = song_control_key(i, this.atlas.cloud.as_ref().map(|cloud| &cloud.songs[i]));
                        let toggle = ReliefMotion::default();
                        let toggle_icon = Icon::builtin(
                            if selected { IconKind::Check } else { IconKind::Plus },
                            13.,
                            if selected { p.accent } else { p.text_muted },
                        )
                        .relief(toggle.clone(), p);
                        Some(
                            div()
                                .id(ElementId::NamedInteger("atlas:song".into(), row_key))
                                .role(gpui::Role::Button)
                                .aria_label(if searching || recommending {
                                    crate::ui_format!("定位 {title}，{detail}", "Locate {title}, {detail}")
                                } else {
                                    crate::ui_format!("试听 {title}，{detail}", "Preview {title}, {detail}")
                                })
                                .tab_index(0)
                                .cursor_pointer()
                                .h(px(if roomy { 54. } else { 44. }))
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(9.))
                                .px(px(7.))
                                .rounded(px(12.))
                                .aria_selected(selected)
                                .when(focused, |d| d.bg(color_alpha(p.accent, 18)))
                                .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                                .feedback_radius(p.accent, selected, this.reduced, 12.)
                                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                                    if this.atlas.drag.is_some() {
                                        return;
                                    }
                                    let target = if *inside {
                                        Some(i)
                                    } else if this.atlas.hover == Some(i) {
                                        None
                                    } else {
                                        return;
                                    };
                                    if this.atlas.hover != target {
                                        this.atlas.hover = target;
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    let add = ev.modifiers().control || ev.modifiers().shift;
                                    if add {
                                        this.atlas_pick(i, true, cx);
                                    } else if searching || recommending {
                                        this.locate_atlas_song(i, cx);
                                    } else if selecting {
                                        this.atlas_preview(i, cx);
                                    } else {
                                        this.atlas_pick(i, false, cx);
                                        this.locate_atlas_song(i, cx);
                                    }
                                }))
                                .when(roomy && !all, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .font_family("Consolas")
                                            .w(px(if count > 999 {
                                                32.
                                            } else if count > 99 {
                                                24.
                                            } else {
                                                17.
                                            }))
                                            .text_size(px(11.))
                                            .text_color(color_alpha(p.text, 117))
                                            .child(format!("{:02}", row + 1)),
                                    )
                                })
                                .child(this.atlas_artwork(i, if roomy { 36. } else { 31. }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(if roomy { 14. } else { 13. }))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(if active || focused || this.atlas.hover == Some(i) {
                                                    p.accent
                                                } else {
                                                    p.text
                                                }))
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.))
                                                .text_color(rgb(p.text_muted))
                                                .child(subtitle),
                                        ),
                                )
                                .when(this.atlas.cloud.is_none(), |d| {
                                    let tag = ReliefMotion::default();
                                    let icon = Icon::builtin(IconKind::Tag, 13., p.text_muted)
                                        .relief(tag.clone(), p);
                                    d.child(
                                        div()
                                            .id(ElementId::NamedInteger("atlas:tag-song".into(), row_key))
                                            .relative()
                                            .cursor_pointer().role(gpui::Role::Button).tab_index(0)
                                            .aria_label(t("编辑这首歌的标签", "Edit track tags"))
                                            .size(px(24.)).flex_none().flex().items_center().justify_center()
                                            .rounded_full().block_mouse_except_scroll()
                                            .focus_visible(move |b| b.bg(rgb(p.focus_ring).opacity(0.15)))
                                            .relief_feedback(p, false, this.reduced, ReliefKind::Inscription, tag.clone())
                                            .on_click(cx.listener(move |s, _, w, cx| {
                                                cx.stop_propagation();
                                                s.edit_track_tags(i, w, cx);
                                            }))
                                            .child(tag.wrap(icon.into_element())),
                                    )
                                })
                                .child(
                                    div()
                                        .id(ElementId::NamedInteger("atlas:toggle".into(), row_key))
                                        .relative()
                                        .cursor_pointer()
                                        .role(gpui::Role::Button)
                                        .aria_label(if selected {
                                            t("取消选择", "Deselect")
                                        } else {
                                            t("添加到选区", "Add to selection")
                                        })
                                        .size(px(24.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .tab_index(0)
                                        .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                                        .block_mouse_except_scroll()
                                        .focus_visible(move |d| d.bg(rgb(p.focus_ring).opacity(0.15)))
                                        .relief_feedback(p, selected, this.reduced, ReliefKind::Inscription, toggle.clone())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.atlas_pick(i, true, cx)
                                        }))
                                        .child(toggle.wrap(toggle_icon.into_element())),
                                )
                                .into_any_element(),
                        )
                    })
                    .collect()
            }),
        )
        .when(searching, |list| {
            list.track_scroll(&self.atlas.search.scroll)
        })
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .flex_1()
        .min_h_0()
        .w_full();
        list.into_any_element()
    }
}

impl AppState {
    pub(super) fn render_atlas(
        &mut self,
        w: f32,
        h: f32,
        page: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use ButtonVariant::{Ghost, Primary, Secondary, Tinted};
        if self.atlas.open {
            self.prepare_tag_map();
            self.map_snapshot(cx);
        }
        if self.atlas.choice.is_empty() {
            self.atlas.selection_only = false;
        }
        self.atlas.advance(self.reduced);
        let p = self.palette();
        let compact = h < 390. || w < if crate::i18n::wide() { 900. } else { 745. };
        let pad = if compact { 10. } else { 15. };
        let gap = if compact { 5. } else { 11. };
        let header_h = if compact { 32. } else { 39. };
        let footer_h = if compact { 36. } else { 44. };
        let cloud=self.atlas.cloud.is_some();
        let count=self.atlas_count();
        let scoped = self.atlas.filters.count(count);
        let tagged = !cloud && self.atlas.filters.tagged;
        let (ready, failed) = if cloud { (count, 0) } else { self.atlas_analysis_counts() };
        let paused=!cloud&&self.sonic.paused();
        let busy = !cloud && (self.sonic.pending() > 0 || self.sonic.classifying());
        let radio = self.radio_active();
        let current = self.atlas_current();
        let zones = self
            .atlas
            .sheet
            .as_ref()
            .map_or(0, |p| p.world.regions.len());
        let mapped = self.atlas.sheet.as_ref().map_or(0, |p| p.world.count);
        let mut summary = if let Some(remote) = &self.atlas.cloud {
            let marked = remote.tagged_count();
            if marked > 0 {
                crate::ui_format!("已有标签 {marked} / {count}", "Tagged {marked} / {count}")
            } else {
                crate::ui_format!("在线 · {} · 按歌手和来源分区", "Online · {} by artist and source", crate::i18n::tracks(count))
            }
        } else if tagged {
            let scope = crate::i18n::tracks(scoped);
            if self.atlas.filters.selected.is_empty() {
                let tags = self.atlas.filters.index.as_ref().expect("local tag view");
                let marked = count.saturating_sub(tags.untagged);
                let auto = marked.saturating_sub(tags.manual_count());
                if busy && !paused && ready < scoped {
                    crate::ui_format!("正在分类 {ready} / {count}", "Classifying {ready} / {count}")
                } else if self.sonic.classifying() && !paused {
                    let done = self.sonic.classified();
                    crate::ui_format!("正在识别曲风 {done} / {count}", "Recognizing styles {done} / {count}")
                } else if auto > 0 && tags.has_auto() {
                    crate::ui_format!("已有标签 {marked} / {count} · 自动补充 {auto}", "Tagged {marked} / {count} · {auto} automatic")
                } else {
                    crate::ui_format!("已有标签 {marked} / {count}", "Tagged {marked} / {count}")
                }
            } else {
                crate::ui_format!("筛选 · {scope}", "Filtered · {scope}")
            }
        }else if ready == scoped && zones > 0 {
            let regions = crate::i18n::units(zones, "个片区", "region");
            format!("{regions}  ·  {}", crate::i18n::tracks(mapped))
        } else {
            crate::ui_format!("已分析 {ready} / {scoped}", "Analyzed {ready} / {scoped}")
        };
        if let Some(r) = self
            .atlas
            .region()
            .and_then(|k| self.atlas.sheet.as_ref()?.world.regions.get(k))
        {
            summary = if let Some(bpm) = r.bpm.filter(|_| !compact) {
                crate::ui_format!(
                    "{}  /  {}  ·  中位节拍 {bpm} BPM", "{}  /  {}  ·  Median {bpm} BPM",
                    self.atlas.names.title(r),
                    crate::i18n::tracks(r.members.len())
                )
            } else {
                format!("{}  ·  {}", self.atlas.names.title(r), crate::i18n::tracks(r.members.len()))
            };
        }
        if !cloud && self.sonic.style_fallback() && !compact {
            summary.push_str(t(" · 曲风模型不可用", " · Style model unavailable"));
        }
        if paused {
            summary.push_str(t(" · 已暂停", " · Paused"));
        }
        if failed > 0 {
            summary.push_str(&crate::ui_format!(" · {failed} 失败", " · {failed} failed"));
        }
        let layers = cloud || !self.sources.selection.added.is_empty();
        let redraw = !cloud
            && mapped > 0
            && self.atlas.exploring()
            && ((!tagged && mapped < ready)
                || self.atlas.sheet.as_ref().is_some_and(|p| p.tag_revision != self.atlas.tag_revision));
        let locate = current.filter(|&i| {
            cloud || (self.atlas.filters.includes(i) && (tagged || self.sonic.profile(i).is_some()))
        });
        let more = !cloud && !busy && !paused && ready < scoped;
        let actions = [redraw, locate.is_some(), zones > 0, count > 0, paused || busy || more, radio]
            .into_iter()
            .filter(|&visible| visible)
            .count();
        let icons = controls::icon_actions(w - 2. * pad, compact, crate::i18n::current(), layers, actions);
        let spacing = if compact { 4. } else { 8. };
        // Keep Back outside the scrolling area even during a page transition.
        let heading = div()
            .id("atlas:heading")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .h(px(header_h))
            .flex()
            .items_center()
            .gap(px(spacing))
            .child(
                div()
                    .flex_none()
                    .mr(px(spacing))
                    .text_size(px(if compact { 17.5 } else { 22. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .whitespace_nowrap()
                    .child(t("音乐地图", "Music Map")),
            )
            .when(layers, |d| d.child(self.layer_selector(compact, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(rgb(p.text_muted))
                    .child(summary),
            )
            .when(redraw, |d| {
                d.child(self.atlas_header_action(
                    "atlas:refresh",
                    t("更新地图", "Redraw"),
                    Tinted,
                    icons.then_some(IconKind::MusicMap),
                    |s, _, _| {
                        s.atlas.overview();
                        s.atlas.rebuild = true;
                    },
                    cx,
                ))
            })
            .when_some(locate, |d, i| {
                d.child(self.atlas_header_action(
                    "atlas:locate",
                    if compact && !icons { t("定位", "Locate") } else { t("定位播放", "Now playing") },
                    Ghost,
                    icons.then_some(IconKind::Disc),
                    move |s, _, _| s.atlas.focus(i),
                    cx,
                ))
            })
            .when(zones > 0, |d| {
                d.child(self.atlas_header_action(
                    "atlas:name",
                    t("命名", "Rename"),
                    Ghost,
                    icons.then_some(IconKind::Tag),
                    |s, w, cx| {
                        let k = s.atlas.region().or(s.atlas.over).unwrap_or(0);
                        s.name_district(k, w, cx);
                    },
                    cx,
                ))
            })
            .when(count > 0, |d| {
                d.child(self.atlas_header_action(
                    "atlas:list",
                    if self.atlas.catalog {
                        t("收起列表", "Hide list")
                    } else if compact && !icons {
                        t("找歌", "Find")
                    } else {
                        t("搜索曲库", "Search")
                    },
                    if self.atlas.catalog {
                        Tinted
                    } else {
                        Secondary
                    },
                    icons.then_some(if self.atlas.catalog { IconKind::Close } else { IconKind::Search }),
                    |s, w, cx| {
                        if s.atlas.catalog {
                            s.atlas.catalog = false;
                            s.atlas.recommendations = None;
                            s.atlas.hover = None;
                            s.atlas.search.clear();
                            s.atlas.selection_only = false;
                            s.hub_focus.focus(w, cx);
                        } else {
                            s.focus_atlas_search(w, cx);
                        }
                    },
                    cx,
                ))
            })
            .when(paused || busy, |d| {
                d.child(self.atlas_header_action(
                    "atlas:pause",
                    if paused {
                        t("恢复分析", "Resume")
                    } else {
                        t("暂停分析", "Pause scan")
                    },
                    Secondary,
                    icons.then_some(if paused { IconKind::Play } else { IconKind::Pause }),
                    move |s, _, cx| s.set_analysis_paused(!paused, cx),
                    cx,
                ))
            })
            .when(more, |d| {
                let retry = ready + failed >= scoped;
                d.child(self.atlas_header_action(
                    "atlas:more",
                    if retry {
                        t("重试失败", "Retry")
                    } else {
                        t("继续分析", "Analyze")
                    },
                    Secondary,
                    icons.then_some(if retry { IconKind::Refresh } else { IconKind::WaveScan }),
                    |s, _, cx| s.analyze_map_batch(cx),
                    cx,
                ))
            })
            .when(radio, |d| {
                d.child(self.atlas_header_action(
                    "atlas:restore",
                    if compact && !icons {
                        t("返回队列", "Restore")
                    } else {
                        t("返回原队列", "Restore queue")
                    },
                    Tinted,
                    icons.then_some(IconKind::Queue),
                    |s, _, cx| {
                        s.restore_radio(cx);
                        s.atlas.choice.clear();
                    },
                    cx,
                ))
            });
        let header = div()
            .id("atlas:header")
            .w_full()
            .h(px(header_h))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing))
            .child(heading)
            .child(self.atlas_button(
                "atlas:back",
                if compact || icons { t("返回", "Back") } else { t("返回收藏", "Back to favorites") },
                Ghost,
                |s, _, cx| s.close_atlas(cx),
                cx,
            ));
        let header = if self.atlas.tagging.is_some() {
            self.tag_editor_bar(w - pad * 2., header_h, cx)
        } else if self.naming_district() {
            self.naming_bar(w - pad * 2., header_h, cx)
        } else {
            header.into_any_element()
        };
        let root = div()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .p(px(pad))
            .flex()
            .flex_col()
            .gap(px(gap))
            .opacity(smooth_progress(page, 0.5, 0.86))
            .when(!self.atlas.catalog, |root| {
                root.on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| s.atlas_wheel(e, None, cx)))
            })
            .child(header);
        if count == 0 {
            return root
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .child(Icon::builtin(IconKind::Disc, 32., p.text_muted).into_element())
                        .child(
                            div()
                                .text_color(rgb(p.text))
                                .text_size(px(14.))
                                .child(t("添加本地歌曲，探索声音相近的作品", "Add local music to explore similar sounds")),
                        )
                        .child(self.atlas_button(
                            "atlas:add",
                            t("选择音乐文件夹", "Choose music folder"),
                            Primary,
                            |s, w, cx| s.pick_add_library_folder(w, cx),
                            cx,
                        )),
                )
                .into_any_element();
        }
        let show_strip = !self.naming_district();
        let (root, top) = if show_strip {
            (root.child(self.tag_strip(w - 2. * pad, cx)), header_h + gap + 30.)
        } else {
            (root, header_h)
        };
        self.atlas_body(
            root,
            [w, h],
            [pad, gap, top, footer_h],
            compact,
            current,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext, TestAppContext};

    #[test]
    fn catalog_change_keeps_page_but_never_reuses_track_ids() {
        let mut atlas = Atlas {
            open: true,
            ..Default::default()
        };
        atlas.focus(3);
        atlas.toggle(4);
        atlas.toggle(6);
        atlas.toggle(4);
        assert_eq!(atlas.choice, vec![6]);
        atlas.reset_library();
        assert!(atlas.open);
        assert!(atlas.locating.is_none() && atlas.choice.is_empty());
    }

    #[gpui::test]
    fn empty_atlas_returns_to_collection_then_overview(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        app.update(cx, |s, cx| {
            s.vw = 1200.;
            s.vh = 620.;
            s.hub_tick(0.016, cx);
            s.open_atlas(cx);
            for _ in 0..90 {
                s.hub_tick(1. / 60., cx);
            }
            assert!(s.atlas.open && s.page_owner() == Some(1));
            assert!(s.navigate_back(cx));
            assert!(!s.atlas.open && s.hub_page_open);
            assert!(s.navigate_back(cx));
            assert!(!s.hub_page_open);
        });
    }
}

impl Atlas {
    fn route(&self) -> Vec<usize> {
        if !self.choice.is_empty() {
            return self.choice.clone();
        }
        let Some(p) = &self.sheet else {
            return vec![];
        };
        if let Some(k) = self.region() {
            return p.world.regions[k].members.clone();
        }
        p.world
            .regions
            .iter()
            .flat_map(|r| r.members.iter().copied())
            .collect()
    }
}
// The remaining width depends on the queue, selection and localised action
// captions. Only the final layout knows whether the entire hint will fit.
fn footer_info(info: String, ink: u32) -> impl IntoElement {
    let text: gpui::SharedString = info.replace(['\n', '\r'], " ").into();
    div()
        .id("atlas:status")
        .role(gpui::Role::Status)
        .aria_label(text.clone())
        .flex_1()
        .min_w_0()
        .h(px(18.))
        .child(
            canvas(
                |_, _, _| (),
                move |b, (), w, cx| {
                    if text.is_empty() || b.size.width <= px(0.) {
                        return;
                    }
                    let run = gpui::TextRun {
                        len: text.len(),
                        font: w.text_style().font(),
                        color: rgb(ink).into(),
                        ..Default::default()
                    };
                    let line = w.text_system().shape_line(text, px(12.), &[run], None);
                    if line.width() <= b.size.width {
                        let _ = line.paint(b.origin, b.size.height, gpui::TextAlign::Left, None, w, cx);
                    }
                },
            )
            .size_full(),
        )
}

impl AppState {
    fn play_atlas_route(&mut self, cx: &mut Context<Self>) {
        let set = self.atlas.route();
        let Some(&i) = set.first() else {
            return;
        };
        if set.len() == 1 {
            self.atlas_preview(i, cx);
        } else {
            if self.atlas.cloud.is_some(){self.online_map_route(self.online_route(&set),false,cx);}else{self.start_map_route(&set, cx);}
        }
    }

    fn atlas_body(
        &mut self,
        root: gpui::Div,
        [w, h]: Pt,
        [pad, gap, header, footer]: [f32; 4],
        compact: bool,
        current: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use ButtonVariant::{Ghost, Primary, Tinted};
        let p = self.palette();
        let drawer_progress = self.atlas.motion.drawer.value();
        let drawer_width = if compact {
            (w * 0.36).clamp(187., 237.)
        } else {
            (w * 0.28).clamp(246., 348.)
        };
        let drawer = (drawer_width + gap) * drawer_progress;
        let dims = [
            (w - 2. * pad - drawer).max(1.),
            (h - 2. * pad - header - footer - 2. * gap).max(1.),
        ];
        let field = if let Some(panel) = &self.atlas.recommendations {
            Some(self.atlas_pick_controls(panel, cx))
        } else {
            (self.atlas.catalog || drawer_progress > 0.001)
                .then(|| self.atlas_search_field(drawer_width - 2., cx))
        };
        let region = self
            .atlas
            .region()
            .and_then(|k| self.atlas.sheet.as_ref()?.world.regions.get(k));
        let chart = self.atlas_chart(dims, cx);
        let choice = self.atlas.choice.len();
        let body = div()
            .w_full()
            .h(px(dims[1]))
            .flex_none()
            .relative()
            .overflow_hidden()
            .child(chart)
            .when_some(field, |row, field| {
                let results = self.atlas_search_hits();
                let selecting = self.atlas.selection_only && choice > 0 && results.is_none();
                let headline = if let Some(panel) = &self.atlas.recommendations {
                    crate::ui_format!("{} · 点击定位", "{} · Click to locate", crate::i18n::tracks(panel.songs.len()))
                } else if let Some(matches) = &results {
                    crate::ui_format!("找到 {} 首", "{} found", matches.len())
                } else if selecting {
                    crate::ui_format!("已选 {choice} 首", "{choice} selected")
                } else if let Some(r) = region {
                    format!("{} · {}", self.atlas.names.title(r), crate::i18n::tracks(r.members.len()))
                } else if let Some(scope) = &self.atlas.filters.scope {
                    crate::ui_format!("筛选 · {}", "Filtered · {}", crate::i18n::tracks(scope.len()))
                } else {
                    crate::ui_format!("整座曲库 · {}", "Library · {}", crate::i18n::tracks(self.atlas_count()))
                };
                let list = self.atlas_list(results, selecting, cx);
                row.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(dims[0] + gap))
                        .w(px(drawer_width))
                        .h_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .gap(px(if compact { 2. } else { 6. }))
                        .opacity(smooth_progress(drawer_progress, 0.18, 0.95))
                        .child(field)
                        .when(!compact || dims[1] > 208., |d| {
                            d.child(
                                div()
                                    .pl(px(8.))
                                    .h(px(28.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(p.text))
                                            .child(headline),
                                    )
                                    .when(choice > 0 && self.atlas_search_hits().is_none() && self.atlas.recommendations.is_none(), |d| {
                                        d.child(self.atlas_button(
                                            "atlas:only",
                                            if selecting {
                                                t("返回列表", "Back")
                                            } else {
                                                t("查看已选", "Selected")
                                            },
                                            if selecting { Tinted } else { Ghost },
                                            |s, _, _| {
                                                s.atlas.selection_only = !s.atlas.selection_only
                                            },
                                            cx,
                                        ))
                                    }),
                            )
                        })
                        .child(list),
                )
            });

        let single = self.atlas.choice.last().copied().filter(|_| choice == 1);
        let zoom = self.atlas.view.zoom;
        let hot = self.atlas.spotlight().or(single);
        let info = if let Some(edit) = &self.atlas.tagging {
            let tags = self.atlas_tags();
            let source = tags.row(edit.song).iter().filter(|m| m.source != tags::Source::Personal)
                .map(|m| format!("{} · {}", m.source.label(), tags.tags[m.id].label()))
                .take(3).collect::<Vec<_>>().join("    ");
            let hint = t("逗号分隔 · 最多 8 个 · 仅本地保存", "Separate with commas · 8 max · Local only");
            format!("{hint}    {source}")
        } else if let Some(editor) = &self.atlas.naming {
            let r = &self.atlas.sheet.as_ref().unwrap().world.regions[editor.index];
            crate::ui_format!("{}  ·  {}    回车保存，Esc 取消", "{} · {}   Enter to save, Esc to cancel", self.atlas.names.title(r), crate::i18n::tracks(r.members.len()))
        } else if let Some((_, count)) = self.atlas.pack {
            crate::ui_format!("这里有 {} · 点击放大", "{} · Click to zoom", crate::i18n::tracks(count))
        } else if self.atlas.catalog && self.atlas.search.target().is_some() {
            if compact {
                t("回车定位", "Enter to locate").to_owned()
            } else {
                t("↑ ↓ 选择歌曲    ·    回车定位    ·    Esc 清空", "↑ ↓ Select    ·    Enter to locate    ·    Esc to clear").to_owned()
            }
        } else if let Some(song) = hot.and_then(|i|self.atlas_label(i)) {
            let labels = hot.and_then(|i| {
                if let Some(cloud) = &self.atlas.cloud { return Some(cloud.labels(i, 3)); }
                self.atlas.filters.index.as_ref().map(|tags| {
                    let generated = tags.automatic_labels(i, 2);
                    let known = tags.row(i).iter().filter(|mark| !mark.source.is_auto())
                        .take(2).map(|mark| tags.tags[mark.id].label()).collect::<Vec<_>>().join(" · ");
                    match (known.is_empty(), generated.is_empty()) {
                        (_, true) => known,
                        (true, false) => format!("{} · {generated}", t("自动", "Auto")),
                        (false, false) => format!("{known}   /   {} · {generated}", t("自动", "Auto")),
                    }
                })
            })
                .filter(|s| !s.is_empty()).map(|s| format!(" · {s}")).unwrap_or_default();
            format!("{}  ·  {}{labels}", song.title, song.artist)
        } else if self.atlas.select_box {
            t("拖动框选，按 Ctrl 追加", "Drag to select · Hold Ctrl to add").to_owned()
        } else if choice > 0 {
            if compact {
                String::new()
            } else {
                t("按 Ctrl 增减歌曲", "Ctrl+click to add or remove tracks").to_owned()
            }
        } else if let Some(r) = region {
            if compact {
                format!("{}  ·  {}", self.atlas.names.title(r), crate::i18n::tracks(r.members.len()))
            } else {
                if r.members.len() > 40 {
                    t("点数字放大    ·    拖动平移    ·    Shift 框选", "Click counts to zoom · Drag to pan · Shift to select").to_owned()
                } else {
                    t("点歌试听    ·    拖动平移    ·    Shift 框选", "Click to preview · Drag to pan · Shift to select").to_owned()
                }
            }
        } else if let Some(place) = self
            .atlas
            .over
            .and_then(|i| self.atlas.sheet.as_ref()?.world.regions.get(i))
        {
            let genre = if let Some(count) = place.source_count {
                crate::ui_format!("  ·  {count} 个平台", "  ·  {count} sources")
            } else {
                place.genre.as_ref().map(|g| {
                    let label = if self.atlas.cloud.is_some() {
                        crate::catalog::short(g)
                    } else {
                        self.atlas.filters.index.as_deref()
                            .and_then(|tags| tags.id(g).map(|id| tags.tags[id].label())).unwrap_or(g)
                    };
                    format!("  ·  {label}")
                }).unwrap_or_default()
            };
            crate::ui_format!("{}{genre}  ·  点击进入，右键命名", "{}{genre} · Click to open, right-click to rename", self.atlas.names.title(place))
        } else if zoom == 1. && !self.atlas.catalog {
            if compact {
                t("下滚回首页", "Scroll down for Home").to_owned()
            } else {
                t("点片区探索    ·    下滚回首页    ·    Ctrl+F 找歌", "Click a region · Scroll down for Home · Ctrl+F to search").to_owned()
            }
        } else if compact {
            t("点片区进入", "Click a region").to_owned()
        } else {
            t("点片区探索    ·    滚轮缩放    ·    Ctrl+F 找歌", "Click a region · Scroll to zoom · Ctrl+F to search").to_owned()
        };
        let caption = if choice > 1 {
            if compact { t("播放选区", "Play") } else { t("播放选区", "Play selected") }
        } else if let Some(i) = single {
            if (self.atlas.cloud.is_some() || self.is_map_preview(i))
                && current == Some(i)
                && self.snap.playing
                && self.snapshot_matches_track(&self.snap)
            {
                t("暂停", "Pause")
            } else {
                t("试听", "Preview")
            }
        } else if region.is_some() {
            t("播放片区", "Play region")
        } else {
            t("漫游全图", "Play map")
        };
        let nav = div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(33.))
            .child(self.atlas_nav(false, cx))
            .child(self.atlas_nav(true, cx))
            .child(self.atlas_tool(
                MapTool::Fit,
                true,
                |a| {
                    a.choice.clear();
                    a.select_box = false;
                    a.fly(View::default());
                },
                cx,
            ))
            .when(!(compact && choice > 0), |d| {
                d.child(self.atlas_zoom(false, cx))
                    .child(
                        div()
                            .text_center()
                            .w(px(42.))
                            .flex_none()
                            .font_family("Consolas")
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.text))
                            .child(if zoom >= 100. {
                                format!("{zoom:.0}×")
                            } else {
                                format!("{zoom:.1}×")
                            }),
                    )
                    .child(self.atlas_zoom(true, cx))
            });
        let show_save = self.atlas.cloud.is_none() && self.atlas_can_save_playlist();
        let save = show_save.then(|| self.atlas_save_button(compact || choice > 0 || w < 1120., cx));
        let tools = div()
            .id("atlas:tools")
            .w_full()
            .overflow_x_scroll()
            .h(px(footer))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if compact { 3. } else { 7. }))
            .child(nav)
            .child(self.atlas_tool(
                MapTool::Select,
                true,
                |a| a.select_box = !a.select_box,
                cx,
            ))
            .child(footer_info(info, p.text_muted))
            .when(choice > 0, |d| {
                d.child(self.atlas_button(
                    "atlas:review",
                    if compact && crate::i18n::wide() { format!("✓ {choice}") } else { crate::ui_format!("已选 {choice}", "{choice} selected") },
                    if self.atlas.catalog
                        && self.atlas.selection_only
                        && self.atlas_search_hits().is_none()
                    {
                        Tinted
                    } else {
                        Ghost
                    },
                    |s, w, cx| {
                        let a = &mut s.atlas;
                        a.recommendations = None;
                        let review = !a.catalog || !a.selection_only || a.search.target().is_some();
                        a.search.clear();
                        a.hover = None;
                        a.catalog = true;
                        a.selection_only = review;
                        s.hub_focus.focus(w, cx);
                    },
                    cx,
                ))
                .child(self.atlas_button(
                    "atlas:clear",
                    t("清除", "Clear"),
                    Ghost,
                    |s, _, _| s.atlas.choice.clear(),
                    cx,
                ))
            })
            .when(choice > 0 || region.is_some() && !compact, |d| {
                d.child(self.atlas_button(
                    "atlas:queue",
                    match (self.radio_active(), compact) {
                        (true, true) => t("原队列", "Original"),
                        (true, false) => t("加入原队列", "Add to original queue"),
                        (false, true) => t("队列", "Queue"),
                        (false, false) => t("加入队列", "Add to queue"),
                    },
                    Ghost,
                    |s, _, cx| {
                        if s.atlas.cloud.is_some(){s.online_map_route(s.online_route(&s.atlas.route()),true,cx);}else{s.queue_map_selection(&s.atlas.route(), cx);}
                    },
                    cx,
                ))
            })
            .when(self.atlas.cloud.is_some()&&single.is_some(),|d|d.child(self.atlas_button(
                "atlas:save-cloud",t("收藏", "Like"),Tinted,move |s,_,cx|{
                    if let Some(song)=s.online_route(&[single.unwrap()]).pop(){s.toggle_saved_song(song,cx);}
                },cx)))
            .when(self.atlas.cloud.is_none() && (1..=8).contains(&choice), |d| {
                d.child(self.atlas_button(
                    "atlas:station",
                    if compact { t("电台", "Radio") } else { t("私人电台", "My radio") },
                    Tinted,
                    move |s, _, cx| {
                        if let Some(i) = single {s.radio_from_track(i,cx);}
                        else { s.start_blend(&s.atlas.choice.clone(),cx); }
                    },
                    cx,
                ))
            })
            .when_some(save, |d, button| d.child(button))
            .when(self.atlas.sheet.is_some(), |d| {
                d.child(self.atlas_button(
                    "atlas:radio",
                    caption,
                    Primary,
                    |s, _, cx| s.play_atlas_route(cx),
                    cx,
                ))
            });
        root.child(body.when(self.naming_district(), |d| d.child(div().absolute().inset_0().occlude())))
            .child(tools.when(self.naming_district(), |d| d.relative().child(div().absolute().inset_0().occlude())))
            .into_any_element()
    }
}

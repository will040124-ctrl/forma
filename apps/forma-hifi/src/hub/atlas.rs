//! Library-wide sound atlas. The camera, playback queue and world layout
//! have independent lifetimes. Playing a song must never shuffle the map.
use super::*;
use crate::sonic::Profile;
use chart::{Drag, View};
use material::Sheet;
use world::{Pt, World};
mod camera;
mod chart;
#[cfg(all(windows, test))]
pub(super) mod input_test;
mod material;
mod motion;
mod online;
mod names;
#[cfg(windows)]
mod native;
mod search;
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
    retired: Option<std::sync::Arc<gpui::RenderImage>>,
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
    pub(crate) fn reset_library(&mut self) {
        let retired = self
            .sheet
            .take()
            .and_then(|s| s.print.as_ref().map(|(img, _)| img.clone()))
            .or_else(|| self.retired.take());
        *self = Self {
            open: self.open,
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
        if self.drag.take().is_some() || self.select_box {
            self.select_box = false;
        } else if self.catalog && self.search.clear() {
            return true;
        } else if self.catalog {
            self.catalog = false;
            self.selection_only = false;
        } else if !self.choice.is_empty() {
            self.choice.clear();
        } else if self.exploring() {
            self.fly(View::default());
        } else {
            return false;
        }
        true
    }
    fn overview(&mut self) {
        self.naming = None;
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
        if self.atlas.cloud.is_some() || (self.tracks.is_empty() && !self.online_points().songs.is_empty()){
            self.switch_atlas_layer(true,cx);
        }else{
            self.prepare_atlas(cx);
        }
        cx.notify();
    }

    pub(super) fn radio_from_track(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.tracks.len() {
            return;
        }
        if self.sonic.profile(i).is_none() || self.sonic.indices().len() < 2 {
            self.analyze_tracks(&[i], cx);
            self.open_atlas(cx);
            self.atlas.focus(i);
            self.atlas.choice = vec![i];
            self.show_toast(
                "声音分析完成后，可在地图下方启动私人电台",
                self.palette().accent,
                cx,
            );
            return;
        }
        self.start_radio(i, &[], cx);
    }

    pub(super) fn close_atlas(&mut self, cx: &mut Context<Self>) {
        self.atlas.naming = None;
        self.atlas.open = false;
        self.atlas.drag = None;
        self.atlas.flight = None;
        self.atlas.search.clear();
        self.hub_focus_pending = true;
        cx.notify();
    }

    fn atlas_current(&self) -> Option<usize> {
        if let Some(cloud)=&self.atlas.cloud{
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
        if self.atlas.cloud.is_none() && self.sonic.profile(i).is_none() {
            self.analyze_tracks(&[i], cx);
            if self.sonic.paused() {
                self.show_toast("恢复分析后将定位这首歌", self.palette().accent, cx);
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
        if self.atlas.cloud.is_none() && self.sonic.profile(i).is_none() {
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
        let text = text.into();
        let icon = match id {
            "atlas:back" => Some(IconKind::ChevronLeft),
            "atlas:list" if self.atlas.catalog => Some(IconKind::Close),
            "atlas:list" => Some(IconKind::Search),
            "atlas:locate" => Some(IconKind::Disc),
            "atlas:station" => Some(IconKind::WaveScan),
            "atlas:select" => Some(IconKind::Expand),
            "atlas:refresh" => Some(IconKind::Refresh),
            "atlas:radio" if text == "暂停" => Some(IconKind::Pause),
            "atlas:radio" => Some(IconKind::Play),
            "atlas:queue" => Some(IconKind::Plus),
            _ => None,
        };
        let mut button = Button::new(id.into(), text).variant(variant).pill();
        if let Some(icon) = icon {
            button = button.leading_icon(IconSource::builtin(icon), 12.);
        }
        button
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                action(this, window, cx);
                cx.notify();
            }))
            .into_element(self.palette(), self.metrics())
            .flex_none()
            .h(px(if main { 33. } else { 29. }))
            .px(px(if main { 16. } else { 8. }))
            .py_0()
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
        let all = region.is_none() || searching || selecting;
        let count = if let Some(matches) = &results {
            matches.len()
        } else if selecting {
            self.atlas.choice.len()
        } else {
            region.map_or(self.atlas_count(), |r| {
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
                .child("没有匹配的歌曲")
                .into_any_element();
        }
        let id = if searching {
            ElementId::named_usize("atlas:matches", self.atlas.search.revision)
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
                        } else if selecting {
                            *this.atlas.choice.get(row)?
                        } else if let Some(k) = region {
                            *sheet.as_ref()?.world.regions.get(k)?.members.get(row)?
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
                        } else if this.atlas.cloud.is_some() { "在线" } else if this.sonic.profile(i).is_some() {
                            "已分析"
                        } else if this.sonic.is_failed(i) {
                            "分析失败 · 点选重试"
                        } else if this.sonic.unseen(i) {
                            "未分析"
                        } else {
                            "等待分析"
                        };
                        let title = track.title.clone();
                        let subtitle = if track.artist.trim().is_empty() {
                            status.into()
                        } else {
                            format!("{status} · {}", track.artist)
                        };
                        Some(
                            div()
                                .id(ElementId::named_usize("atlas:song", i))
                                .role(gpui::Role::Button)
                                .aria_label(if searching {
                                    format!("定位 {title}，{status}")
                                } else {
                                    format!("试听 {title}，{status}")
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
                                .when(selected || focused || this.atlas.hover == Some(i), |d| {
                                    d.bg(color_alpha(p.accent, if selected { 30 } else { 18 }))
                                })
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
                                .hover(move |d| d.bg(rgba(p.elevation().well_hover)))
                                .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    let add = ev.modifiers().control || ev.modifiers().shift;
                                    if add {
                                        this.atlas_pick(i, true, cx);
                                    } else if searching {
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
                                                .text_color(rgb(if active || focused {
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
                                .child(
                                    div()
                                        .id(ElementId::named_usize("atlas:toggle", i))
                                        .cursor_pointer()
                                        .role(gpui::Role::Button)
                                        .aria_label(if selected {
                                            "取消选择"
                                        } else {
                                            "添加到选区"
                                        })
                                        .size(px(24.))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .hover(move |d| d.bg(rgba(p.elevation().well_hover)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.atlas_pick(i, true, cx)
                                        }))
                                        .child(
                                            Icon::builtin(
                                                if selected {
                                                    IconKind::Check
                                                } else {
                                                    IconKind::Plus
                                                },
                                                13.,
                                                if selected { p.accent } else { p.text_muted },
                                            )
                                            .into_element(),
                                        ),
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
            self.map_snapshot(cx);
        }
        if self.atlas.choice.is_empty() {
            self.atlas.selection_only = false;
        }
        self.atlas.advance(self.reduced);
        let p = self.palette();
        let compact = h < 390. || w < 745.;
        let pad = if compact { 10. } else { 15. };
        let gap = if compact { 5. } else { 11. };
        let header_h = if compact { 32. } else { 39. };
        let footer_h = if compact { 36. } else { 44. };
        let cloud=self.atlas.cloud.is_some();
        let count=self.atlas_count();
        let ready=if cloud{count}else{self.sonic.indices().len()};
        let paused=!cloud&&self.sonic.paused();
        let busy=!cloud&&self.sonic.pending()>0;
        let failed=if cloud{0}else{self.sonic.failed()};
        let radio = self.radio_active();
        let current = self.atlas_current();
        let zones = self
            .atlas
            .sheet
            .as_ref()
            .map_or(0, |p| p.world.regions.len());
        let mapped = self.atlas.sheet.as_ref().map_or(0, |p| p.world.count);
        let mut summary = if cloud{
            format!("在线 · {count} 首 · 按歌手和来源分区")
        }else if ready == count && zones > 0 {
            format!("{zones} 个片区  ·  {mapped} 首")
        } else {
            format!("已分析 {ready} / {count}")
        };
        if let Some(r) = self
            .atlas
            .region()
            .and_then(|k| self.atlas.sheet.as_ref()?.world.regions.get(k))
        {
            summary = if let Some(bpm) = r.bpm.filter(|_| !compact) {
                format!(
                    "{}  /  {} 首  ·  中位节拍 {bpm} BPM",
                    self.atlas.names.title(r),
                    r.members.len()
                )
            } else {
                format!("{}  ·  {} 首", self.atlas.names.title(r), r.members.len())
            };
        }
        if paused {
            summary.push_str(" · 已暂停");
        }
        if failed > 0 {
            summary.push_str(&format!(" · {failed} 失败"));
        }
        let header = div()
            .w_full()
            .h(px(header_h))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(if compact { 18. } else { 23. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .whitespace_nowrap()
                            .child("音乐地图"),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(rgb(p.text_muted))
                            .child(summary),
                    ),
            )
            .when(cloud || !self.sources.selection.added.is_empty(),|d|d.child(self.atlas_button(
                "atlas:layer",if cloud{"本地图"}else{"在线图"},Tinted,move |s,_,cx|s.switch_atlas_layer(!cloud,cx),cx)))
            .when(cloud&&!compact,|d|d.child(self.atlas_button(
                "atlas:sync","更新",Ghost,|s,_,cx|s.switch_atlas_layer(true,cx),cx)))
            .when(
                mapped > 0 && mapped < ready && self.atlas.exploring(),
                |d| {
                    d.child(self.atlas_button(
                        "atlas:refresh",
                        "更新地图",
                        Tinted,
                        |s, _, _| {
                            s.atlas.overview();
                            s.atlas.rebuild = true;
                        },
                        cx,
                    ))
                },
            )
            .when_some(
                current.filter(|&i| cloud || self.sonic.profile(i).is_some()),
                |d, i| {
                    d.child(self.atlas_button(
                        "atlas:locate",
                        if compact { "定位" } else { "定位播放" },
                        Ghost,
                        move |s, _, _| s.atlas.focus(i),
                        cx,
                    ))
                },
            )
            .when(zones > 0, |d| {
                d.child(self.atlas_button(
                    "atlas:name",
                    "命名",
                    Ghost,
                    |s, w, cx| {
                        let k = s.atlas.region().or(s.atlas.over).unwrap_or(0);
                        s.name_district(k, w, cx);
                    },
                    cx,
                ))
            })
            .when(count > 0, |d| {
                d.child(self.atlas_button(
                    "atlas:list",
                    if self.atlas.catalog {
                        "收起列表"
                    } else if compact {
                        "找歌"
                    } else {
                        "搜索曲库"
                    },
                    if self.atlas.catalog {
                        Tinted
                    } else {
                        Secondary
                    },
                    |s, w, cx| {
                        if s.atlas.catalog {
                            s.atlas.catalog = false;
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
                d.child(self.atlas_button(
                    "atlas:pause",
                    if paused {
                        "恢复分析"
                    } else {
                        "暂停分析"
                    },
                    Secondary,
                    move |s, _, cx| s.set_analysis_paused(!paused, cx),
                    cx,
                ))
            })
            .when(!busy && !paused && ready < count, |d| {
                d.child(self.atlas_button(
                    "atlas:more",
                    if ready + failed < count {
                        "继续分析"
                    } else {
                        "重试失败"
                    },
                    Secondary,
                    |s, _, cx| {
                        let mut batch: Vec<_> = (0..s.tracks.len())
                            .filter(|&i| s.sonic.unseen(i))
                            .take(64)
                            .collect();
                        if batch.is_empty() {
                            batch.extend(
                                (0..s.tracks.len())
                                    .filter(|&i| s.sonic.profile(i).is_none())
                                    .take(64),
                            );
                        }
                        s.analyze_tracks(&batch, cx);
                    },
                    cx,
                ))
            })
            .when(radio, |d| {
                d.child(self.atlas_button(
                    "atlas:restore",
                    if compact {
                        "返回队列"
                    } else {
                        "返回原队列"
                    },
                    Tinted,
                    |s, _, cx| {
                        s.restore_radio(cx);
                        s.atlas.choice.clear();
                    },
                    cx,
                ))
            })
            .child(self.atlas_button(
                "atlas:back",
                if compact { "返回" } else { "返回收藏" },
                Ghost,
                |s, _, cx| s.close_atlas(cx),
                cx,
            ));
        let header = if self.naming_district() {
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
                                .child("添加本地歌曲，探索声音相近的作品"),
                        )
                        .child(self.atlas_button(
                            "atlas:add",
                            "选择音乐文件夹",
                            Primary,
                            |s, w, cx| s.pick_add_library_folder(w, cx),
                            cx,
                        )),
                )
                .into_any_element();
        }
        self.atlas_body(
            root,
            [w, h],
            [pad, gap, header_h, footer_h],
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
        let field = (self.atlas.catalog || drawer_progress > 0.001)
            .then(|| self.atlas_search_field(drawer_width - 2., cx));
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
                let headline = if let Some(matches) = &results {
                    format!("找到 {} 首", matches.len())
                } else if selecting {
                    format!("已选 {choice} 首")
                } else if let Some(r) = region {
                    format!("{} · {} 首", self.atlas.names.title(r), r.members.len())
                } else {
                    format!("整座曲库 · {} 首", self.atlas_count())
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
                                    .when(choice > 0 && self.atlas_search_hits().is_none(), |d| {
                                        d.child(self.atlas_button(
                                            "atlas:only",
                                            if selecting {
                                                "返回列表"
                                            } else {
                                                "查看已选"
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
        let info = if let Some(editor) = &self.atlas.naming {
            let r = &self.atlas.sheet.as_ref().unwrap().world.regions[editor.index];
            format!("{}  ·  {} 首    回车保存，Esc 取消", self.atlas.names.title(r), r.members.len())
        } else if let Some((_, count)) = self.atlas.pack {
            format!("这里有 {count} 首 · 点击放大")
        } else if self.atlas.catalog && self.atlas.search.target().is_some() {
            if compact {
                "回车定位".to_owned()
            } else {
                "↑ ↓ 选择歌曲    ·    回车定位    ·    Esc 清空".to_owned()
            }
        } else if let Some(song) = hot.and_then(|i|self.atlas_label(i)) {
            format!("{}  ·  {}", song.title, song.artist)
        } else if self.atlas.select_box {
            "拖动框选，按 Ctrl 追加".to_owned()
        } else if choice > 0 {
            if compact {
                String::new()
            } else {
                "按 Ctrl 增减歌曲".to_owned()
            }
        } else if let Some(r) = region {
            if compact {
                format!("{}  ·  {} 首", self.atlas.names.title(r), r.members.len())
            } else {
                if r.members.len() > 40 {
                    "点数字放大    ·    拖动平移    ·    Shift 框选".to_owned()
                } else {
                    "点歌试听    ·    拖动平移    ·    Shift 框选".to_owned()
                }
            }
        } else if let Some(place) = self
            .atlas
            .over
            .and_then(|i| self.atlas.sheet.as_ref()?.world.regions.get(i))
        {
            let genre = place.genre.as_ref().map(|g| format!("  ·  {g}")).unwrap_or_default();
            format!("{}{genre}  ·  点击进入，右键命名", self.atlas.names.title(place))
        } else if zoom == 1. && !self.atlas.catalog {
            if compact {
                "下滚回首页".to_owned()
            } else {
                "点片区探索    ·    下滚回首页    ·    Ctrl+F 找歌".to_owned()
            }
        } else if compact {
            "点片区进入".to_owned()
        } else {
            "点片区探索    ·    滚轮缩放    ·    Ctrl+F 找歌".to_owned()
        };
        let caption = if choice > 1 {
            "播放选区"
        } else if let Some(i) = single {
            if (self.atlas.cloud.is_some() || self.is_map_preview(i))
                && current == Some(i)
                && self.snap.playing
                && self.snapshot_matches_track(&self.snap)
            {
                "暂停"
            } else {
                "试听"
            }
        } else if region.is_some() {
            "播放片区"
        } else {
            "漫游全图"
        };
        let nav = div()
            .flex_none()
            .flex()
            .items_center()
            .rounded_full()
            .bg(color_alpha(p.text, 12))
            .border_1()
            .border_color(color_alpha(p.text, 17))
            .px(px(3.))
            .h(px(33.))
            .child(self.atlas_nav(false, cx))
            .child(self.atlas_nav(true, cx))
            .child(
                div()
                    .w(px(1.))
                    .h(px(14.))
                    .mx(px(3.))
                    .bg(color_alpha(p.text, 40)),
            )
            .child(self.atlas_button(
                "atlas:fit",
                "全图",
                if zoom > 1.01 { Tinted } else { Ghost },
                |s, _, _| {
                    s.atlas.choice.clear();
                    s.atlas.select_box = false;
                    s.atlas.fly(View::default());
                },
                cx,
            ))
            .when(!(compact && choice > 0), |d| {
                d.child(self.atlas_button(
                    "atlas:minus",
                    "−",
                    Ghost,
                    |s, _, _| s.atlas.zoom(1. / 1.5),
                    cx,
                ))
                .child(
                    div()
                        .text_center()
                        .w(px(43.))
                        .flex_none()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(p.text))
                        .child(if zoom >= 100. {
                            format!("{zoom:.0}×")
                        } else {
                            format!("{zoom:.1}×")
                        }),
                )
                .child(self.atlas_button(
                    "atlas:plus",
                    "＋",
                    Ghost,
                    |s, _, _| s.atlas.zoom(1.5),
                    cx,
                ))
            });
        let tools = div()
            .w_full()
            .h(px(footer))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if compact { 3. } else { 7. }))
            .child(nav)
            .child(self.atlas_button(
                "atlas:select",
                if self.atlas.select_box {
                    "取消框选"
                } else {
                    "框选"
                },
                if self.atlas.select_box { Tinted } else { Ghost },
                |s, _, _| s.atlas.select_box = !s.atlas.select_box,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(p.text_muted))
                    .child(info),
            )
            .when(choice > 0, |d| {
                d.child(self.atlas_button(
                    "atlas:review",
                    format!("已选 {choice}"),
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
                    "清除",
                    Ghost,
                    |s, _, _| s.atlas.choice.clear(),
                    cx,
                ))
            })
            .when(choice > 0 || region.is_some() && !compact, |d| {
                d.child(self.atlas_button(
                    "atlas:queue",
                    match (self.radio_active(), compact) {
                        (true, true) => "原队列",
                        (true, false) => "加入原队列",
                        (false, true) => "队列",
                        (false, false) => "加入队列",
                    },
                    Ghost,
                    |s, _, cx| {
                        if s.atlas.cloud.is_some(){s.online_map_route(s.online_route(&s.atlas.route()),true,cx);}else{s.queue_map_selection(&s.atlas.route(), cx);}
                    },
                    cx,
                ))
            })
            .when(self.atlas.cloud.is_some()&&single.is_some(),|d|d.child(self.atlas_button(
                "atlas:save-cloud","收藏",Tinted,move |s,_,cx|{
                    if let Some(song)=s.online_route(&[single.unwrap()]).pop(){s.toggle_saved_song(song,cx);}
                },cx)))
            .when(self.atlas.cloud.is_none() && (1..=8).contains(&choice), |d| {
                d.child(self.atlas_button(
                    "atlas:station",
                    if compact { "电台" } else { "私人电台" },
                    Tinted,
                    move |s, _, cx| {
                        if let Some(i) = single {s.radio_from_track(i,cx);}
                        else { s.start_blend(&s.atlas.choice.clone(),cx); }
                    },
                    cx,
                ))
            })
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

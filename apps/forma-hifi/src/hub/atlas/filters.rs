//! A map filter is applied to the world itself. Search, selection, listening
//! routes and recommendations can only address members of that same scope.
use forma_ui::ControlFeedback as _;
use super::*;
use forma_ui::TextInput;
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Filters {
    pub(super) tagged: bool,
    pub(super) selected: Vec<String>,
    pub(super) any: bool,
    pub(super) scope: Option<Arc<Vec<usize>>>,
    pub(super) index: Option<Arc<tags::Index>>,
    page: usize,
    layout: RefCell<TagLayout>,
    counts: Cell<Option<(u64, usize, usize, usize)>>,
}

#[derive(Default)]
struct TagLayout {
    key: Option<(u64, usize, usize, crate::i18n::Language)>,
    pages: Vec<Range<usize>>,
}

// Pack complete labels instead of giving every tag the same truncation point.
// Reserve the selected weight and the full count, so checking a tag cannot
// shrink its own label. Very long custom tags can scroll on a page of their own.
fn tag_pages<'a>(
    labels: impl Iterator<Item = (&'a str, usize)>,
    width: f32,
    mut fits: impl FnMut(&str, f32) -> bool,
) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let mut page = 0usize..0;
    let mut names = String::new();
    let mut remaining = width;
    for (name, count) in labels {
        // Padding, borders, colour mark, gaps, and 10px count digits.
        let inset = 38. + 7. * (count.max(1).ilog10() + 1) as f32;
        names.push_str(name);
        if !page.is_empty() && (page.len() >= 12 || !fits(&names, remaining - inset)) {
            let start = page.end;
            pages.push(page);
            page = start..start;
            names.clear();
            names.push_str(name);
            remaining = width;
        }
        page.end += 1;
        remaining -= inset;
    }
    pages.push(page);
    pages
}

#[test]
fn pagination_keeps_whole_tags_and_never_loses_an_oversize_label() {
    let labels = [
        ("Indie-Pop", 6),
        ("Soundtrack", 6),
        ("Elektronische Musik", 103),
        ("ジャズ", 3),
        ("摇滚", 3),
    ];
    let fits = |s: &str, width: f32| s.chars().count() as f32 * 8. <= width;
    let pages = tag_pages(labels.into_iter(), 250., fits);
    assert_eq!(pages, [0..2, 2..3, 3..5]);
    let narrow = tag_pages(labels.into_iter(), 60., fits);
    assert_eq!(narrow, [0..1, 1..2, 2..3, 3..4, 4..5]);
    assert_eq!(tag_pages(std::iter::empty(), 0., fits), [0..0]);
}

impl Filters {
    pub(super) fn includes(&self, song: usize) -> bool {
        self.scope
            .as_ref()
            .is_none_or(|songs| songs.binary_search(&song).is_ok())
    }

    pub(super) fn count(&self, total: usize) -> usize {
        self.scope.as_ref().map_or(total, |songs| songs.len())
    }

    pub(super) fn preferred(&self, index: &tags::Index) -> Vec<usize> {
        self.selected
            .iter()
            .filter_map(|key| index.id(key))
            .collect()
    }
}

pub(super) struct TagEditor {
    pub(super) song: usize,
    input: gpui::Entity<TextInput>,
}

impl Atlas {
    pub(super) fn refresh_scope(&mut self) {
        self.filters.counts.set(None);
        if let Some(index) = &self.filters.index {
            self.filters.scope = index.scope(&self.filters.selected, self.filters.any);
        }
        self.keep_paper();
        self.overview();
        self.ticket = Rc::new(());
        self.working = false;
        self.rebuild = true;
    }

    pub(super) fn clear_filters(&mut self) {
        self.filters.selected.clear();
        self.filters.any = false;
        self.filters.page = 0;
        self.refresh_scope();
    }

    fn toggle_tag(&mut self, key: String) {
        if let Some(pos) = self.filters.selected.iter().position(|k| k == &key) {
            self.filters.selected.remove(pos);
        } else {
            self.filters.selected.push(key);
        }
        self.refresh_scope();
    }
}

impl AppState {
    pub(super) fn atlas_analysis_counts(&self) -> (usize, usize) {
        let f = &self.atlas.filters;
        let key = self.sonic.revision();
        let errors = self.sonic.failed();
        let Some(scope) = &f.scope else {
            return (self.sonic.indices().len(), errors);
        };
        if let Some((rev, total_failed, ready, failed)) = f.counts.get()
            && (rev, total_failed) == (key, errors)
        {
            return (ready, failed);
        }
        let ready = scope
            .iter()
            .filter(|&&i| self.sonic.profile(i).is_some())
            .count();
        let failed = scope.iter().filter(|&&i| self.sonic.is_failed(i)).count();
        f.counts.set(Some((key, errors, ready, failed)));
        (ready, failed)
    }

    pub(super) fn analyze_map_batch(&mut self, cx: &mut Context<Self>) {
        let f = &self.atlas.filters;
        let mut batch: Vec<_> = (0..self.tracks.len())
            .filter(|&i| f.includes(i) && self.sonic.unseen(i))
            .take(64)
            .collect();
        if batch.is_empty() {
            batch.extend(
                (0..self.tracks.len())
                    .filter(|&i| f.includes(i) && self.sonic.profile(i).is_none())
                    .take(64),
            );
        }
        self.analyze_tracks(&batch, cx);
    }

    pub(super) fn prepare_tag_map(&mut self) {
        if self.atlas.cloud.is_some() {
            return;
        }
        let index = self.atlas_tags();
        let a = &mut self.atlas;
        if a.filters
            .index
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &index))
        {
            return;
        }
        let old = a.filters.index.replace(index.clone());
        a.tag_revision = a.tag_revision.wrapping_add(1);
        let Some(old) = old else {
            // Start in the same view even for files with no genre. As the
            // local analyser reports, labels replace the unmarked group.
            a.filters.tagged = true;
            return;
        };
        if !index.same_catalog(&old) {
            // Retain the old vocabulary while its paper fades.
            a.filters.index = Some(old);
            a.keep_paper();
            a.filters.index = Some(index.clone());
            a.filters
                .selected
                .retain(|key| key.is_empty() || index.id(key).is_some());
            a.refresh_scope();
            return;
        }
        // An analysis batch is not a navigation event. Don't dismiss an IME,
        // clear the user's selection or fly the camera back to the overview.
        a.filters.counts.set(None);
        let scope = index.scope(&a.filters.selected, a.filters.any);
        let membership_changed = scope != a.filters.scope;
        a.filters.scope = scope;
        if membership_changed {
            a.choice.retain(|&id| a.filters.includes(id));
            a.hover = a.hover.filter(|&id| a.filters.includes(id));
            a.locating = a.locating.filter(|&id| a.filters.includes(id));
            a.ticket = Rc::new(());
            a.working = false;
            a.rebuild = true;
            a.keep_paper();
            if a.filters
                .scope
                .as_ref()
                .is_some_and(|songs| songs.is_empty())
            {
                a.finish_blend();
                a.view = View::default();
                a.flight = None;
            }
        }
        a.search.refresh_tags(&self.search_index, &a.filters);
    }

    pub(super) fn tag_strip(&self, w: f32, cx: &mut Context<Self>) -> AnyElement {
        let active = &self.atlas;
        let Some(previous) = active
            .layers
            .other
            .as_deref()
            .filter(|_| !self.reduced && active.changing_layer())
        else {
            return self.strip_for(active, w, cx);
        };
        // Hand controls over between the two label reveals. Mount only one
        // set at a time, and never route a click to an outgoing song ID.
        let mix = active.layers.mix.value().clamp(0., 1.);
        let online = mix >= 0.5;
        let layer = if online == active.cloud.is_some() {
            active
        } else {
            previous
        };
        let visibility = if online { mix } else { 1. - mix };
        let opacity = smooth_progress(visibility, 0.50, 0.92);
        let x = (1. - opacity) * if online { 9. } else { -9. };
        div()
            .relative()
            .w_full()
            .h(px(30.))
            .flex_none()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(x))
                    .w_full()
                    .h_full()
                    .opacity(opacity)
                    .child(self.strip_for(layer, w, cx)),
            )
            .child(div().absolute().inset_0().occlude())
            .into_any_element()
    }

    fn strip_for(&self, a: &Atlas, w: f32, cx: &mut Context<Self>) -> AnyElement {
        use ButtonVariant::{Ghost, Tinted};
        let p = self.palette();
        let f = &a.filters;
        let cloud = a.cloud.is_some();
        let Some(tags) = a.cloud.as_ref().map(|c| c.tags()).or(f.index.as_deref()) else {
            return div().h(px(30.)).into_any_element();
        };
        let active = !f.selected.is_empty();
        let wide = crate::i18n::wide();
        let tight = w < if wide { 770. } else { 650. };
        let total = tags.order.len() + usize::from(tags.untagged > 0);
        let fixed = if tight { 243. } else { 268. }
            + if wide { 57. } else { 0. }
            + if !cloud && a.choice.len() == 1 { 56. } else { 0. }
            + if active { 59. } else { 0. }
            + if f.selected.len() > 1 { 71. } else { 0. };
        let available = (w - fixed).max(0.).floor();
        let mut layout = f.layout.borrow_mut();
        // Local indexes carry a revision. Refreshing the online map replaces
        // its immutable snapshot, even if the number of tags hasn't changed.
        let revision = a.cloud.as_ref().map_or(a.tag_revision, |snapshot| {
            Arc::as_ptr(snapshot).addr() as u64
        });
        let key = (revision, total, available as usize, crate::i18n::current());
        if layout.key != Some(key) {
            let mut font = gpui::TextStyle::default().font();
            font.weight = FontWeight::SEMIBOLD;
            let mut measure = cx.text_system().line_wrapper(font, px(11.5));
            let labels = (0..total).map(|slot| {
                if let Some(&id) = tags.order.get(slot) {
                    let tag = &tags.tags[id];
                    (tag.label(), tag.count)
                } else {
                    (t("未标注", "Untagged"), tags.untagged)
                }
            });
            layout.pages = tag_pages(labels, available, |text, width| {
                measure
                    .should_truncate_line(text, px(width), "", gpui::TruncateFrom::End)
                    .is_none()
            });
            layout.key = Some(key);
        }
        let pages = layout.pages.len();
        let page = f.page.min(pages - 1);
        let visible = layout.pages[page].clone();
        drop(layout);
        let mut strip = div()
            .id("atlas:tag-strip")
            .flex()
            .items_center()
            .w_full()
            .flex_none()
            .h(px(30.))
            .gap(px(4.))
            .overflow_x_scroll();
        if cloud {
            strip = strip.child(
                div()
                    .flex_none()
                    .px(px(5.))
                    .text_color(rgb(p.text_muted))
                    .text_size(px(12.))
                    .child(if tags.order.is_empty() {
                        t("按歌手和来源分区", "Grouped by artist and source")
                    } else {
                        t("按标签查找", "Find by tag")
                    }),
            );
        } else {
            for (tagged, label) in [(true, t("标签", "Tags")), (false, t("声音", "Sound"))] {
                strip = strip.child(
                    collection_filter_chip(
                        format!("atlas:by-tags:{tagged}"),
                        label,
                        f.tagged == tagged,
                        true,
                        p,
                        self.reduced,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if s.atlas.filters.tagged != tagged {
                            s.atlas.filters.tagged = tagged;
                            s.atlas.refresh_scope();
                            if !tagged {
                                s.analyze_map_batch(cx);
                            }
                            cx.notify();
                        }
                    })),
                );
            }
        }
        strip = strip.child(
            div()
                .flex_none()
                .mx(px(2.))
                .w(px(1.))
                .h(px(15.))
                .bg(color_alpha(p.text, 38)),
        );
        if active {
            strip = strip.child(self.atlas_button(
                "atlas:clear-tags",
                if tight {
                    format!("× {}", f.selected.len())
                } else {
                    crate::ui_format!("清空 {}", "Clear {}", f.selected.len())
                },
                Tinted,
                |s, _, _| s.atlas.clear_filters(),
                cx,
            ));
        }
        if f.selected.len() > 1 {
            strip = strip.child(self.atlas_button(
                "atlas:tag-mode",
                if f.any {
                    t("任一", "Any")
                } else {
                    t("同时", "All")
                },
                Tinted,
                |s, _, _| {
                    s.atlas.filters.any = !s.atlas.filters.any;
                    s.atlas.refresh_scope();
                },
                cx,
            ));
        }
        // Keep the arrows together at a fixed position. Changing the number
        // or length of visible tags must not move the next click target.
        let mut chips = div()
            .id("atlas:visible-tags")
            .flex_1()
            .min_w(px(if total > 0 { 94. } else { 0. }))
            .h_full()
            .flex()
            .items_center()
            .gap(px(4.))
            .overflow_x_scroll();
        for slot in visible {
            let (name, key, count, color) = if let Some(&id) = tags.order.get(slot) {
                let tag = &tags.tags[id];
                (tag.label(), tag.key.clone(), tag.count, tag.color)
            } else {
                (t("未标注", "Untagged"), String::new(), tags.untagged, 7)
            };
            let selected = if cloud {
                a.catalog && a.search.selected_tag(name)
            } else {
                f.selected.contains(&key)
            };
            let display = name.to_owned();
            let motion = ReliefMotion::default();
            let ink = if selected { p.text } else { p.glass_text_muted() };
            let legend = div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .flex_none()
                        .w(px(3.))
                        .h(px(11.))
                        .rounded(px(1.5))
                        .bg(rgb(terrain::COLORS[color])),
                )
                .child(motion.lettering(name, ink, p))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(10.))
                        .child(motion.lettering(count.to_string(), p.text_muted, p)),
                );
            chips = chips.child(
                div()
                    .id(ElementId::Name(format!("atlas:tag:{cloud}:{key}").into()))
                    .relative()
                    .role(gpui::Role::CheckBox)
                    .aria_label(format!("{name} · {}", crate::i18n::tracks(count)))
                    .aria_toggled(if selected {
                        gpui::Toggled::True
                    } else {
                        gpui::Toggled::False
                    })
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .flex_none()
                    .whitespace_nowrap()
                    .px(px(8.))
                    .h(px(26.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(gpui::rgba(0))
                    .focus_visible(move |d| d.border_color(rgb(p.focus_ring)))
                    .relief_feedback(p, selected, self.reduced, ReliefKind::Inscription, motion.clone())
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(rgb(ink))
                    .text_size(px(11.5))
                    .child(motion.wrap(legend))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        if cloud {
                            s.search_cloud_tag(&display, w, cx);
                        } else {
                            s.atlas.toggle_tag(key.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        strip = strip.child(chips);
        if pages > 1 {
            let counter = format!("{} / {pages}", page + 1);
            strip = strip.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(self.atlas_tool(
                        MapTool::PreviousTags,
                        true,
                        move |a| a.filters.page = (page + pages - 1) % pages,
                        cx,
                    ))
                    .child(
                        div()
                            .flex_none()
                            .w(px(7. * (3. + 2. * pages.to_string().len() as f32)))
                            .font_family("Consolas")
                            .text_size(px(12.))
                            .text_color(rgb(p.text))
                            .text_center()
                            .whitespace_nowrap()
                            .child(counter),
                    )
                    .child(self.atlas_tool(
                        MapTool::NextTags,
                        true,
                        move |a| a.filters.page = (page + 1) % pages,
                        cx,
                    )),
            );
        }
        if cloud {
            return strip
                .child(self.atlas_button(
                    "atlas:sync",
                    t("更新", "Refresh"),
                    Ghost,
                    |s, _, cx| s.switch_atlas_layer(true, cx),
                    cx,
                ))
                .into_any_element();
        }
        if let [song] = a.choice.as_slice() {
            let song = *song;
            strip = strip.child(self.atlas_button(
                "atlas:edit-tags",
                t("标签", "Tags"),
                Ghost,
                move |s, w, cx| s.edit_track_tags(song, w, cx),
                cx,
            ));
        }
        if self.tracks.len() > 1 {
            let has_seed = a.choice.len() == 1 || self.layer_current(a).is_some();
            strip = strip.child(self.atlas_button(
                "atlas:recommend",
                if tight {
                    t("推荐", "Picks")
                } else if has_seed {
                    t("相似推荐", "Similar")
                } else {
                    t("为你推荐", "For you")
                },
                if a.recommendations.is_some() {
                    Tinted
                } else {
                    Ghost
                },
                |s, w, cx| s.toggle_atlas_picks(w, cx),
                cx,
            ));
        }
        strip.into_any_element()
    }

    pub(super) fn edit_track_tags(&mut self, song: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.atlas.cloud.is_some() || self.atlas.naming.is_some() {
            return;
        }
        let Some(track) = self.tracks.get(song) else {
            return;
        };
        let original = self.atlas.tags.values(track);
        let palette = self.palette();
        let input = cx.new(|cx| {
            let mut field = TextInput::new(
                "atlas:tag-input".into(),
                t("逗号分隔，留空清除", "Comma separated, blank to clear"),
                palette,
                cx,
            );
            field.set_value(&original, cx);
            field
        });
        self.atlas.flight = None;
        self.atlas.drag = None;
        self.atlas.hover = None;
        self.hub_focus_pending = false;
        input.read(cx).focus_handle().focus(w, cx);
        self.atlas.tagging = Some(TagEditor { song, input });
        cx.notify();
    }

    fn finish_tags(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        if save
            && let Some(edit) = &self.atlas.tagging
            && let Some(track) = self.tracks.get(edit.song)
        {
            let song = edit.song;
            let raw = edit.input.read(cx).value().to_owned();
            if let Err(error) = self.atlas.tags.save(track, &raw) {
                self.show_toast(error, self.palette().accent, cx);
                return;
            }
            self.atlas.tag_revision = self.atlas.tag_revision.wrapping_add(1);
            let old_empty = self
                .atlas
                .filters
                .index
                .as_ref()
                .is_some_and(|index| index.tags.is_empty());
            self.prepare_tag_map();
            if old_empty && !raw.trim().is_empty() {
                self.atlas.filters.tagged = true;
            }
            if self.atlas.filters.includes(song) {
                self.atlas.choice = vec![song];
            }
            self.show_toast(
                t("已保存本地标签", "Local tags saved"),
                self.palette().accent,
                cx,
            );
        }
        self.atlas.tagging = None;
        self.hub_focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn tag_editor_bar(&self, width: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        use ButtonVariant::{Ghost, Primary};
        let edit = self.atlas.tagging.as_ref().unwrap();
        let input = edit.input.clone();
        let p = self.palette();
        let field_width = (width * 0.53).min(width - 190.).clamp(90., 550.);
        input.update(cx, |field, cx| {
            field.set_palette(p, cx);
            field.set_surface(self.surfaces.get(SurfaceTarget::Library), self.reduced, cx);
            field.set_placeholder(
                t("逗号分隔，留空清除", "Comma separated, blank to clear"),
                cx,
            );
            field.set_width(field_width, cx);
        });
        let title = self
            .tracks
            .get(edit.song)
            .map(|song| song.title.as_str())
            .unwrap_or_default();
        div()
            .id("atlas:tag-editor")
            .track_focus(&self.focus.get("atlas.editor", cx))
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(px(h))
            .gap(px(8.))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(p.text))
                    .text_size(px(13.))
                    .child(crate::ui_format!("我的标签 · {title}", "My tags · {title}")),
            )
            .child(div().w(px(field_width)).flex_none().child(input))
            .child(self.atlas_button(
                "atlas:cancel-tags",
                t("取消", "Cancel"),
                Ghost,
                |s, w, cx| s.finish_tags(false, w, cx),
                cx,
            ))
            .child(self.atlas_button(
                "atlas:save-tags",
                t("保存", "Save"),
                Primary,
                |s, w, cx| s.finish_tags(true, w, cx),
                cx,
            ))
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                let Some(edit) = &s.atlas.tagging else { return };
                let field = edit.input.read(cx);
                let Some(save) = names::editor_decision(
                    &event.keystroke.key,
                    field.focus_handle().is_focused(w),
                    field.is_composing(),
                ) else {
                    return;
                };
                cx.stop_propagation();
                if !event.is_held {
                    s.finish_tags(save, w, cx);
                }
            }))
            .into_any_element()
    }
}

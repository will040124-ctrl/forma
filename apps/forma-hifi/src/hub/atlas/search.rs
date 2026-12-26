//! Drawer-local search shares metadata with Ctrl+K but owns its text, focus
//! and matches. Pan, hover and transport frames only clone the result handle.
use super::*;
use crate::hub::local_search::SearchIndex;
use forma_ui::SearchInput;

#[derive(Default)]
pub(super) struct SearchState {
    input: Option<gpui::Entity<SearchInput>>,
    query: String,
    cursor: usize,
    pub(super) scroll: gpui::UniformListScrollHandle,
    hits: Option<Rc<Vec<usize>>>,
    pub(super) revision: usize,
}

impl SearchState {
    #[cfg(test)]
    fn update(&mut self, text: &str, index: &SearchIndex) {
        self.update_scoped(text, index, &filters::Filters::default());
    }

    fn update_scoped(&mut self, text: &str, index: &SearchIndex, filters: &filters::Filters) {
        let query = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if self.query == query {
            return;
        }
        self.hits = (!query.is_empty()).then(|| {
            let mut hits = if query.starts_with('#') {
                Vec::new()
            } else {
                index.atlas_matches(&query)
            };
            if let Some(tags) = &filters.index {
                let name = query.trim_start_matches('#');
                let exact = tags.id(name);
                let matched = tags
                    .tags
                    .iter()
                    .enumerate()
                    .map(|(i, tag)| {
                        !name.is_empty()
                            && (Some(i) == exact
                                || tag.key.contains(name)
                                || tag.label().to_lowercase().contains(name))
                    })
                    .collect::<Vec<_>>();
                let untagged = name == "未标注"
                    || name == "untagged"
                    || name == t("未标注", "Untagged").to_lowercase();
                if untagged || matched.iter().any(|&hit| hit) {
                    let mut shown = vec![false; tags.rows.len()];
                    for &i in &hits {
                        if let Some(seen) = shown.get_mut(i) {
                            *seen = true;
                        }
                    }
                    hits.extend(tags.rows.iter().enumerate().filter_map(|(i, row)| {
                        (!shown[i]
                            && ((untagged && row.is_empty()) || row.iter().any(|m| matched[m.id])))
                        .then_some(i)
                    }));
                }
            }
            if filters.scope.is_some() {
                hits.retain(|&i| filters.includes(i));
            }
            Rc::new(hits)
        });
        self.cursor = 0;
        self.scroll = Default::default();
        self.query = query;
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn refresh_tags(&mut self, index: &SearchIndex, filters: &filters::Filters) {
        if self.query.is_empty() { return; }
        let old = self.target();
        let text = std::mem::take(&mut self.query);
        let scroll = self.scroll.clone();
        self.update_scoped(&text, index, filters);
        if let (Some(id), Some(hits)) = (old, &self.hits)
            && let Some(i) = hits.iter().position(|&hit| hit == id) {
            self.cursor = i;
            self.scroll = scroll;
        }
    }

    pub(super) fn selected_tag(&self, label: &str) -> bool {
        self.query.strip_prefix('#').is_some_and(|s| s == label.to_lowercase())
    }

    fn online(&mut self, text: &str, cloud: &online::Cloud) {
        self.query = text.trim().to_lowercase();
        self.hits = (!self.query.is_empty()).then(|| Rc::new(cloud.matches(&self.query)));
        self.cursor = 0;
        self.scroll = Default::default();
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn target(&self) -> Option<usize> {
        self.hits.as_ref()?.get(self.cursor).copied()
    }

    fn step(&mut self, down: bool) {
        let Some(last) = self
            .hits
            .as_ref()
            .and_then(|hits| hits.len().checked_sub(1))
        else {
            return;
        };
        self.cursor = if down {
            (self.cursor + 1).min(last)
        } else {
            self.cursor.saturating_sub(1)
        };
        self.scroll
            .scroll_to_item(self.cursor, gpui::ScrollStrategy::Nearest);
    }

    pub(super) fn clear(&mut self) -> bool {
        let active = self.hits.take().is_some();
        self.query.clear();
        self.cursor = 0;
        self.scroll = Default::default();
        self.input = None;
        active
    }
}

impl Atlas {
    pub(super) fn spotlight(&self) -> Option<usize> {
        self.hover.or_else(|| {
            if self.catalog && self.over.is_none() && self.pack.is_none() {
                self.search.target()
            } else {
                None
            }
        })
    }
}

impl AppState {
    fn atlas_input(&mut self, cx: &mut Context<Self>) -> gpui::Entity<SearchInput> {
        if let Some(input) = &self.atlas.search.input {
            return input.clone();
        }
        let owner = cx.entity().downgrade();
        let palette = self.palette();
        let input = cx.new(|cx| {
            let mut input = SearchInput::new(
                "atlas:query".into(),
                t("歌名、歌手、专辑", "Title, artist, album"),
                palette,
                cx,
            );
            input.set_on_change(move |text, _, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if let Some(cloud) = &s.atlas.cloud {
                        s.atlas.search.online(text, cloud);
                    } else {
                        let a = &mut s.atlas;
                        a.search.update_scoped(text, &s.search_index, &a.filters);
                    }
                    s.atlas.hover = None;
                    cx.notify();
                });
            });
            input
        });
        self.atlas.search.input = Some(input.clone());
        input
    }

    pub(super) fn search_cloud_tag(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cloud) = &self.atlas.cloud else { return };
        if self.atlas.catalog && self.atlas.search.selected_tag(label) {
            self.atlas.search.clear();
            self.atlas.catalog = false;
            self.hub_focus.focus(window, cx);
            cx.notify();
            return;
        }
        let query = format!("#{label}");
        self.atlas.search.online(&query, cloud);
        self.atlas.hover = None;
        self.atlas_input(cx).update(cx, |input, cx| input.set_query(&query, cx));
        self.focus_atlas_search(window, cx);
    }

    pub(in crate::hub) fn focus_atlas_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.atlas.recommendations = None;
        self.atlas.catalog = true;
        self.hub_focus_pending = false;
        self.atlas_input(cx)
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(crate) fn atlas_search_editing(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.naming_district()
            || self.atlas.catalog
                && self
                    .atlas
                    .search
                    .input
                    .as_ref()
                    .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(super) fn atlas_search_hits(&self) -> Option<Rc<Vec<usize>>> {
        self.atlas.search.hits.clone()
    }

    pub(super) fn atlas_search_field(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let input = self.atlas_input(cx);
        let palette = self.palette();
        input.update(cx, |input, cx| {
            input.set_placeholder(t("歌名、歌手、专辑、标签", "Title, artist, album, tag"), cx);
            input.set_palette(palette, cx);
            input.set_surface(self.surfaces.get(SurfaceTarget::Library), self.reduced, cx);
            input.set_width(width, cx);
        });
        div()
            .id("atlas:search:guard")
            .w_full()
            .flex_none()
            .h(px(36.))
            .overflow_hidden()
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke.key;
                // Printable characters must propagate to the platform's text
                // handler. Leave arrow navigation to the IME during composition.
                if !matches!(key.as_str(), "enter" | "escape" | "down" | "up") {
                    return;
                }
                cx.stop_propagation();
                if (event.is_held && matches!(key.as_str(), "enter" | "escape"))
                    || s.atlas
                        .search
                        .input
                        .as_ref()
                        .is_some_and(|input| input.read(cx).is_composing(cx))
                {
                    return;
                }
                match key.as_str() {
                    "down" | "up" => {
                        s.atlas.search.step(key == "down");
                        s.atlas.hover = None;
                        cx.notify();
                    }
                    "enter" => {
                        if let Some(i) = s.atlas.search.target() {
                            s.locate_atlas_song(i, cx);
                            s.hub_focus.focus(window, cx);
                        }
                    }
                    "escape" => {
                        s.atlas.hover = None;
                        if s.atlas.search.clear() {
                            s.focus_atlas_search(window, cx);
                        } else {
                            s.atlas.catalog = false;
                            s.atlas.selection_only = false;
                            s.hub_focus.focus(window, cx);
                        }
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .child(input)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_by_tag_respects_scope_and_finds_aliases_and_missing_tags() {
        let mut tags = tags::Index::default();
        tags.push(&["夜跑".into()], None, Some("爵士"));
        tags.push(&[], None, Some("jazz"));
        tags.push(&[], None, None);
        tags.finish();
        let mut filters = filters::Filters::default();
        filters.index = Some(std::sync::Arc::new(tags));
        let mut state = SearchState::default();
        let index = SearchIndex::default();
        state.update_scoped("#ジャズ", &index, &filters);
        assert_eq!(state.hits.as_deref().unwrap(), &[0, 1]);
        state.update_scoped("#untagged", &index, &filters);
        assert_eq!(state.hits.as_deref().unwrap(), &[2]);
        filters.scope = Some(std::sync::Arc::new(vec![0]));
        state.update_scoped("#Jazz", &index, &filters);
        assert_eq!(state.hits.as_deref().unwrap(), &[0]);
    }

    #[test]
    fn empty_matches_stay_distinct_from_no_query_and_normalized_queries_reuse_results() {
        let mut state = SearchState::default();
        let index = SearchIndex::default();
        state.update("  \t ", &index);
        assert!(state.hits.is_none());
        state.update(" FOrMa   夏 ", &index);
        let first = state.hits.clone().unwrap();
        assert!(first.is_empty());
        state.update("forma 夏", &index);
        assert!(Rc::ptr_eq(&first, state.hits.as_ref().unwrap()));
        state.update("冬", &index);
        assert!(!Rc::ptr_eq(&first, state.hits.as_ref().unwrap()));
        assert!(state.clear());
        assert!(!state.clear());
        assert!(state.hits.is_none());
    }
}

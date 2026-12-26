//! Library page: spec filters + virtualized track list.

use forma_ui::{ListControl, ListItem, RadioGroup};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, ElementId, KeyDownEvent, Window};

use crate::state::{AppState, Filter};
use crate::visual::clock;

impl AppState {
    pub fn render_library(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = self.metrics();
        let rows = self.filtered();
        let filter_focus = self.focus.get("hifi.lib.filter", cx);
        let list_focus = self.focus.get("hifi.lib.list", cx);
        let selected_idx = match self.filter {
            Filter::All => 0,
            Filter::Lossless => 1,
            Filter::HiRes => 2,
            Filter::Lossy => 3,
        };
        let chips = RadioGroup::<Self>::new(
            ElementId::Name("hifi:lib.filter".into()),
            vec![
                format!("全部 {}", self.tracks.len()),
                format!("无损 {}", self.tracks.iter().filter(|t| t.lossless).count()),
                format!("24 bit {}", self.tracks.iter().filter(|t| t.spec.bit_depth >= 24).count()),
                format!("有损 {}", self.tracks.iter().filter(|t| !t.lossless).count()),
            ],
            selected_idx,
            &filter_focus,
        )
        .reduced_motion(self.reduced)
        .on_select(|this, i, _window, cx| {
            this.filter = match i {
                1 => Filter::Lossless,
                2 => Filter::HiRes,
                3 => Filter::Lossy,
                _ => Filter::All,
            };
            this.scroll.scroll_to(0.0);
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let items: Vec<ListItem> = rows
            .iter()
            .map(|&i| {
                let t = &self.tracks[i];
                ListItem::new(t.title.clone())
                    .secondary(format!(
                        "{} · {} · {} {}{}",
                        t.artist,
                        t.album,
                        t.spec.codec,
                        t.spec.sample_rate / 1000,
                        if t.spec.bit_depth >= 24 { " kHz · 24 bit" } else { " kHz" }
                    ))
                    .trailing(clock(t.duration))
            })
            .collect();
        let selected_row = self.selected.and_then(|s| rows.iter().position(|&x| x == s));
        let viewport = (self.vh - 244.0).max(200.0);
        let layout = forma_ui::VirtualList::new(rows.len(), 52., 4.);
        self.scroll.set_viewport(viewport);
        self.scroll.set_content(layout.total_extent());

        let list = ListControl::<Self>::new(
            ElementId::Name("hifi:lib.list".into()),
            items,
            self.scroll,
            &list_focus,
            |this, delta, _window, cx| {
                let before = this.scroll.offset;
                this.scroll.scroll_by(delta);
                if this.scroll.offset != before {
                    cx.notify();
                }
            },
            |this, row, _window, cx| {
                let rows = this.filtered();
                if let Some(&i) = rows.get(row) {
                    this.play_index(i, cx);
                }
            },
            move |this, event: &KeyDownEvent, _window, cx| {
                let rows = this.filtered();
                if rows.is_empty() {
                    return;
                }
                let cur = this
                    .selected
                    .and_then(|s| rows.iter().position(|&x| x == s))
                    .unwrap_or(0);
                let next = match event.keystroke.key.as_str() {
                    "up" => Some(cur.saturating_sub(1)),
                    "down" => Some((cur + 1).min(rows.len() - 1)),
                    "home" => Some(0),
                    "end" => Some(rows.len() - 1),
                    "enter" | "space" => {
                        if let Some(&i) = rows.get(cur) {
                            this.play_index(i, cx);
                        }
                        return;
                    }
                    _ => None,
                };
                if let Some(r) = next {
                    if let Some(&i) = rows.get(r) {
                        this.selected = Some(i);
                        this.scroll.scroll_to(layout.scroll_to_item(r, viewport));
                        cx.notify();
                    }
                }
            },
            |this, ratio, _window, cx| {
                let before = this.scroll.offset;
                this.scroll.scroll_to(ratio * this.scroll.max_offset());
                if this.scroll.offset != before {
                    cx.notify();
                }
            },
        )
        .selected(selected_row)
        .reduced_motion(self.reduced)
        .size((self.vw - 40.0).max(320.0), viewport)
        .row_height(layout.item_extent, layout.gap)
        .into_element(palette, metrics, cx);

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .flex_1()
            .child(chips)
            .child(list)
            .into_any_element()
    }
}

//! Wide workspaces keep navigation stationary as the active panel scrolls.
use super::*;

const CAPTIONS: [&str; 6] = [
    "设备、独占模式与信号路径",
    "设备档案、均衡器与音效",
    "色调、动态效果与材质",
    "场景匹配、字体与逐字显示",
    "本地文件、下载与缓存",
    "平台账号、播放插件与音质",
];

impl AppState {
    pub(super) fn pick_preference(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= SECTIONS.len() || self.settings_section == index {
            return;
        }
        self.profile_name_input = None;
        self.reveal_device_profiles = false;
        self.settings_section = index;
        self.hub_settings_scroll.set_offset(Default::default());
        cx.notify();
    }
    pub(in crate::hub) fn preference_heading(&self) -> gpui::Div {
        let p = self.palette();
        let i = self.settings_section.min(SECTIONS.len() - 1);
        div()
            .flex()
            .items_center()
            .gap(px(13.))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(SECTIONS[i].1),
            )
            .child(div().h(px(13.)).w(px(1.)).bg(color_alpha(p.text, 43)))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(p.text_muted))
                    .truncate()
                    .child(CAPTIONS[i]),
            )
    }
    pub(in crate::hub) fn preference_rail(
        &mut self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let p = self.palette();
        let mut nav = div()
            .w(px(width))
            .h(px(height))
            .flex()
            .flex_col()
            .gap(px(5.))
            .pb(px(19.));
        for (i, &(_, full, icon)) in SECTIONS.iter().enumerate() {
            let selected = i == self.settings_section;
            let id = [
                "prefs.output",
                "prefs.tone",
                "prefs.look",
                "prefs.lyrics",
                "prefs.files",
                "prefs.sources",
            ][i];
            let focus = self.focus.get(id, cx);
            let fg = if selected { p.on_accent } else { p.text };
            let mut label = div()
                .id(ElementId::named_usize("prefs:rail", i))
                .role(gpui::Role::Button)
                .aria_label(full)
                .track_focus(&focus)
                .tab_index(0)
                .w_full()
                .flex_none()
                .h(px(if height > 470. { 45. } else { 39. }))
                .rounded(px(13.))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(13.))
                .text_size(px(13.5))
                .text_color(rgb(fg))
                .when(selected, |d| {
                    d.bg(rgb(p.accent)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(!selected, |d| d.hover(move |a| a.bg(rgb(p.surface_hover))))
                .focus_visible(move |d| d.border_1().border_color(rgb(p.focus_ring)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    focus.focus(w, cx);
                    s.pick_preference(i, cx);
                }))
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    let next = match e.keystroke.key.as_str() {
                        "enter" | "space" => i,
                        "up" => i.saturating_sub(1),
                        "down" => (i + 1).min(SECTIONS.len() - 1),
                        _ => return,
                    };
                    cx.stop_propagation();
                    let id = [
                        "prefs.output",
                        "prefs.tone",
                        "prefs.look",
                        "prefs.lyrics",
                        "prefs.files",
                        "prefs.sources",
                    ][next];
                    s.focus.get(id, cx).focus(w, cx);
                    s.pick_preference(next, cx);
                }))
                .child(Icon::builtin(icon, 16., fg).into_element())
                .child(div().flex_1().child(full));
            if i == 5 && !self.sources.selection.added.is_empty() {
                label = label.child(
                    div()
                        .h(px(19.))
                        .min_w(px(19.))
                        .rounded_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .text_size(px(11.))
                        .bg(color_alpha(fg, 27))
                        .child(self.sources.selection.added.len().to_string()),
                );
            }
            nav = nav.child(label);
        }
        nav = nav.child(div().flex_1());
        if height > 404. {
            let id = self.sources.active();
            let platform = crate::music_sources::find(id);
            let color = platform.map_or(p.text_muted, |a| a.color);
            nav = nav.child(
                div()
                    .w_full()
                    .px(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().w_full().h(px(1.)).bg(color_alpha(p.text, 26)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_color(rgb(p.text_muted))
                            .text_size(px(11.5))
                            .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
                            .child(if let Some(source) = platform {
                                source.name
                            } else {
                                "本地模式"
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_family("Consolas")
                            .text_color(rgb(p.text_muted))
                            .child(concat!("FORMA HiFi    ", env!("CARGO_PKG_VERSION"))),
                    ),
            );
        }
        nav
    }
}

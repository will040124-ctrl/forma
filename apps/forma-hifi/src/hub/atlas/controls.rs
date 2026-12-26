//! Map navigation and tag pagination have separate controls and focus stops.
use super::*;
use crate::i18n::Language;

/// Include the full Back label, the title and some readable status text in
/// the fixed allowance. Budget the actions as a group so they never switch
/// individually while the camera moves or a track is being analyzed.
pub(super) fn icon_actions(
    width: f32,
    compact: bool,
    language: Language,
    layers: bool,
    actions: usize,
) -> bool {
    let (fixed, per_action) = match language {
        Language::German => (274., 108.),
        Language::English => (226., 86.),
        Language::Japanese => (214., 88.),
        Language::Chinese => (210., 64.),
    };
    let sources = match (layers, language) {
        (false, _) => 0.,
        (true, Language::Chinese) => 148.,
        (true, _) => 184.,
    };
    // Full-size headings also spell out "Back to favorites" and "Now playing".
    let expanded = if compact { 0. } else { 136. };
    width < fixed + sources + expanded + per_action * actions as f32
}

struct ActionTip(&'static str, ControlPalette);

impl Render for ActionTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("atlas:action-tip")
            .relative()
            .role(gpui::Role::Tooltip)
            .aria_label(self.0)
            .px(px(9.))
            .py(px(5.))
            .text_size(px(12.))
            .text_color(rgb(self.1.text))
            .whitespace_nowrap()
            .child(forma_ui::control_panel(self.1, 8.))
            .child(self.0)
    }
}

#[derive(Clone, Copy)]
pub(super) enum MapTool {
    Back,
    Forward,
    ZoomOut,
    ZoomIn,
    Fit,
    Select,
    PreviousTags,
    NextTags,
}

impl MapTool {
    fn id(self) -> &'static str {
        match self {
            Self::Back => "atlas:last-view",
            Self::Forward => "atlas:next-view",
            Self::ZoomOut => "atlas:minus",
            Self::ZoomIn => "atlas:plus",
            Self::Fit => "atlas:fit",
            Self::Select => "atlas:select",
            Self::PreviousTags => "atlas:prev-tag",
            Self::NextTags => "atlas:next-tag",
        }
    }

    fn label(self) -> &'static str {
        use crate::i18n::current;
        match self {
            Self::Back => t("回到上一个视野 Alt+Left", "Previous view Alt+Left"),
            Self::Forward => t("前进到下一个视野 Alt+Right", "Next view Alt+Right"),
            Self::PreviousTags => t("上一页标签", "Previous page"),
            Self::NextTags => t("下一页标签", "Next page"),
            Self::Fit => t("全图", "Fit"),
            Self::Select => t("框选", "Select"),
            Self::ZoomOut => match current() {
                Language::Japanese => "縮小",
                Language::German => "Verkleinern",
                _ => t("缩小", "Zoom out"),
            },
            Self::ZoomIn => match current() {
                Language::Japanese => "拡大",
                Language::German => "Vergrößern",
                _ => t("放大", "Zoom in"),
            },
        }
    }

    fn artwork(self) -> IconSource {
        // View history uses an arrow with a stem. The shorter chevrons are
        // reserved for changing a page, independent of the camera history.
        let index = match self {
            Self::Back => 0,
            Self::Forward => 1,
            Self::ZoomOut => 2,
            Self::ZoomIn => 3,
            Self::PreviousTags => return IconSource::builtin(IconKind::ChevronLeft),
            Self::NextTags => return IconSource::builtin(IconKind::ChevronRight),
            Self::Fit => return IconSource::builtin(IconKind::Compass),
            Self::Select => return IconSource::builtin(IconKind::Expand),
        };
        // Reuse the same SVG sources throughout a camera flight. The button
        // paints its own moving lights and shadows over GPUI's cached masks.
        thread_local! {
            static GLYPHS: [IconSource; 4] = [
                "M20 12H4M11 5l-7 7 7 7",
                "M4 12H20M13 5l7 7-7 7",
                "M17.5 10.5a7 7 0 1 1 -14 0 7 7 0 1 1 14 0ZM16 16l5 5M7.5 10.5h6",
                "M17.5 10.5a7 7 0 1 1 -14 0 7 7 0 1 1 14 0ZM16 16l5 5M7.5 10.5h6m-3-3v6",
            ].map(|path| IconSource::svg(format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{path}" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/></svg>"#
            ).into_bytes()));
        }
        GLYPHS.with(|icons| icons[index].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_actions_leave_room_for_back_at_small_window_sizes() {
        use Language::*;
        // Use the inner panel widths after the hub and page padding.
        for lang in [German, English, Japanese, Chinese] {
            assert!(icon_actions(563., true, lang, true, 4));
            assert!(!icon_actions(1140., false, lang, true, 4));
            assert!(!icon_actions(1430., false, lang, true, 6));
        }
        assert!(icon_actions(644., true, Japanese, true, 4));
        assert!(!icon_actions(814., true, English, true, 4));
        assert!(icon_actions(814., true, German, true, 6));
        assert!(!icon_actions(814., true, German, false, 4));
    }

    #[test]
    fn map_navigation_masks_render_and_zoom_in_adds_a_vertical_stroke() {
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        let masks = [
            MapTool::Back,
            MapTool::Forward,
            MapTool::ZoomOut,
            MapTool::ZoomIn,
        ]
        .map(|tool| {
            let IconSource::Svg(data) = tool.artwork() else {
                panic!("expected an SVG for {}", tool.id());
            };
            let image = renderer.render_single_frame(&data, 19. / 24.).unwrap();
            let alpha: Vec<u8> = image
                .as_bytes(0)
                .unwrap()
                .chunks_exact(4)
                .map(|rgba| rgba[3])
                .collect();
            assert!(alpha.contains(&255), "no solid ink for {}", tool.id());
            alpha
        });
        let [back, forward, minus, plus] = masks;
        assert_ne!(back, forward);
        let coverage = |mask: &[u8]| mask.iter().map(|&v| u32::from(v)).sum::<u32>();
        assert!(coverage(&plus) > coverage(&minus));
    }
}

impl AppState {
    pub(super) fn atlas_header_action(
        &self,
        id: &'static str,
        label: &'static str,
        variant: ButtonVariant,
        symbol: Option<IconKind>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(symbol) = symbol else {
            return self.atlas_button(id, label, variant, action, cx);
        };
        let p = self.palette();
        let mut key = Button::new(id.into(), label)
            .focus(&self.focus.get(id, cx))
            .variant(variant)
            .square(true)
            .with_icon(IconSource::builtin(symbol), 17.);
        if id == "atlas:list" {
            key = key.selected(self.atlas.catalog);
        }
        key.on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            action(s, w, cx);
            cx.notify();
        }))
        .into_animated_element(p, self.metrics(), self.reduced)
        .tooltip(move |_, cx| cx.new(|_| ActionTip(label, p)).into())
        .size(px(28.))
        .flex_none()
        .into_any_element()
    }

    pub(super) fn atlas_tool(
        &self,
        tool: MapTool,
        enabled: bool,
        action: impl Fn(&mut Atlas) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tool.id();
        let page = matches!(tool, MapTool::PreviousTags | MapTool::NextTags);
        let shortcut = match tool {
            MapTool::Back => Some("Alt+Left"),
            MapTool::Forward => Some("Alt+Right"),
            _ => None,
        };
        let select = matches!(tool, MapTool::Select);
        let caption = select || matches!(tool, MapTool::Fit);
        let label = if select && self.atlas.select_box {
            t("取消框选", "Cancel")
        } else {
            tool.label()
        };
        let mut button = Button::new(id.into(), label);
        if caption {
            button = button
                .variant(ButtonVariant::Secondary)
                .leading_icon(tool.artwork(), 15.);
            if select {
                button = button.selected(self.atlas.select_box);
            }
        } else {
            button = button
                .variant(ButtonVariant::Ghost)
                .square(true)
                .with_icon(tool.artwork(), if page { 18. } else { 19. });
        }
        button
            .disabled(!enabled)
            .focus(&self.focus.get(id, cx))
            .on_click(cx.listener(move |s, _, _, cx| {
                cx.stop_propagation();
                action(&mut s.atlas);
                cx.notify();
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .when_some(shortcut, |d, key| d.aria_keyshortcuts(key))
            .h(px(if page { 26. } else { 30. }))
            .when(!caption, |d| d.w(px(if page { 26. } else { 30. })))
            .when(caption, |d| d.py_0().px(px(6.)).text_size(px(12.)))
            .flex_none()
            .into_any_element()
    }
}

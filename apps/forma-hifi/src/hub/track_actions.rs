//! Compact actions for the playlist drawer and the local collection.
use super::*;
use crate::i18n::Language;

pub(super) struct DrawerLayout {
    pub compact_header: bool,
    pub compact_tracks: bool,
}

impl DrawerLayout {
    pub fn new(inner_width: f32, language: Language) -> Self {
        // The header has three commands. A row also needs a readable title,
        // the artist and a track number. Switch each group as a unit.
        let (header, row) = match language {
            Language::German => (386., 540.),
            Language::English => (326., 450.),
            Language::Japanese => (340., 466.),
            Language::Chinese => (260., 390.),
        };
        Self {
            compact_header: inner_width < header,
            compact_tracks: inner_width < row,
        }
    }
}

pub(super) fn compact_local_queue(
    width: f32,
    playlist: bool,
    tight: bool,
    language: Language,
) -> bool {
    // Keep space for the song title as the format badge moves out of the
    // subtitle and the controls grow. Playlists add three reorder/remove keys.
    let label_width = match language {
        Language::German => 194.,
        Language::Japanese => 112.,
        Language::English | Language::Chinese => 98.,
    };
    let (button, gap, spec) = if tight { (30., 3., 0.) } else { (36., 8., 116.) };
    let keys = if playlist { 7. } else { 4. };
    let fixed = 16. + 24. + 36. + 3. * gap + (button + gap) * keys + spec;
    width - fixed - label_width < 154.
}

struct TrackTip(&'static str, ControlPalette);

impl gpui::Render for TrackTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("hub:track:action-tip")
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

pub(super) trait TrackAction {
    fn compact_icon(self, compact: bool, icon: impl FnOnce() -> IconSource) -> Self;
}

impl TrackAction for Button {
    fn compact_icon(self, compact: bool, icon: impl FnOnce() -> IconSource) -> Self {
        // Button keeps its full accessible name, focus and pressed state.
        if compact { self.with_icon(icon(), 17.) } else { self }
    }
}

pub(super) fn compact_key(
    key: gpui::Stateful<gpui::Div>,
    label: &'static str,
    p: ControlPalette,
) -> gpui::Stateful<gpui::Div> {
    key.size(px(30.)).p_0().flex_none()
        .tooltip(move |_, cx| cx.new(|_| TrackTip(label, p)).into())
}

/// Put the plus sign on the exact line that receives the new track.
pub(super) fn queue_glyph(place: QueuePlacement) -> IconSource {
    thread_local! {
        static GLYPHS: [IconSource; 2] = [
            "M3 5H11M3 12H21M3 19H21M18 2V8M15 5H21",
            "M3 5H21M3 12H21M3 19H11M18 16V22M15 19H21",
        ].map(|path| IconSource::svg(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{path}" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/></svg>"#
        ).into_bytes()));
    }
    GLYPHS.with(|icons| icons[usize::from(place == QueuePlacement::Tail)].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_drawer_keeps_room_for_titles_and_wide_drawer_keeps_labels() {
        for lang in [Language::German, Language::English, Language::Japanese, Language::Chinese] {
            let narrow = DrawerLayout::new(296., lang);
            assert!(narrow.compact_tracks);
            assert_eq!(narrow.compact_header, lang != Language::Chinese);
            let wide = DrawerLayout::new(650., lang);
            assert!(!wide.compact_header && !wide.compact_tracks);
        }
    }

    #[test]
    fn local_queue_keeps_short_labels_when_they_fit() {
        assert!(compact_local_queue(536., true, true, Language::German));
        assert!(!compact_local_queue(686., true, true, Language::Chinese));
        // The first non-tight row regains a full format badge, too.
        assert!(compact_local_queue(720., true, false, Language::German));
        assert!(compact_local_queue(575., false, false, Language::German));
        assert!(!compact_local_queue(940., true, false, Language::German));
    }

    #[test]
    fn both_queue_positions_have_distinct_ink_at_button_size() {
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        let [next, tail] = [QueuePlacement::Next, QueuePlacement::Tail].map(|place| {
            let IconSource::Svg(data) = queue_glyph(place) else { panic!("expected queue SVG") };
            let image = renderer.render_single_frame(&data, 17. / 24.).unwrap();
            let mask: Vec<u8> = image.as_bytes(0).unwrap().chunks_exact(4).map(|p| p[3]).collect();
            assert!(mask.iter().any(|&v| v > 180));
            mask
        });
        assert_ne!(next, tail);
    }
}

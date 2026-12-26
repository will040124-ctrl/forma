//! One focus boundary for the two local editing surfaces. Closing restores the
//! originating workspace; keystrokes in the fields never control playback.
use super::*;

pub(crate) struct Editor {
    pub(crate) open: bool,
    studio: bool,
    focus: gpui::FocusHandle,
    reveal: MotionValue,
}

impl Editor {
    pub(crate) fn new(cx: &mut Context<AppState>) -> Self {
        Self {
            open: false,
            studio: false,
            focus: cx.focus_handle(),
            reveal: MotionValue::new(0., forma_ui::MotionPreset::Precision).with_bounded_spring(),
        }
    }
    pub(crate) fn tick(&mut self, dt: f32, reduced: bool) -> bool {
        self.reveal.set_reduced(reduced);
        self.reveal.retarget(if self.open { 1. } else { 0. });
        self.reveal.step(dt * 1.18)
    }
    pub(crate) fn visible(&self) -> bool {
        self.open || self.reveal.value() > 0.001
    }
}

impl AppState {
    pub(crate) fn open_editor(&mut self, studio: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.close_search(cx);
        self.close_control_center(cx);
        self.hub_focus_pending = false;
        if !self.editor.open || self.editor.studio != studio {
            self.editor.studio = studio;
            self.editor.open = true;
            if studio {
                self.begin_workshop(cx);
            } else {
                self.begin_clips(cx);
            }
        }
        self.editor.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clips.cancel_wave();
        self.editor.open = false;
        if self.immersive.enabled {
            self.immersive.stage_focus.focus(w, cx);
        } else {
            self.hub_focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(crate) fn open_download_center(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.search_open {
            self.close_search(cx);
        }
        self.open_sound_preferences(w, cx);
        self.pick_preference(6, cx);
        self.downloads.view = crate::downloads::View::Tasks;
        self.downloads.limit = 50;
        cx.notify();
    }

    pub(crate) fn open_sound_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_control_center(cx);
        if self.immersive.enabled {
            self.set_immersive(false, w, cx);
        }
        self.pick_preference(0, cx);
        self.open_canvas_page(3, cx);
        self.hub_focus.focus(w, cx);
        cx.notify();
    }

    #[cfg(windows)]
    pub(crate) fn preview_controls(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_sound_preferences(w, cx);
        self.pick_preference(1, cx);
    }

    pub(crate) fn editor_shortcut(
        &self,
        studio: bool,
        id: &'static str,
        small: bool,
        p: ControlPalette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (title, icon) = if studio {
            (
                crate::i18n::text("歌词工作室", "Lyric Studio"),
                IconKind::Lyrics,
            )
        } else {
            (
                crate::i18n::text("片段收藏", "Saved clips"),
                IconKind::WaveScan,
            )
        };
        let source = IconSource::builtin(icon);
        let b = Button::new(id.into(), title).variant(ButtonVariant::Recessed);
        let b = if small {
            b.with_icon(source, 16.).square(true)
        } else {
            b.leading_icon(source, 14.)
        };
        b.on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            s.open_editor(studio, w, cx);
        }))
        .into_animated_element(p, self.metrics(), self.reduced)
        .aria_label(title)
        .when(!small, |d| d.px(px(11.)).text_size(px(12.5)))
        .into_any_element()
    }

    /// One quiet tool row, with text underneath the icons. This leaves the
    /// full width of each cell for words such as "Liedtextstudio".
    pub(crate) fn editor_shortcuts(&self, cx: &Context<Self>) -> AnyElement {
        use crate::i18n::text as tr;
        use forma_ui::{ControlFeedback, Icon, ReliefKind, ReliefMotion};
        let p = self.palette();
        let actions = [
            (
                "center:clips",
                IconKind::WaveScan,
                tr("片段", "Clips"),
                tr("片段收藏", "Saved clips"),
            ),
            (
                "center:studio",
                IconKind::Lyrics,
                tr("歌词工作室", "Lyric Studio"),
                tr("歌词工作室", "Lyric Studio"),
            ),
            (
                "center:scene-studio",
                IconKind::Sliders,
                tr("主题工作台", "Theme Studio"),
                tr("主题工作台", "Theme Studio"),
            ),
        ];
        let mut row = div()
            .w_full()
            .min_w_0()
            .flex_none()
            .flex()
            .items_center()
            .p(px(3.));
        for (i, (id, kind, label, title)) in actions.into_iter().enumerate() {
            if i > 0 {
                row = row.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(23.))
                        .bg(rgb(p.text).opacity(0.095)),
                );
            }
            let caption = if i == 0 && crate::i18n::current() == crate::i18n::Language::Chinese {
                title
            } else {
                label
            };
            let motion = ReliefMotion::default();
            let content = div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(Icon::builtin(kind, 17., p.text).relief(motion.clone(), p).into_element())
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_center()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(p.text).opacity(0.9))
                        .child(caption),
                );
            row = row.child(
                div()
                    .id(id)
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py(px(8.))
                    .px(px(2.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(gpui::rgba(0))
                    .role(gpui::Role::Button)
                    .aria_label(title)
                    .tab_index(0)
                    .cursor_pointer()
                    .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                    .relief_feedback(p, false, self.reduced, ReliefKind::Inscription, motion.clone())
                    .on_click(cx.listener(move |state, _: &gpui::ClickEvent, w, cx| {
                        cx.stop_propagation();
                        if i == 2 {
                            state.open_theme_studio(
                                state.lyric_style == crate::lyrics_page::LyricStyle::Nebbia,
                                w,
                                cx,
                            );
                        } else {
                            state.open_editor(i == 1, w, cx);
                        }
                    }))
                    .child(motion.wrap(content)),
            );
        }
        row.into_any_element()
    }

    pub(crate) fn render_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let studio = self.editor.studio;
        let t = self.editor.reveal.value().clamp(0., 1.);
        let view = window.viewport_size();
        let top = if self.immersive.stage_visible() {
            0.
        } else {
            self.content_top
        };
        let vw = f32::from(view.width);
        let vh = f32::from(view.height) - top;
        let compact = vw < 780. || vh < 540.;
        let margin = if compact { 10. } else { 26. };
        let pad = if compact { 12. } else { 21. };
        let bar = if compact { 47. } else { 58. };
        let width = (vw - 2. * margin).clamp(1., 986.);
        let height = (vh - 2. * margin).clamp(1., 660.);
        let (w, h) = ((width - 2. * pad).max(1.), (height - bar - pad).max(1.));
        let (title, kind) = if studio {
            (
                crate::i18n::text("歌词工作室", "Lyric Studio"),
                IconKind::Lyrics,
            )
        } else {
            (
                crate::i18n::text("片段收藏", "Saved clips"),
                IconKind::WaveScan,
            )
        };
        let main = if studio {
            self.render_workshop(w, h, window, cx)
        } else {
            self.render_clips(w, h, window, cx)
        };
        let (song, artist) = self.stage_metadata();
        let meta = if artist.trim().is_empty() {
            song
        } else {
            format!("{song}  ·  {artist}")
        };
        let header = div()
            .w_full()
            .h(px(bar))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(Icon::builtin(kind, 19., p.accent).into_element())
            .child(
                div()
                    .flex_none()
                    .text_size(px(if compact { 17. } else { 20. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.text))
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(rgb(p.text_muted))
                    .child(meta),
            )
            .child(
                Button::new("editor:close".into(), crate::i18n::text("关闭", "Close"))
                    .with_icon(IconSource::builtin(IconKind::Close), 15.)
                    .square(true)
                    .variant(ButtonVariant::Recessed)
                    .on_click(cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.dismiss_editor(w, cx)
                    }))
                    .into_animated_element(p, self.metrics(), self.reduced)
                    .aria_keyshortcuts("Escape"),
            );
        let panel = div()
            .id("editor:panel")
            .absolute()
            .top(px((vh - height) * 0.5 + 18. * (1. - t)))
            .left(px((vw - width) * 0.5))
            .w(px(width))
            .h(px(height))
            .px(px(pad))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(if compact { 18. } else { 24. }))
            .occlude()
            .track_focus(&self.editor.focus)
            .opacity(t)
            .role(gpui::Role::Dialog)
            .aria_label(title)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                GlassSheet::new("editor-glass".into(), GlassTier::Sheet)
                    .material_config(
                        self.surfaces.sheet(SurfaceTarget::Search, self.reduced)
                            .with_body_opacity(0.98)
                            .with_optics_intensity(0.28),
                    )
                    .backdrop(self.surface_backdrop(self.immersive.enabled))
                    .radius(if compact { 18. } else { 24. })
                    .background(p),
            )
            .child(header)
            .child(
                div()
                    .w(px(w))
                    .h(px(h))
                    .relative()
                    .overflow_hidden()
                    .child(main),
            )
            .when(!self.editor.open, |d| {
                d.child(div().absolute().inset_0().occlude())
            });
        div()
            .id("editor:overlay")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(px(top))
            .bg(color_alpha(0x08121a, (t * 100.) as u32))
            .occlude()
            .on_click(cx.listener(|s, _, w, cx| {
                cx.stop_propagation();
                s.dismiss_editor(w, cx)
            }))
            .child(panel)
            .into_any_element()
    }
}

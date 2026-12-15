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

    pub(crate) fn open_sound_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_control_center(cx);
        if self.immersive.enabled {
            self.set_immersive(false, w, cx);
        }
        self.settings_section = 0;
        self.hub_settings_scroll.set_offset(Default::default());
        self.open_canvas_page(3, cx);
        self.hub_focus.focus(w, cx);
        cx.notify();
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
            ("歌词工作室", IconKind::Lyrics)
        } else {
            ("片段收藏", IconKind::WaveScan)
        };
        let source = IconSource::builtin(icon);
        let b = Button::new(id.into(), title)
            .pill()
            .variant(if id.starts_with("dock:") {
                ButtonVariant::Ghost
            } else {
                ButtonVariant::Recessed
            });
        let b = if small {
            b.with_icon(source, 16.).square(true)
        } else {
            b.leading_icon(source, 14.)
        };
        b.on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            s.open_editor(studio, w, cx);
        }))
        .into_element(p, self.metrics())
        .aria_label(title)
        .when(!small, |d| d.px(px(11.)).text_size(px(12.5)))
        .into_any_element()
    }

    pub(crate) fn editor_shortcuts(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(7.))
            .flex_wrap()
            .child(self.editor_shortcut(false, "center:clips", false, p, cx))
            .child(self.editor_shortcut(true, "center:studio", false, p, cx))
            .into_any_element()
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
            ("歌词工作室", IconKind::Lyrics)
        } else {
            ("片段收藏", IconKind::WaveScan)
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
                Button::new("editor:close".into(), "关闭")
                    .with_icon(IconSource::builtin(IconKind::Close), 15.)
                    .pill()
                    .square(true)
                    .variant(ButtonVariant::Recessed)
                    .on_click(cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.dismiss_editor(w, cx)
                    }))
                    .into_element(p, self.metrics())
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
                        SurfaceMaterialConfig::new(self.surfaces.get(SurfaceTarget::Search))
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

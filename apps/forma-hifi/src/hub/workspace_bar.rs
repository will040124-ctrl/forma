//! Borderless Glass-Etched Hi-Fi Acoustic Console rendered directly on the
//! Play card's Optical Liquid Glass surface — zero nested boxes, 100% width
//! razor-thin spectrum, precision segmented dB scale, and open-glass Lissajous scope.

use forma_ui::{ControlFeedback, IconKind, ReliefKind, ReliefMotion};
use gpui::{
    Bounds, Corners, PaintQuad, Pixels, Point, canvas, div, linear_color_stop, linear_gradient,
    prelude::*, px, rgb, rgba, size, AnyElement, Context, FontWeight,
};

use super::layout::{HubLayout, WorkspaceLayoutConfig, WorkspacePreset};
use crate::state::AppState;
use crate::visual::{db_from_linear, meter_ratio, Goniometer};

use super::{ENTITY_COUNT, smooth_progress};
use forma_ui::MotionValue;
use super::navigation::transition;

/// The two meter styles share a shallow cut in the host. Light the entire
/// channel once, including the unlit portion, never each segment's outline.
pub(super) fn meter_channel(
    p: forma_ui::ControlPalette,
    material: forma_ui::SurfaceMaterial,
    radius: f32,
) -> gpui::Canvas<()> {
    let mut inset = forma_ui::SurfaceInset::instrument(!p.is_dark(), material);
    inset.softness = 2.2;
    inset.coverage *= 1.40;
    inset.occlusion *= 1.44;
    canvas(
        |_, _, _| (),
        move |b, _, w, _| forma_ui::paint_surface_inset(w, b, radius, inset),
    )
    .absolute()
    .inset_0()
}

pub(super) fn meter_ink(ink: gpui::Rgba) -> gpui::Background {
    linear_gradient(
        180.,
        linear_color_stop(ink.blend(rgb(0xfffbf2).opacity(0.13)), 0.),
        linear_color_stop(ink.blend(rgb(0x150f0b).opacity(0.10)), 1.),
    )
}

pub(crate) struct WorkspaceMotion {
    // One contribution per layout keeps both position and velocity when
    // redirected to a third layout. Rectangles use the current viewport.
    weights: [MotionValue; WorkspacePreset::ALL.len()],
    pending: Option<WorkspacePreset>,
}

impl WorkspaceMotion {
    pub fn new(active: WorkspacePreset) -> Self {
        Self {
            weights: WorkspacePreset::ALL.map(|preset| transition(f32::from(preset == active))),
            pending: None,
        }
    }

    fn retarget(&mut self, target: WorkspacePreset) {
        for (preset, weight) in WorkspacePreset::ALL.into_iter().zip(&mut self.weights) {
            weight.retarget(f32::from(preset == target));
        }
    }

    fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        let mut active = self.pending.is_some();
        for motion in &mut self.weights {
            motion.set_reduced(reduced);
            active |= motion.step(dt);
        }
        active
    }

    fn weights(&self) -> [f32; WorkspacePreset::ALL.len()] {
        let weights = self.weights.map(|m| m.value().max(0.));
        let total = weights.iter().sum::<f32>().max(f32::EPSILON);
        weights.map(|v| v / total)
    }

    pub(super) fn opacity(&self, index: usize, config: &WorkspaceLayoutConfig) -> f32 {
        let visibility: f32 = config.presets.iter().zip(self.weights())
            .filter_map(|(grid, weight)| grid.visible[index].then_some(weight))
            .sum();
        smooth_progress(visibility, 0.08, 0.92)
    }

    pub(super) fn layout(
        &self, viewport: [f32; 2], target: WorkspacePreset, config: &WorkspaceLayoutConfig,
    ) -> HubLayout {
        let mut layout = HubLayout::for_viewport_with(viewport, target, config);
        if self.weights.iter().all(MotionValue::is_settled) {
            return layout;
        }
        let mut cards = [[0.; 4]; ENTITY_COUNT];
        let mut visible = [0.; ENTITY_COUNT];
        for (preset, weight) in WorkspacePreset::ALL.into_iter().zip(self.weights()) {
            if weight == 0. {
                continue;
            }
            let other;
            let source = if preset == target {
                &layout
            } else {
                other = HubLayout::for_viewport_with(viewport, preset, config);
                &other
            };
            for i in 0..ENTITY_COUNT {
                // Hidden slots have no meaningful destination. Cards leave
                // and enter at the centre of their last visible geometry.
                if !source.visible[i] {
                    continue;
                }
                visible[i] += weight;
                for (sum, value) in cards[i].iter_mut().zip(source.cards[i]) {
                    *sum += weight * value;
                }
            }
        }
        for i in 0..ENTITY_COUNT {
            if visible[i] <= f32::EPSILON {
                continue;
            }
            let [x, y, w, h] = cards[i].map(|v| v / visible[i]);
            let inset = 0.04 * (1. - visible[i].min(1.));
            let scale = 1. - 2. * inset;
            layout.cards[i] = [x + inset * w, y + inset * h, w * scale, h * scale];
        }
        layout
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[cfg(windows)]
    #[gpui::test]
    fn menu_returns_focus_and_workspaces_are_keyboard_reachable(cx: &mut gpui::TestAppContext) {
        use gpui::{Entity, InputEvent, KeyUpEvent, Keystroke, Render, Window};

        struct Header(Entity<AppState>);
        impl Render for Header {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.update(cx, |s, cx| {
                    div().id("header").size_full().track_focus(&s.immersive.stage_focus)
                        .on_key_down(cx.listener(AppState::handle_main_key))
                        .child(s.navigation_trigger(cx))
                        .child(s.workspace_switcher(cx))
                        .children(s.navigation_menu(cx))
                })
            }
        }
        let root = tempfile::tempdir().unwrap();
        let state = cx.new(|cx| AppState::new(cx, root.path().into()));
        state.update(cx, |s, _| {
            s.reduced = true;
            s.content_top = 38.;
            s.hub_page_open = false;
            s.workspace_preset = WorkspacePreset::Listening;
            s.workspace_motion = WorkspaceMotion::new(s.workspace_preset);
        });
        let win = cx.open_window(size(px(640.), px(420.)), |_, _| Header(state.clone()));
        cx.run_until_parked();
        let press = |cx: &mut gpui::TestAppContext, key: &'static str| {
            cx.simulate_keystrokes(win.into(), key);
            win.update(cx, |_, w, cx| {
                let up = KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() };
                w.dispatch_event(up.to_platform_input(), cx);
                w.refresh();
            }).unwrap();
            cx.run_until_parked();
        };
        win.update(cx, |_, w, cx| state.read(cx).immersive.stage_focus.clone().focus(w, cx)).unwrap();
        press(cx, "tab");
        let trigger = win.update(cx, |_, w, cx| w.focused(cx).unwrap()).unwrap();
        for (key, index) in [("enter", 0), ("right", 1), ("down", 4), ("shift-tab", 3),
            ("end", 11), ("home", 0), ("left", 11)]
        {
            press(cx, key);
            state.update(cx, |s, _| assert_eq!(s.library_nav.menu, Some(index), "{key}"));
        }
        press(cx, "escape");
        win.update(cx, |_, w, _| assert!(trigger.is_focused(w))).unwrap();
        press(cx, "tab");
        win.update(cx, |_, w, cx| {
            state.update(cx, |s, cx| assert!(s.focus.get("workspace.0", cx).is_focused(w)));
        }).unwrap();
        press(cx, "right");
        press(cx, "space");
        win.update(cx, |_, w, cx| state.update(cx, |s, cx| {
            assert!(s.focus.get("workspace.1", cx).is_focused(w));
            assert_eq!(s.workspace_motion.pending, Some(WorkspacePreset::Studio));
        })).unwrap();
    }

    #[test]
    fn workspace_cards_and_hidden_slots_stay_in_sync_at_each_refresh_rate() {
        use WorkspacePreset::{Focus, Listening, Studio};
        let mut config = WorkspaceLayoutConfig::default();
        config.grid_mut(Studio).swap_entities(0, 3);
        let sample = |fps: usize| {
            let mut motion = WorkspaceMotion::new(Listening);
            let mut trace = Vec::new();
            for preset in [Studio, Focus, Listening, Focus, Studio] {
                motion.retarget(preset);
                for _ in 0..fps / 12 {
                    motion.advance(1. / fps as f32, false);
                }
                for viewport in [[640., 420.], [1440., 900.]] {
                    let layout = motion.layout(viewport, preset, &config);
                    for (i, rect) in layout.cards.into_iter().enumerate() {
                        let opacity = motion.opacity(i, &config);
                        assert!((0.0..=1.0).contains(&opacity));
                        if opacity > 0. {
                            assert!(rect[2] > 0. && rect[3] > 0.);
                        }
                        trace.extend(rect);
                        trace.push(opacity);
                    }
                }
            }
            motion.advance(0., true);
            assert_eq!(motion.opacity(4, &config), 0.);
            assert_eq!(motion.opacity(2, &config), 1.);
            assert!(!motion.advance(1. / fps as f32, false));
            trace
        };
        let reference = sample(60);
        for fps in [120, 144] {
            let actual = sample(fps);
            for (a, b) in reference.iter().zip(actual) {
                assert!((a - b).abs() < 0.002, "{fps} Hz: {a} vs {b}");
            }
        }
    }
}

impl AppState {
    pub fn set_workspace_preset(&mut self, preset: WorkspacePreset, cx: &mut Context<Self>) {
        if self.immersive.enabled || self.immersive.sheet_open || self.search_open || self.login_open
            || self.overlay.read(cx).is_visible() || self.has_library_modal_open()
        { return; }
        self.library_nav.dismiss_menu();
        self.workspace_motion.pending = Some(preset);
        cx.notify();
    }

    pub(super) fn workspace_tick(&mut self, dt: f32, cx: &mut Context<Self>) -> bool {
        if self.hub_play_handoff.is_none()
            && let Some(preset) = self.workspace_motion.pending.take()
        {
            // Returning to the canvas and changing its layout share a frame.
            if self.hub_page_target.is_some() || self.hub_card_focus.is_some() {
                self.play_return = None;
                self.page_origin_camera = None;
                self.unfocus(cx);
            }
            if preset != self.workspace_preset {
                self.workspace_motion.retarget(preset);
                self.workspace_preset = preset;
                self.workspace_layout.active = preset;
                self.workspace_layout.save();
                self.hub_acoustic_mode = preset == WorkspacePreset::Studio;
                self.hub_edit_drag = None;
            }
            self.recenter_overview(cx);
        }
        self.workspace_motion.advance(dt, self.reduced)
    }

    pub(crate) fn workspace_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let secondary = if self.hub_playback_exposes_desktop() {
            palette.glass_text_muted()
        } else {
            palette.text_muted
        };
        let selected = self.workspace_motion.pending.unwrap_or(self.workspace_preset);
        let width = 68.;
        // Press only the chosen layout. The spring still drives the cards.
        div().relative().flex_none().flex().items_center().p(px(2.))
            .children(WorkspacePreset::ALL.into_iter().map(|preset| {
                let active = preset == selected;
                let index = preset.index();
                let focus = self.focus.get(format!("workspace.{index}"), cx).tab_stop(true);
                let motion = ReliefMotion::default();
                div().id(gpui::ElementId::named_usize("workspace", index))
                    .relative().role(gpui::Role::Button)
                    .aria_label(preset.label_zh()).aria_keyshortcuts(preset.shortcut_hint())
                    .aria_toggled(if active { gpui::Toggled::True } else { gpui::Toggled::False })
                    .track_focus(&focus)
                    .w(px(width)).h(px(30.)).flex_none().flex().items_center().justify_center()
                    .rounded(px(9.)).border_1().border_color(rgba(0))
                    .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                    .text_size(px(11.5)).cursor_pointer()
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(rgb(if active { palette.text } else { secondary }))
                    .relief_feedback(palette, active, self.reduced, ReliefKind::Inscription, motion.clone())
                    .on_key_down(cx.listener(move |s, event: &gpui::KeyDownEvent, window, cx| {
                        if event.keystroke.modifiers.modified() { return; }
                        let count = WorkspacePreset::ALL.len();
                        let next = match event.keystroke.key.as_str() {
                            "left" => (index + count - 1) % count,
                            "right" => (index + 1) % count,
                            "home" => 0,
                            "end" => count - 1,
                            _ => return,
                        };
                        cx.stop_propagation();
                        s.focus.get(format!("workspace.{next}"), cx).focus(window, cx);
                    }))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        if !matches!(event, gpui::ClickEvent::Keyboard(_)) {
                            this.hub_focus.focus(window, cx);
                        }
                        this.set_workspace_preset(preset, cx);
                    }))
                    .child(motion.wrap(motion.lettering(
                        preset.label_zh(), if active { palette.text } else { secondary }, palette,
                    )))
            })).into_any_element()
    }

    pub fn recenter_overview(&mut self, cx: &mut Context<Self>) {
        let zoom = self.fit_zoom();
        self.hub_canvas.focus([0.0, 0.0], zoom);
        cx.notify();
    }

    pub fn render_acoustic_toggle_button(&self, cx: &mut Context<Self>) -> AnyElement {
        use forma_ui::{Button, ButtonVariant, IconSource};
        let active = self.hub_acoustic_mode;
        let (label, glyph) = if active {
            (crate::i18n::text("封面", "Cover"), IconKind::Disc)
        } else {
            (crate::i18n::text("声学", "Audio"), IconKind::Sliders)
        };
        Button::new("hub:play:acoustics-toggle".into(), label)
            .variant(if active { ButtonVariant::Tinted } else { ButtonVariant::Ghost })
            .leading_icon(IconSource::builtin(glyph), 13.)
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.hub_acoustic_mode = !this.hub_acoustic_mode;
                cx.notify();
            }))
            .into_animated_element(self.palette(), self.metrics(), self.reduced)
            .absolute().top(px(14.)).right(px(14.))
            .h(px(28.)).px(px(7.)).py_0().text_size(px(11.))
            .into_any_element()
    }

    /// Borderless Glass-Etched Acoustic Console: draws directly on the Play
    /// card's Optical Liquid Glass surface with hairline typography and zero
    /// nested white/gray cards.
    pub fn render_glass_acoustic_console(&self, w: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let snap = &self.snap;
        let light = self.theme_light;
        let hairline = if light {
            rgba(0x00000018)
        } else {
            rgba(0xffffff1a)
        };
        let muted_ink = palette.text_muted;
        let primary_ink = palette.text;
        let accent = palette.accent;
        let pad_x = (w * 0.055).clamp(18.0, 34.0);
        let short = h < 344.0;
        let slim = w - 2.0 * pad_x < 425.0;
        let pad_y = if short { 10.0 } else { (h * 0.045).clamp(16.0, 26.0) };

        let (title, artist) = self.stage_metadata();
        let cover = self.active_play_cover();
        let mode_text = match snap.mode {
            forma_audio::OutputMode::Exclusive => crate::i18n::text("WASAPI 独占", "WASAPI exclusive"),
            forma_audio::OutputMode::Shared => crate::i18n::text("WASAPI 共享", "WASAPI shared"),
        };
        let codec = if snap.spec.codec.is_empty() {
            "PCM"
        } else {
            snap.spec.codec.as_str()
        };
        let bit_rate = format!(
            "{}  {}‑bit / {:.1} kHz",
            codec,
            snap.spec.bit_depth.max(16),
            snap.spec.sample_rate as f64 / 1000.0
        );

        // Full-width adaptive razor-thin RTA spectrum etched directly on glass.
        let bands = self.bands.clone();
        let peaks = self.peaks.values().to_vec();
        let playing = snap.playing;
        let spectrum_h = if short { (h * 0.28).clamp(36.0, 84.0) } else { (h * 0.30).clamp(92.0, 185.0) };
        let rta_canvas = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window, _| {
                let bw = f32::from(bounds.size.width).max(1.0);
                let bh = f32::from(bounds.size.height).max(1.0);
                let ox = f32::from(bounds.origin.x);
                let oy = f32::from(bounds.origin.y);

                // Horizon baseline separating the main RTA bars (76%) from the
                // mirrored glass reflection below (24%).
                let horizon_y = oy + bh * 0.76;
                let refl_h = (bh * 0.24).max(8.0);
                let main_h = (horizon_y - oy - 6.0).max(20.0);

                let grid_col = if light {
                    rgba(0x0000000c)
                } else {
                    rgba(0xffffff0e)
                };
                for frac in [0.28f32, 0.54, 0.78] {
                    let y = oy + main_h * frac;
                    window.paint_quad(PaintQuad {
                        bounds: Bounds {
                            origin: Point { x: px(ox), y: px(y) },
                            size: size(px(bw), px(1.0)),
                        },
                        corner_radii: Corners::default(),
                        background: grid_col.into(),
                        border_widths: gpui::Edges::default(),
                        border_color: rgba(0x00000000).into(),
                        border_style: gpui::BorderStyle::Solid,
                    });
                }
                // Crisp horizon hairline
                window.paint_quad(PaintQuad {
                    bounds: Bounds {
                        origin: Point { x: px(ox), y: px(horizon_y) },
                        size: size(px(bw), px(1.0)),
                    },
                    corner_radii: Corners::default(),
                    background: if light { rgba(0x0000001c) } else { rgba(0xffffff22) }.into(),
                    border_widths: gpui::Edges::default(),
                    border_color: rgba(0x00000000).into(),
                    border_style: gpui::BorderStyle::Solid,
                });

                // 64-bar Gaussian-smoothed micro-column spectrum filling 100% width
                // with luminous tips, peak-hold caps, and mirrored water reflection.
                let bar_count: usize = if bw >= 420.0 { 64 } else { 44 };
                let gap = 2.5_f32;
                let bar_w = ((bw - gap * (bar_count.saturating_sub(1)) as f32) / bar_count as f32)
                    .max(2.0);
                let src_len = bands.len().max(1);
                let sample_band = |arr: &[f32], pos: f32| -> f32 {
                    let lo = (pos.floor() as usize).min(src_len - 1);
                    let hi = (lo + 1).min(src_len - 1);
                    let f = pos - pos.floor();
                    arr.get(lo).copied().unwrap_or(0.0) * (1.0 - f)
                        + arr.get(hi).copied().unwrap_or(0.0) * f
                };
                for i in 0..bar_count {
                    let t = if bar_count > 1 {
                        i as f32 / (bar_count - 1) as f32
                    } else {
                        0.0
                    };
                    let fidx = t * (src_len.saturating_sub(1)) as f32;
                    // 3-tap Gaussian smoothing across adjacent bins for fluid silhouette
                    let raw_level = if playing {
                        let c = sample_band(&bands, fidx);
                        let l = sample_band(&bands, (fidx - 0.65).max(0.0));
                        let r = sample_band(&bands, (fidx + 0.65).min((src_len - 1) as f32));
                        (c * 0.56 + (l + r) * 0.22).powf(0.88).clamp(0.0, 1.0)
                    } else {
                        0.025
                    };
                    let peak = if playing {
                        sample_band(&peaks, fidx).powf(0.88).clamp(raw_level, 1.0)
                    } else {
                        0.025
                    };

                    let x = ox + i as f32 * (bar_w + gap);
                    let bar_h = (raw_level * main_h).max(2.0);
                    let y = horizon_y - bar_h;

                    // Luminous vertical gradient: bright pearl tip -> vivid accent -> translucent base
                    let tip_col = if light {
                        rgb(accent).opacity(0.95)
                    } else {
                        rgb(0xf4f9ff).opacity(0.92)
                    };
                    let mid_col = rgb(accent).opacity(if light { 0.36 } else { 0.42 });
                    let bar_grad = linear_gradient(
                        180.0,
                        linear_color_stop(tip_col, 0.0),
                        linear_color_stop(mid_col, 1.0),
                    );
                    let r_cap = (bar_w * 0.48).min(2.2);
                    window.paint_quad(PaintQuad {
                        bounds: Bounds {
                            origin: Point { x: px(x), y: px(y) },
                            size: size(px(bar_w), px(bar_h)),
                        },
                        corner_radii: Corners {
                            top_left: px(r_cap),
                            top_right: px(r_cap),
                            bottom_left: px(0.5),
                            bottom_right: px(0.5),
                        },
                        background: bar_grad.into(),
                        border_widths: gpui::Edges::default(),
                        border_color: rgba(0x00000000).into(),
                        border_style: gpui::BorderStyle::Solid,
                    });

                    // Soft mirrored glass reflection below horizon
                    let ref_bar_h = (raw_level * refl_h * 0.85).max(1.5);
                    let refl_grad = linear_gradient(
                        180.0,
                        linear_color_stop(rgb(accent).opacity(if light { 0.22 } else { 0.28 }), 0.0),
                        linear_color_stop(rgb(accent).opacity(0.0), 1.0),
                    );
                    window.paint_quad(PaintQuad {
                        bounds: Bounds {
                            origin: Point { x: px(x), y: px(horizon_y + 1.5) },
                            size: size(px(bar_w), px(ref_bar_h)),
                        },
                        corner_radii: Corners::all(px(1.0)),
                        background: refl_grad.into(),
                        border_widths: gpui::Edges::default(),
                        border_color: rgba(0x00000000).into(),
                        border_style: gpui::BorderStyle::Solid,
                    });

                    // Floating gravity peak-hold cap
                    if playing && peak > 0.045 {
                        let py = (horizon_y - peak * main_h - 3.5).max(oy);
                        window.paint_quad(PaintQuad {
                            bounds: Bounds {
                                origin: Point { x: px(x), y: px(py) },
                                size: size(px(bar_w), px(2.0)),
                            },
                            corner_radii: Corners::all(px(1.0)),
                            background: rgb(if light { accent } else { 0xffffff }).opacity(0.78).into(),
                            border_widths: gpui::Edges::default(),
                            border_color: rgba(0x00000000).into(),
                            border_style: gpui::BorderStyle::Solid,
                        });
                    }
                }
            },
        )
        .w_full()
        .h(px(spectrum_h));

        let freq_ticks = ["32 Hz", "125 Hz", "500 Hz", "2 kHz", "8 kHz", "16 kHz"];
        let mut freq_row = div().w_full().flex().items_center().justify_between();
        for (i, tick) in freq_ticks.into_iter().enumerate() {
            if w < 294.0 && matches!(i, 1 | 4) { continue; }
            freq_row = freq_row.child(
                div()
                    .font_family("Consolas")
                    .text_size(px(9.5))
                    .text_color(rgb(muted_ink).opacity(0.75))
                    .child(tick),
            );
        }

        // Precision 28-segment broadcast LED dB bar (zero flat yellow progress bars!).
        let left_linear = self.meter.peak_l;
        let right_linear = self.meter.peak_r;
        let left_hold = self.meter_peak_hold[0];
        let right_hold = self.meter_peak_hold[1];

        let segmented_meter = |ch: &'static str, linear: f32, hold: f32| {
            let ratio = meter_ratio(linear);
            let hold_ratio = meter_ratio(hold);
            let db = db_from_linear(linear);
            let segs = 28usize;
            let lit = (ratio * segs as f32).round() as usize;
            let hold_idx = ((hold_ratio * segs as f32).round() as usize).min(segs.saturating_sub(1));
            let unlit_col = if light {
                rgba(0x00000010)
            } else {
                rgba(0xffffff12)
            };

            let mut strip = div()
                .relative()
                .flex_1()
                .h(px(9.0))
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(meter_channel(
                    palette,
                    self.surfaces.get(super::SurfaceTarget::Playback),
                    2.5,
                ));
            for i in 0..segs {
                let frac = i as f32 / segs as f32;
                let seg_col = if frac >= 0.90 {
                    rgb(0xd94848)
                } else if frac >= 0.74 {
                    rgb(0xd89328)
                } else {
                    rgb(accent)
                };
                let is_lit = playing && i < lit;
                let is_hold = playing && hold_ratio > 0.03 && i == hold_idx;
                let bg = if is_hold {
                    rgb(primary_ink).opacity(0.85)
                } else if is_lit {
                    seg_col.opacity(if light { 0.88 } else { 0.94 })
                } else {
                    unlit_col
                };
                strip = strip.child(div().flex_1().h(px(6.8)).rounded(px(1.5)).bg(meter_ink(bg)));
            }

            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(12.0))
                        .font_family("Consolas")
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(muted_ink))
                        .child(ch),
                )
                .child(strip)
                .child(
                    div()
                        .w(px(50.0))
                        .text_right()
                        .font_family("Consolas")
                        .text_size(px(10.0))
                        .text_color(rgb(muted_ink))
                        .child(if !playing || db <= -59.5 {
                            "-∞ dB".to_owned()
                        } else {
                            format!("{db:+.1} dB")
                        }),
                )
        };

        let db_scale = ["-48", "-24", "-12", "-6", "-3", "0 dB"];
        let mut scale_row = div()
            .w_full()
            .pl(px(20.0))
            .pr(px(58.0))
            .flex()
            .items_center()
            .justify_between();
        for tick in db_scale {
            scale_row = scale_row.child(
                div()
                    .font_family("Consolas")
                    .text_size(px(9.0))
                    .text_color(rgb(muted_ink).opacity(0.68))
                    .child(tick),
            );
        }

        let lufs_txt = if playing {
            format!("{:.1}", self.meter.momentary_lufs)
        } else {
            "--.-".to_owned()
        };
        let dr_txt = if playing {
            format!("{:.1}", self.meter.dr_estimate)
        } else {
            "--".to_owned()
        };
        let corr_txt = if playing {
            format!("{:+.2}", self.meter.correlation.clamp(-1.0, 1.0))
        } else {
            "--".to_owned()
        };

        let telemetry_item = |label: &'static str, value: String| {
            div()
                .flex()
                .items_baseline()
                .gap(px(5.0))
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(9.5))
                        .text_color(rgb(muted_ink).opacity(0.75))
                        .child(label),
                )
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(primary_ink))
                        .child(value),
                )
        };

        let gonio_size = (h * 0.17).clamp(66.0, 96.0);
        let gonio = Goniometer::new(gonio_size)
            .colors(
                (accent << 8) | if light { 0xd8 } else { 0xee },
                (muted_ink << 8) | 0x44,
            )
            .data(self.stereo_tap.clone(), playing);

        let eq_status = if self.dsp.peq_enabled {
            crate::ui_format!("10段 EQ · {}", "10-band EQ · {}", self.dsp.peq_preset_name)
        } else {
            crate::i18n::text("DSP 直通", "DSP bypass").to_owned()
        };
        let output = crate::i18n::text("打开完整音频设置", "Audio settings");
        let action = if slim {
            crate::i18n::text("调音 →", "Tune →")
        } else {
            crate::i18n::text("调音与设备 →", "Audio settings →")
        };
        let signal = ReliefMotion::default();
        let eq_ink = if self.dsp.peq_enabled { accent } else { muted_ink };

        div()
            .id("hub:acoustic:console")
            .size_full()
            .px(px(pad_x))
            .py(px(pad_y))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(if short { 5.0 } else { 12.0 }))
            // 1. Compact Header: Cover + Track + Laser-etched Spec (leaves top-right clear for toggle button)
            .child(
                div()
                    .w_full()
                    .pr(px(if w < 245.0 { 96.0 } else { 126.0 }))
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(hairline)
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(match (cover, self.current_sleeve()) {
                        (None, Some(glass)) => Self::glass_cover(glass, if short {34.} else {44.}).into_any_element(),
                        (art, _) => Self::collection_artwork(art, if short {34.} else {44.}, palette),
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(primary_ink))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(rgb(muted_ink))
                                    .child(if slim { artist } else { format!("{artist}  ·  {bit_rate}") }),
                            ),
                    ),
            )
            // 2. Full-width 100% Razor-Thin Log-Scale RTA Spectrum
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h(px(if short { 40.0 } else { 96.0 }))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(6.0))
                    .child(rta_canvas)
                    .when(h >= 225.0, |d| d.child(freq_row)),
            )
            // 3. Segmented Precision dB Meters + Open-Glass Polar Goniometer
            .child(
                div()
                    .w_full()
                    .pt(px(if short { 5.0 } else { 10.0 }))
                    .border_t_1()
                    .border_color(hairline)
                    .flex()
                    .items_center()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(segmented_meter("L", left_linear, left_hold))
                            .child(segmented_meter("R", right_linear, right_hold))
                            .when(!short && w >= 295.0, |d| d.child(scale_row))
                            .when(!short && w >= 300.0, |d| d.child(
                                div()
                                    .pt(px(4.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(if slim { 9.0 } else { 16.0 }))
                                    .child(telemetry_item("LUFS", lufs_txt))
                                    .child(telemetry_item("DR", dr_txt))
                                    .when(w >= 425.0, |d| d.child(telemetry_item("PHASE", corr_txt))),
                            )),
                    )
                    .when(!short && w >= 344.0, |d| d.child(
                        div()
                            .flex_none()
                            .pl(px(14.0))
                            .border_l_1()
                            .border_color(hairline)
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(gonio)
                            .child(
                                div()
                                    .font_family("Consolas")
                                    .text_size(px(9.0))
                                    .text_color(rgb(muted_ink).opacity(0.75))
                                    .child("L · M · R"),
                            ),
                    )),
            )
            // Keep the settings action visible even when the codec or EQ
            // preset is long. The full signal path is available to readers.
            .child(
                div()
                    .id("hub:acoustic:signal-path")
                    .relative()
                    .role(gpui::Role::Button)
                    .aria_label(output)
                    .aria_description(format!("{bit_rate} → {eq_status} → {mode_text}"))
                    .w_full()
                    .flex_none()
                    .min_w_0()
                    .h(px(32.))
                    .px(px(5.))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(rgba(0))
                    .tab_index(0)
                    .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .block_mouse_except_scroll()
                    .relief_feedback(palette, false, self.reduced, ReliefKind::Inscription, signal.clone())
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_sound_preferences(window, cx);
                    }))
                    .child(signal.wrap(
                        div().w_full().min_w_0().flex().items_center().justify_between().gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .font_family("Consolas")
                                    .text_size(px(11.))
                                    .min_w_0().flex_1().overflow_hidden()
                                    .when(w >= 316., |d| d
                                        .child(signal.lettering(if slim {
                                            format!("{codec} {:.1} kHz", snap.spec.sample_rate as f64 / 1000.)
                                        } else { bit_rate }, muted_ink, palette))
                                        .child(signal.lettering("→", muted_ink, palette)))
                                    .when(!slim, |d| d
                                        .child(div().min_w_0().max_w(px(140.))
                                            .child(signal.lettering(eq_status, eq_ink, palette)))
                                        .child(signal.lettering("→", muted_ink, palette)))
                                    .child(div().min_w_0().max_w_full()
                                        .when(w >= 316., |cell| cell.flex_none())
                                        .child(signal.lettering(mode_text, primary_ink, palette))),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .flex_none().child(signal.lettering(action, accent, palette)),
                            ),
                    )),
            )
            .into_any_element()
    }
}

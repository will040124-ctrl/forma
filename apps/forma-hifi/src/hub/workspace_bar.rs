//! Borderless Glass-Etched Hi-Fi Acoustic Console rendered directly on the
//! Play card's Optical Liquid Glass surface — zero nested boxes, 100% width
//! razor-thin spectrum, precision segmented dB scale, and open-glass Lissajous scope.

use forma_ui::{Icon, IconKind};
use gpui::{
    Bounds, Corners, PaintQuad, Pixels, Point, canvas, div, linear_color_stop, linear_gradient,
    prelude::*, px, rgb, rgba, size, AnyElement, Context, FontWeight,
};

use super::layout::WorkspacePreset;
use crate::state::AppState;
use crate::visual::{db_from_linear, meter_ratio, Goniometer};

use super::{ENTITY_COUNT, layout::HubLayout, lerp, rect_lerp, smooth_progress};
use forma_ui::MotionValue;
use super::navigation::transition;

pub(crate) struct WorkspaceMotion {
    mix: MotionValue,
    indicator: MotionValue,
    start: [[f32; 4]; ENTITY_COUNT],
    alpha: [f32; ENTITY_COUNT],
    pending: Option<WorkspacePreset>,
}

impl WorkspaceMotion {
    pub fn new(active: WorkspacePreset) -> Self {
        Self {
            mix: transition(1.0),
            indicator: transition(active.index() as f32),
            start: [[0.0; 4]; ENTITY_COUNT],
            alpha: [0.0; ENTITY_COUNT],
            pending: None,
        }
    }

    pub(super) fn opacity(&self, index: usize, visible: bool) -> f32 {
        let target = if visible { 1.0 } else { 0.0 };
        let t = if visible { smooth_progress(self.mix.value(), 0.18, 0.92) }
            else { smooth_progress(self.mix.value(), 0.0, 0.46) };
        lerp(self.alpha[index], target, t)
    }

    pub(super) fn apply(&self, mut layout: HubLayout) -> HubLayout {
        if self.mix.is_settled() { return layout; }
        let small = |[x,y,w,h]: [f32; 4]| [x + 0.04*w, y + 0.04*h, 0.92*w, 0.92*h];
        for (i, rect) in layout.cards.iter_mut().enumerate() {
            let from = if self.alpha[i] > 0.0 { self.start[i] } else { small(*rect) };
            let to = if layout.visible[i] { *rect } else { small(from) };
            *rect = rect_lerp(from, to, self.mix.value());
        }
        layout
    }
}

impl AppState {
    pub fn set_workspace_preset(&mut self, preset: WorkspacePreset, cx: &mut Context<Self>) {
        if self.immersive.enabled || self.immersive.sheet_open || self.search_open || self.login_open
            || self.overlay.read(cx).is_visible() || self.has_library_modal_open()
        { return; }
        self.workspace_motion.pending = Some(preset);
        self.workspace_motion.indicator.retarget(preset.index() as f32);
        cx.notify();
    }

    pub(super) fn workspace_tick(&mut self, dt: f32, cx: &mut Context<Self>) -> bool {
        if self.hub_play_handoff.is_none()
            && let Some(preset) = self.workspace_motion.pending.take()
        {
            // Returning to the canvas and changing its layout share a frame.
            // Snapshot the visible positions before changing the preset so
            // another selection can redirect this transition immediately.
            let old = self.hub_layout(self.hub_canvas.viewport);
            if self.hub_page_target.is_some() || self.hub_card_focus.is_some() {
                self.play_return = None;
                self.page_origin_camera = None;
                self.unfocus(cx);
            }
            if preset != self.workspace_preset {
                self.workspace_motion.start = old.cards;
                self.workspace_motion.alpha = std::array::from_fn(|i| {
                    self.workspace_motion.opacity(i, old.visible[i])
                });
                self.workspace_motion.mix.jump_to(0.0);
                self.workspace_motion.mix.retarget(1.0);
                self.workspace_preset = preset;
                self.workspace_layout.active = preset;
                self.workspace_layout.save();
                self.hub_acoustic_mode = preset == WorkspacePreset::Studio;
                self.hub_edit_drag = None;
            }
            self.recenter_overview(cx);
        }
        let mut active = self.workspace_motion.pending.is_some();
        for motion in [&mut self.workspace_motion.mix, &mut self.workspace_motion.indicator] {
            motion.set_reduced(self.reduced);
            active |= motion.step(dt);
        }
        active
    }

    pub(crate) fn workspace_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let selected = self.workspace_motion.pending.unwrap_or(self.workspace_preset);
        let width = 68.0;
        let x = self.workspace_motion.indicator.value() * width;
        div().relative().flex_none().flex().items_center().rounded_full().p(px(2.0))
            .bg(rgba(palette.elevation().well_bg))
            .child(div().absolute().top(px(2.0)).left(px(x + 2.0)).w(px(width)).h(px(23.0))
                .rounded_full().bg(rgb(palette.surface)).shadow_sm())
            .children(WorkspacePreset::ALL.into_iter().map(|preset| {
                let active = preset == selected;
                div().id(gpui::ElementId::named_usize("workspace", preset.index()))
                    .role(gpui::Role::Button).aria_label(preset.label_zh()).aria_keyshortcuts(preset.shortcut_hint())
                    .w(px(width)).h(px(23.0)).flex().items_center().justify_center()
                    .text_size(px(11.5)).rounded_full().cursor_pointer()
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(rgb(if active { palette.text } else { palette.text_muted }))
                    .hover(move |s| s.text_color(rgb(palette.text)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.hub_focus.focus(window, cx);
                        this.set_workspace_preset(preset, cx);
                    }))
                    .child(preset.label_zh())
            })).into_any_element()
    }

    pub fn recenter_overview(&mut self, cx: &mut Context<Self>) {
        let zoom = self.fit_zoom();
        self.hub_canvas.focus([0.0, 0.0], zoom);
        cx.notify();
    }

    /// Quiet, minimal icon button in the top-right corner of the Play card to
    /// flip cleanly between the pure Album Cover and the Glass-Etched Acoustic Console.
    pub fn render_acoustic_toggle_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let active = self.hub_acoustic_mode;
        let tint = if active {
            palette.accent
        } else {
            palette.text_muted
        };
        let hover_bg = if self.theme_light {
            rgba(0x00000010)
        } else {
            rgba(0xffffff16)
        };
        let active_bg = rgb(palette.accent).opacity(if self.theme_light { 0.14 } else { 0.22 });
        div()
            .id("hub:play:acoustics-toggle")
            .absolute()
            .top(px(14.0))
            .right(px(14.0))
            .h(px(28.0))
            .px(px(9.0))
            .rounded(px(999.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(5.0))
            .when(active, move |d| d.bg(active_bg))
            .hover(move |s| s.bg(hover_bg))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.hub_acoustic_mode = !this.hub_acoustic_mode;
                cx.notify();
            }))
            .child(Icon::builtin(IconKind::Sliders, 12.5, tint).into_element())
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(rgb(tint))
                    .child(if active { "封面" } else { "声学" }),
            )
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
            forma_audio::OutputMode::Exclusive => "WASAPI 独占",
            forma_audio::OutputMode::Shared => "WASAPI 共享",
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

            let mut strip = div().flex_1().h(px(9.0)).flex().items_center().gap(px(2.0));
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
                strip = strip.child(div().flex_1().h_full().rounded(px(1.5)).bg(bg));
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
            format!("10段 EQ · {}", self.dsp.peq_preset_name)
        } else {
            "DSP 直通".to_owned()
        };
        let signal_dot = |lit: bool| {
            div()
                .size(px(6.0))
                .rounded_full()
                .bg(if lit { rgb(0x2fb36d) } else { rgb(accent) })
        };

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
            // 4. Laser-Etched Audio Signal Path Footer (click to open Audio/EQ settings)
            .child(
                div()
                    .id("hub:acoustic:signal-path")
                    .w_full()
                    .pt(px(9.0))
                    .border_t_1()
                    .border_color(hairline)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_canvas_page(3, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .font_family("Consolas")
                            .text_size(px(10.5))
                            .text_color(rgb(muted_ink))
                            .min_w_0().overflow_hidden()
                            .when(w >= 316.0, |d| d.child(signal_dot(true))
                                .child(if slim { format!("{codec} {:.1} kHz", snap.spec.sample_rate as f64 / 1000.0) } else { bit_rate })
                                .child("→"))
                            .when(!slim, |d| d.child(signal_dot(!self.dsp.peq_enabled))
                                .child(div().max_w(px((w - 416.0).clamp(46.0, 140.0))).truncate().child(eq_status))
                                .child("→"))
                            .child(signal_dot(matches!(
                                snap.mode,
                                forma_audio::OutputMode::Exclusive
                            )))
                            .child(mode_text),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(accent))
                            .flex_none().child(if slim { "调音 →" } else { "调音与设备 →" }),
                    ),
            )
            .into_any_element()
    }
}

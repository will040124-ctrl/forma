#[cfg(test)]
pub(super) mod capture;
mod flight;
mod layout;
use super::*;
use crate::surface_preferences::{MATERIALS, SurfaceTarget};
use crate::visual::clock;
use forma_ui::{
    Button, ButtonVariant, IconKind, IconSource, Image, MediaScrubber, ReliefKind, ReliefMotion,
    ScrubInspector, TactileSlider,
};
use forma_ui::{ControlFeedback, GlassSheet, GlassTier, SurfaceMaterial, SurfaceMaterialConfig};
use gpui::{ClickEvent, FocusHandle, FontWeight, KeyDownEvent, WindowControlArea, div, px, rgb};
use std::time::Instant;
use std::{cell::Cell, rc::Rc, time::Duration};

pub(super) struct Mini {
    owner: gpui::WeakEntity<AppState>,
    seek: FocusHandle,
    volume: FocusHandle,
    focus: FocusHandle,
    material_focus: FocusHandle,
    show_focus: FocusHandle,
    close_focus: FocusHandle,
    prev_focus: FocusHandle,
    play_focus: FocusHandle,
    next_focus: FocusHandle,
    like_focus: FocusHandle,
    mute_focus: FocusHandle,
    done_focus: FocusHandle,
    focus_restore: Option<gpui::Subscription>,
    preview: Rc<Cell<Option<f32>>>,
    inspector: ScrubInspector,
    title_measure: layout::TitleMeasure,
    dragging: Rc<Cell<bool>>,
    pub(super) editing: bool,
    knobs: [(FocusHandle, Rc<Cell<bool>>); 2],
    song: u64,
    motion: layout::Motion,
    wake: Option<gpui::Task<()>>,
}

pub(super) const W: f32 = 384.;
pub(super) const H: f32 = 150.;

// The lane excludes the side padding, two clock labels, gaps and thumb insets.
// Refresh on half a physical pixel of travel or the next elapsed second.
// Input and transport changes still invalidate the player independently.
fn progress_interval(duration: f32, position: f32, scale: f32) -> Duration {
    let gutter =
        layout::PAD + layout::stamp_width(duration) + layout::CLOCK_GAP + layout::RAIL_INSET;
    let pixels = (W - 2. * gutter) * scale.max(1.);
    let travel = if duration > 0. {
        (duration * 0.5 / pixels).clamp(0.10, 0.5)
    } else {
        0.5
    };
    let second = 1. - position.max(0.).fract();
    // Preserve the original 10 Hz ceiling on short clips.
    Duration::from_secs_f32(travel.min(second).max(0.10))
}

pub(super) use flight::Mode;
pub(crate) use flight::{render_mode, restore_main, toggle_mini};

// A control is a child of the same window now. Wait for the current input
// dispatch to release its borrow before asking the owner to update transport.
fn control(
    cx: &mut App,
    f: impl FnOnce(&mut AppState, &mut Window, &mut Context<AppState>) + 'static,
) {
    let main = cx.global::<Desktop>().main;
    cx.defer(move |cx| {
        let _ = main.update(cx, |s, w, cx| {
            s.engine.update_snapshot(&mut s.snap);
            f(s, w, cx);
        });
    });
}

impl Mini {
    fn new(owner: gpui::WeakEntity<AppState>, cx: &mut Context<Self>) -> Self {
        Self {
            owner,
            seek: cx.focus_handle(),
            volume: cx.focus_handle(),
            focus: cx.focus_handle(),
            material_focus: cx.focus_handle(),
            show_focus: cx.focus_handle(),
            close_focus: cx.focus_handle(),
            prev_focus: cx.focus_handle(),
            play_focus: cx.focus_handle(),
            next_focus: cx.focus_handle(),
            like_focus: cx.focus_handle(),
            mute_focus: cx.focus_handle(),
            done_focus: cx.focus_handle(),
            focus_restore: None,
            preview: Default::default(),
            inspector: Default::default(),
            title_measure: Default::default(),
            dragging: Default::default(),
            editing: false,
            knobs: std::array::from_fn(|_| (cx.focus_handle(), Rc::new(Cell::new(false)))),
            song: 0,
            motion: Default::default(),
            wake: None,
        }
    }

    fn set_editing(&mut self, editing: bool, win: &mut Window, cx: &mut Context<Self>) {
        self.editing = editing;
        let target = if !win.last_input_was_keyboard() {
            &self.focus
        } else if editing {
            &self.done_focus
        } else {
            &self.material_focus
        };
        target.focus(win, cx);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        if win.default_prevented() || mods.control || mods.alt || mods.platform {
            return;
        }
        match key.key.as_str() {
            "tab" => {
                if mods.shift {
                    win.focus_prev(cx);
                } else {
                    win.focus_next(cx);
                }
            }
            // GPUI activates focused buttons on key-up. Only the shell owns
            // the playback shortcut, so a child never dispatches two actions.
            "space" if !mods.shift && !self.editing && self.focus.is_focused(win) => {
                if !event.is_held {
                    control(cx, |s, w, cx| run(ShellAction::TogglePlayback, s, w, cx));
                }
            }
            "escape" if !mods.shift => {
                if !event.is_held {
                    if self.editing {
                        self.set_editing(false, win, cx);
                    } else {
                        restore_main(cx);
                    }
                }
            }
            _ => return,
        }
        win.prevent_default();
        cx.stop_propagation();
    }
}

fn mini_material(state: &AppState) -> SurfaceMaterialConfig {
    let prefs = state.surfaces;
    prefs.card(SurfaceTarget::Mini, state.reduced, 0.)
        .with_body_opacity(prefs.mini_opacity as f32 * 0.01)
        .with_optics_intensity(prefs.mini_optics as f32 * 0.01)
        .without_shadow()
}

fn surface(state: &AppState, radius: f32) -> impl IntoElement + use<> {
    let mut config = mini_material(state);
    if config.material == SurfaceMaterial::AtmosphericSmoke && state.stage_song_id() != 0 {
        let [primary, secondary, _] = state.displayed_art_light();
        config = config.with_bloom_colors([primary, secondary]);
    }
    GlassSheet::new("mini:surface".into(), GlassTier::Card)
        .radius(radius)
        .material_config(config)
        .background(state.palette())
}

impl Render for Mini {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        capture::record_draw();
        let Some(player) = self.owner.upgrade() else {
            return div();
        };
        // The last song can disable a focused Next button. Recover only a
        // descendant of this fully open mini player on the shared main HWND.
        if self.focus_restore.is_none() {
            self.focus_restore = Some(cx.on_focus_lost(window, |this, w, cx| {
                let active = cx
                    .try_global::<Desktop>()
                    .and_then(|desktop| desktop.mini.as_ref())
                    .is_some_and(|mode| mode.phase == 1. && mode.view.entity_id() == cx.entity_id());
                if active && w.focus_lost_restore_target(cx).as_ref() == Some(&this.focus) {
                    this.focus.focus(w, cx);
                }
            }));
        }
        let state = player.read(cx);
        let reduced = state.reduced || cx.reduce_motion();
        let p = state.palette();
        let m = state.metrics();
        let prefs = state.surfaces;
        let material = prefs.get(SurfaceTarget::Mini);
        let content = || div().absolute().inset_0();
        let shell = div()
            .relative()
            .w(px(W))
            .h(px(H))
            .overflow_hidden()
            .track_focus(&self.focus)
            .text_color(rgb(p.text))
            .when_some(GlassSheet::ink_shadow(mini_material(state), p, false), |mut d, ink| {
                d.text_style().glyph_shadow = Some(ink);
                d
            })
            .on_key_down(cx.listener(Self::handle_key));
        if self.editing {
            self.wake = None;
            self.motion = Default::default();
            self.preview.set(None);
            self.inspector.clear();
            self.dragging.set(false);
            let mut keys = forma_ui::KeyMatrix::new(3, 28.)
                .centered_rows()
                .reduced_motion(reduced);
            for item in MATERIALS {
                let selected = item == material;
                let name = crate::i18n::material_name(item);
                let key = div()
                    .id(("mini-material", item as usize))
                    .role(gpui::Role::RadioButton)
                    .aria_label(name)
                    .aria_selected(selected)
                    .aria_toggled(if selected { gpui::Toggled::True } else { gpui::Toggled::False })
                    .tab_index(0)
                    .on_click(move |_, _, cx| {
                        if selected {
                            return;
                        }
                        control(cx, move |s, _, cx| {
                            s.surfaces.set(SurfaceTarget::Mini, item);
                            s.save_settings();
                            cx.notify();
                        })
                    });
                keys = keys.key(key, selected, name);
            }
            let options = keys
                .into_element(p)
                .id("mini:materials")
                .role(gpui::Role::RadioGroup)
                .aria_label(crate::i18n::text("迷你卡片材质", "Mini player material"));
            let mut controls = div().flex().w_full().items_center().gap(px(12.));
            for (i, (label, value, low, high)) in [
                (
                    crate::i18n::text("浓度", "Opacity"),
                    prefs.mini_opacity,
                    0.,
                    100.,
                ),
                (
                    crate::i18n::text("光感", "Light"),
                    prefs.mini_optics,
                    0.,
                    180.,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let slider = TactileSlider::new(
                    ("mini-tune", i).into(),
                    value as f32,
                    low,
                    high,
                    &self.knobs[i].0,
                    self.knobs[i].1.clone(),
                    move |_: &mut Self, v, _, cx| {
                        control(cx, move |s, _, cx| {
                            let val = v.round().clamp(low, high) as u8;
                            let dst = if i == 0 {
                                &mut s.surfaces.mini_opacity
                            } else {
                                &mut s.surfaces.mini_optics
                            };
                            if *dst != val {
                                *dst = val;
                                s.save_settings();
                                cx.notify();
                            }
                        })
                    },
                )
                .label(label)
                .tactile()
                .fill(true)
                .step(1.)
                .wheel_step(4.)
                .reduced_motion(reduced)
                .into_element(p, m, cx);
                controls = controls.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(5.))
                        .items_center()
                        .child(
                            div()
                                .min_w_0()
                                .max_w(px(62.))
                                .truncate()
                                .text_size(px(11.))
                                .child(label),
                        )
                        .child(div().flex_1().min_w_0().child(slider))
                        .child(
                            div()
                                .flex_none()
                                .w(px(29.))
                                .text_right()
                                .font_family("Consolas")
                                .text_size(px(11.))
                                .text_color(rgb(if self.knobs[i].1.get() {
                                    p.accent
                                } else {
                                    p.glass_text_muted()
                                }))
                                .child(format!("{value}%")),
                        ),
                );
            }
            let done = ReliefMotion::default();
            let title = div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .window_control_area(WindowControlArea::Drag)
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::i18n::text("迷你卡片材质", "Mini player material")),
                )
                .child(
                    div()
                        .id("mini:done")
                        .relative()
                        .role(gpui::Role::Button)
                        .aria_label(crate::i18n::text("完成", "Done"))
                        .track_focus(&self.done_focus.clone().tab_stop(true))
                        .tab_index(0)
                        .flex_none()
                        .cursor_pointer()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(gpui::rgba(0))
                        .focus_visible(move |s| s.border_color(rgb(p.focus_ring)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .px(px(11.))
                        .py(px(3.))
                        .text_size(px(12.))
                        .text_color(rgb(p.accent))
                        .relief_feedback_with_focus(
                            p,
                            false,
                            reduced,
                            ReliefKind::Inscription,
                            done.clone(),
                            &self.done_focus,
                        )
                        .child(done.wrap(done.lettering(
                            crate::i18n::text("完成", "Done"), p.accent, p,
                        )))
                        .on_click(cx.listener(|this, _, w, cx| this.set_editing(false, w, cx))),
                );
            return shell.child(
                content()
                    .flex()
                    .flex_col()
                    .px(px(layout::PAD))
                    .py(px(9.))
                    .justify_between()
                    .child(title)
                    .child(options)
                    .child(controls),
            );
        }
        let (title, artist) = state.stage_metadata();
        let mut title = layout::metadata(title);
        let mut artist = layout::metadata(artist);
        if title.is_empty() {
            title = if artist.is_empty() {
                "—".into()
            } else {
                std::mem::take(&mut artist)
            };
        }
        let title_style = self.title_measure.measure(&title, window);
        let multiline = matches!(title_style, layout::Title::TwoLines);
        let image = state.active_play_cover();
        let sleeve = if image.is_none() {
            state
                .current_sleeve()
                .map(|glass| AppState::glass_cover(glass, layout::COVER))
        } else {
            None
        };
        // The single-window root has already refreshed this snapshot for the frame.
        let (playing, volume_level) = (state.snap.playing, state.snap.volume);
        // Keep the original waves while muting. The fader and percentage
        // always reflect the actual volume, including zero.
        let speaker_level = state.muted_volume.unwrap_or(volume_level);
        let pending = state.pending_online.is_some();
        let buffering = state.online_buffering && state.now_online.is_some() && playing;
        let can_prev = state.can_step_playback(-1);
        let can_next = state.can_step_playback(1);
        let can_play = state.selected.is_some()
            || pending
            || state.now_online.is_some()
            || !(state.tracks.is_empty()
                && state.manual_queue.is_empty()
                && state.online_queue.is_empty());
        let liked = if let Some(id) = state.now_online.as_ref().and_then(|song| song.id.as_ref()) {
            state.saved_song(
                state
                    .now_online
                    .as_ref()
                    .and_then(|song| song.provider.as_deref()),
                id,
            )
        } else {
            state
                .selected
                .is_some_and(|i| state.is_local_track_favorite(i))
        };
        let song = state.stage_song_id();
        let changed = self.song != song;
        if changed {
            self.song = song;
            self.wake = None;
        }
        let visible = window.is_visible();
        let duration = state.transport_duration() as f32;
        let duration = if pending || !duration.is_finite() {
            0.
        } else {
            duration.max(0.)
        };
        if changed || !visible || duration <= 0. {
            self.preview.set(None);
            self.inspector.clear();
        }
        let inspect = self.inspector.point();
        let scrubbing = self.preview.get().is_some();
        let muted = volume_level <= 0.001;
        if self.motion.update(
            Instant::now(),
            playing && !pending,
            muted,
            changed,
            reduced || !visible,
        ) {
            window.request_animation_frame();
        }
        let reveal = self.motion.song.value();
        let elapsed = (state.stage_position().unwrap_or_default() as f32).clamp(0., duration);
        if !playing || pending || !visible || scrubbing {
            self.wake = None;
        } else if self.wake.is_none() {
            let delay = progress_interval(duration, elapsed, window.scale_factor());
            self.wake = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(delay).await;
                let _ = view.update(cx, |view, cx| {
                    view.wake = None;
                    cx.notify();
                });
            }));
        }
        let icon = |kind| match kind {
            IconKind::Play | IconKind::Pause => IconSource::PlayPause(self.motion.play.value()),
            IconKind::VolumeMid | IconKind::VolumeMute => IconSource::Volume {
                level: speaker_level,
                mute: self.motion.mute.value(),
            },
            _ => IconSource::builtin(kind),
        };
        let button = |id: &'static str, label: &'static str, kind, enabled: bool, focus: &FocusHandle| {
            let icon_size = match id {
                "mini:play" => 25.,
                "mini:prev" | "mini:next" | "mini:mute" => 19.,
                "mini:show" | "mini:close" | "mini:material" => 15.,
                _ => 17.,
            };
            Button::new(id.into(), label)
                .with_icon(icon(kind), icon_size)
                .variant(ButtonVariant::Ghost)
                .focus(focus)
                .square(true)
                .disabled(!enabled)
        };
        let play = if pending {
            (
                crate::i18n::text("取消加载", "Cancel loading"),
                IconKind::Stop,
            )
        } else if playing {
            (
                if buffering {
                    crate::i18n::text("正在缓冲，点击暂停", "Buffering, click to pause")
                } else {
                    crate::i18n::text("暂停", "Pause")
                },
                IconKind::Pause,
            )
        } else {
            (crate::i18n::text("播放", "Play"), IconKind::Play)
        };
        let click = |action| {
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                control(cx, move |s, w, cx| run(action, s, w, cx));
            }
        };
        let seek = MediaScrubber::new(
            "mini:seek".into(),
            duration,
            elapsed,
            &self.seek,
            self.preview.clone(),
            |_: &mut Self, at, _, cx| control(cx, move |s, _, cx| s.commit_seek(at, cx)),
        )
        .tactile(reduced)
        .inspect(self.inspector.clone(), None)
        .into_element(p, cx)
        .h(px(layout::RAIL_H));
        let volume = TactileSlider::new(
            "mini:volume".into(),
            volume_level,
            0.,
            1.,
            &self.volume,
            self.dragging.clone(),
            |_: &mut Self, value, _, cx| {
                control(cx, move |s, _, cx| {
                    s.adjust_volume(value - s.snap.volume, cx)
                });
            },
        )
        .label(crate::i18n::text("音量", "Volume"))
        .fill(true)
        .step(0.01)
        .wheel_step(0.04)
        .volume_fader()
        .reduced_motion(reduced)
        .into_element(p, m, cx);
        // Keep the inspection clock away from the pointer and the two fixed
        // transport clocks. All three fit even during a long-form recording.
        let hint = if let Some(point) = inspect {
            Some(layout::inspect_time(point, duration))
        } else if pending {
            Some(crate::i18n::text("正在加载…", "Loading…").to_owned())
        } else if buffering {
            Some(crate::i18n::text("正在缓冲音频", "Buffering").to_owned())
        } else {
            None
        };
        let mut secondary = p;
        secondary.text = p.glass_text_muted();
        let mut favorite = p;
        if liked {
            favorite.text = p.accent;
        }
        let cover = div()
            .size(px(layout::COVER))
            .opacity(0.80 + 0.20 * reveal)
            .rounded(px(layout::ART_RADIUS))
            .shadow(vec![
                gpui::BoxShadow::new(px(0.), px(2.), gpui::rgba(p.elevation().shadow).into())
                    .blur_radius(px(6.)),
            ])
            .overflow_hidden()
            .flex_none()
            .bg(rgb(p.surface_hover))
            .flex()
            .items_center()
            .justify_center()
            .map(|art| {
                if let Some(img) = image {
                    art.child(
                        Image::new(img, layout::COVER, layout::COVER)
                            .with_corner_radius(layout::ART_RADIUS)
                            .into_element(),
                    )
                } else if let Some(sleeve) = sleeve {
                    art.child(sleeve)
                } else {
                    art.child(AppState::collection_artwork(None, layout::COVER, p))
                }
            });
        let top = div()
            .w_full()
            .h(px(layout::COVER))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(layout::TOP_GAP))
            .child(
                div()
                    .id("mini:track")
                    .role(gpui::Role::Group)
                    .aria_label(title.clone())
                    .aria_description(artist.clone())
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap(px(layout::COVER_GAP))
                    .child(cover)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .relative()
                            .left(px((1. - reveal) * 3.))
                            .opacity(0.58 + 0.42 * reveal)
                            .gap(px(if multiline { 1. } else { 4. }))
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .when(multiline, |d| {
                                        d.whitespace_normal().line_clamp(2).text_ellipsis()
                                    })
                                    .when(!multiline, |d| d.truncate())
                                    .text_size(px(title_style.size()))
                                    .line_height(px(if multiline { 18. } else { 21. }))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .when(!artist.is_empty(), |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(px(if multiline { 12. } else { 12.5 }))
                                        .line_height(px(16.))
                                        .text_color(rgb(p.glass_text_muted()))
                                        .child(artist),
                                )
                            }),
                    ),
            )
            .child({
                let buttons = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(layout::TOP_GAP))
                    .child(
                        button(
                            "mini:material",
                            crate::i18n::text("调整卡片材质", "Edit material"),
                            IconKind::Layers,
                            true,
                            &self.material_focus,
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.set_editing(true, w, cx)))
                        .into_animated_element(secondary, m, reduced)
                        .size(px(layout::TOP_KEY))
                        .flex_none(),
                    )
                    .child(
                        button(
                            "mini:show",
                            crate::i18n::text("返回主播放器", "Back to player"),
                            IconKind::Expand,
                            true,
                            &self.show_focus,
                        )
                        .on_click(|_, _, cx| {
                            restore_main(cx);
                        })
                        .into_animated_element(secondary, m, reduced)
                        .size(px(layout::TOP_KEY))
                        .flex_none(),
                    )
                    .child(
                        button(
                            "mini:close",
                            crate::i18n::text("关闭迷你播放器", "Close mini player"),
                            IconKind::Close,
                            true,
                            &self.close_focus,
                        )
                        .on_click(|_, _, cx| {
                            restore_main(cx);
                        })
                        .into_animated_element(secondary, m, reduced)
                        .size(px(layout::TOP_KEY))
                        .flex_none(),
                    );
                div()
                    .w(px(layout::TOOLS_W))
                    .h_full()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(buttons)
                    .when_some(hint, |tools, label| {
                        tools.child(
                            div()
                                .w_full()
                                .h(px(20.))
                                .text_center()
                                .line_height(px(20.))
                                .truncate()
                                .when(inspect.is_some(), |time| time.font_family("Consolas"))
                                .when(scrubbing, |time| time.font_weight(FontWeight::SEMIBOLD))
                                .text_size(px(
                                    if inspect.is_some_and(|point| point.fine)
                                        && duration >= 36_000.
                                    {
                                        10.
                                    } else {
                                        11.
                                    },
                                ))
                                .text_color(rgb(if scrubbing {
                                    p.accent
                                } else {
                                    p.glass_text_muted()
                                }))
                                .child(label),
                        )
                    })
            });
        let stamp = |label: String, current: bool| {
            div()
                .w(px(layout::stamp_width(duration)))
                .flex_none()
                .truncate()
                .text_size(px(11.))
                .font_family("Consolas")
                .text_color(rgb(if current {
                    p.text
                } else {
                    p.glass_text_muted()
                }))
                .when(!current, |time| time.text_right())
                .child(label)
        };
        let rail = div().flex_1().min_w_0().child(seek);
        let timeline = div()
            .flex()
            .flex_none()
            .h(px(layout::RAIL_H))
            .items_center()
            .w_full()
            .gap(px(layout::CLOCK_GAP))
            .child(stamp(layout::stamp(elapsed, duration), true))
            .child(rail)
            .child(stamp(
                if duration > 0. {
                    layout::stamp(duration, duration)
                } else {
                    "—:—".into()
                },
                false,
            ));
        let transport = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(layout::TRANSPORT_GAP))
            .child(
                button(
                    "mini:prev",
                    crate::i18n::text("上一首", "Previous"),
                    IconKind::Prev,
                    can_prev,
                    &self.prev_focus,
                )
                .on_click(click(ShellAction::Previous))
                .into_animated_element(p, m, reduced)
                .size(px(layout::KEY))
                .flex_none(),
            )
            .child(
                button("mini:play", play.0, play.1, can_play, &self.play_focus)
                    .on_click(click(ShellAction::TogglePlayback))
                    .into_animated_element(p, m, reduced)
                    .size(px(layout::PLAY))
                    .flex_none(),
            )
            .child(
                button(
                    "mini:next",
                    crate::i18n::text("下一首", "Next"),
                    IconKind::Next,
                    can_next,
                    &self.next_focus,
                )
                .on_click(click(ShellAction::Next))
                .into_animated_element(p, m, reduced)
                .size(px(layout::KEY))
                .flex_none(),
            );
        let level = self.dragging.get() || self.volume.is_focused(window);
        let bottom = div()
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .child(transport)
            .child(
                button(
                    "mini:like",
                    if liked {
                        crate::i18n::text("取消喜欢", "Unlike")
                    } else {
                        crate::i18n::text("喜欢", "Like")
                    },
                    if liked {
                        IconKind::HeartFilled
                    } else {
                        IconKind::Heart
                    },
                    song != 0 && !pending,
                    &self.like_focus,
                )
                .selected(liked)
                .on_click(click(ShellAction::ToggleFavorite))
                .into_animated_element(favorite, m, reduced)
                .ml(px(layout::LIKE_GAP))
                .size(px(layout::KEY))
                .flex_none(),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(layout::VOLUME_GAP))
                    .child(
                        button(
                            "mini:mute",
                            if muted {
                                crate::i18n::text("恢复音量", "Unmute")
                            } else {
                                crate::i18n::text("静音", "Mute")
                            },
                            if muted {
                                IconKind::VolumeMute
                            } else {
                                IconKind::VolumeMid
                            },
                            true,
                            &self.mute_focus,
                        )
                        .selected(muted)
                        .on_click(|_, _, cx| control(cx, move |s, _, cx| s.toggle_mute(cx)))
                        .into_animated_element(p, m, reduced)
                        .size(px(layout::KEY))
                        .flex_none(),
                    )
                    .child(div().w(px(layout::VOLUME)).flex_none().child(volume))
                    .child(
                        div()
                            .w(px(layout::LEVEL_W))
                            .flex_none()
                            .text_right()
                            .font_family("Consolas")
                            .text_size(px(11.))
                            .font_weight(if level {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgb(if level {
                                p.accent
                            } else {
                                p.glass_text_muted()
                            }))
                            .child(format!("{:.0}%", 100. * volume_level.clamp(0., 1.))),
                    ),
            );
        shell.child(
            content()
                .flex()
                .flex_col()
                .justify_between()
                .px(px(layout::PAD))
                .py(px(12.))
                .child(top)
                .child(timeline)
                .child(bottom),
        )
    }
}

#[gpui::test]
fn desktop_keyboard_mini(cx: &mut gpui::TestAppContext) {
    use gpui::{InputEvent, KeyUpEvent, Keystroke, size};
    let dir = tempfile::tempdir().unwrap();
    let player = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    player.update(cx, |s, _| {
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
    });
    let win = cx.open_window(size(px(W), px(H)), |w, cx| {
        let view = Mini::new(player.downgrade(), cx);
        view.focus.focus(w, cx);
        view
    });
    let any: gpui::AnyWindowHandle = win.into();
    cx.run_until_parked();
    let press = |cx: &mut gpui::TestAppContext, key: &'static str| {
        cx.simulate_keystrokes(any, key);
        // The click listener updates Mini on key-up. Borrow only the window.
        any.update(cx, |_, w, cx| {
            let up = KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() };
            w.dispatch_event(up.to_platform_input(), cx);
        }).unwrap();
        cx.run_until_parked();
    };
    press(cx, "tab");
    win.update(cx, |m, w, _| assert!(m.material_focus.is_focused(w))).unwrap();
    // No Desktop transport is attached. A bubbling Space shortcut would
    // reach control() before the focused button receives its key-up.
    press(cx, "space");
    win.update(cx, |m, w, _| assert!(m.editing && m.done_focus.is_focused(w))).unwrap();
    press(cx, "shift-tab");
    win.update(cx, |m, w, _| assert!(m.knobs[1].0.is_focused(w))).unwrap();
    press(cx, "tab");
    win.update(cx, |m, w, _| assert!(m.done_focus.is_focused(w))).unwrap();
    press(cx, "escape");
    win.update(cx, |m, w, _| assert!(!m.editing && m.material_focus.is_focused(w))).unwrap();
    press(cx, "shift-tab");
    win.update(cx, |m, w, _| assert!(m.volume.is_focused(w))).unwrap();
    press(cx, "shift-tab");
    win.update(cx, |m, w, _| assert!(m.mute_focus.is_focused(w))).unwrap();
    press(cx, "tab");
    win.update(cx, |m, w, _| assert!(m.volume.is_focused(w))).unwrap();
    for key in ["tab", "enter", "space"] {
        press(cx, key);
    }
    win.update(cx, |m, w, _| assert!(!m.editing && m.material_focus.is_focused(w))).unwrap();
}

#[cfg(test)]
fn mini_test_windows(
    cx: &mut gpui::TestAppContext,
    dir: &std::path::Path,
    setup: impl FnOnce(&mut AppState),
) -> (WindowHandle<AppState>, WindowHandle<Mini>) {
    use gpui::size;
    let main = cx.open_window(size(px(960.), px(706.)), |_, cx| {
        let mut s = AppState::new(cx, dir.to_owned());
        assert!(s.netease.is_none());
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
        setup(&mut s);
        s
    });
    cx.update(|cx| cx.set_global(Desktop::window_only(main)));
    let owner = main.update(cx, |_, _, cx| cx.weak_entity()).unwrap();
    let win = cx.open_window(size(px(W), px(H)), |w, cx| {
        let view = Mini::new(owner, cx);
        view.focus.focus(w, cx);
        view
    });
    cx.run_until_parked();
    (main, win)
}

#[gpui::test]
fn desktop_keyboard_mini_materials(cx: &mut gpui::TestAppContext) {
    use gpui::{InputEvent, KeyUpEvent, Keystroke};
    let dir = tempfile::tempdir().unwrap();
    let (main, win) = mini_test_windows(cx, dir.path(), |s| {
        s.surfaces.mini_opacity = 77;
        s.surfaces.mini_optics = 115;
    });
    let any: gpui::AnyWindowHandle = win.into();
    let press = |cx: &mut gpui::TestAppContext, key: &'static str| {
        cx.simulate_keystrokes(any, key);
        any.update(cx, |_, w, cx| {
            let up = KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() };
            w.dispatch_event(up.to_platform_input(), cx);
            w.refresh();
        }).unwrap();
        cx.run_until_parked();
    };
    press(cx, "tab");
    press(cx, "enter");
    for material in MATERIALS {
        press(cx, "tab");
        press(cx, "space");
        main.update(cx, |s, _, _| {
            let finish = mini_material(s);
            assert_eq!(finish.material, material);
            assert!(!finish.tracks_pointer());
            assert!((finish.resolve(s.theme_light).body_alpha - 0.77).abs() < 0.001);
            assert!((finish.optics_intensity - 1.15).abs() < 0.001);
        }).unwrap();
    }
    for (key, levels) in [("right", (78, 115)), ("left", (78, 114))] {
        press(cx, "tab");
        press(cx, key);
        main.update(cx, |s, _, _| {
            assert_eq!((s.surfaces.mini_opacity, s.surfaces.mini_optics), levels);
        }).unwrap();
    }
}

#[gpui::test]
fn desktop_keyboard_mini_transport(cx: &mut gpui::TestAppContext) {
    use gpui::{InputEvent, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, point};
    let dir = tempfile::tempdir().unwrap();
    // A pending fixture gives the actual primary button an observable action
    // (cancel) without loading audio or connecting a provider.
    let song = crate::catalog::fixture("demo", "1", "Test", "Test", 90.);
    let (main, win) = mini_test_windows(cx, dir.path(), |s| {
        s.pending_online = Some(song.clone());
    });
    let any: gpui::AnyWindowHandle = win.into();
    // Reverse order skips disabled Like and Next. Space belongs to the
    // primary button on key-up, never to the parent on key-down.
    cx.simulate_keystrokes(any, "shift-tab shift-tab shift-tab space");
    win.update(cx, |m, w, _| assert!(m.play_focus.is_focused(w))).unwrap();
    main.update(cx, |s, _, _| assert!(s.pending_online.is_some())).unwrap();
    any.update(cx, |_, w, cx| {
        let up = KeyUpEvent { keystroke: Keystroke::parse("space").unwrap() };
        w.dispatch_event(up.to_platform_input(), cx);
    }).unwrap();
    cx.run_until_parked();
    main.update(cx, |s, _, _| {
        assert!(s.pending_online.is_none());
        s.pending_online = Some(song);
    }).unwrap();
    any.update(cx, |_, w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        let position = point(
            px(layout::PAD + layout::KEY + layout::TRANSPORT_GAP + layout::PLAY * 0.5),
            px(H - 12. - layout::PLAY * 0.5),
        );
        let button = MouseButton::Left;
        let modifiers = Default::default();
        for event in [
            MouseMoveEvent { position, modifiers, pressed_button: None }.to_platform_input(),
            MouseDownEvent { position, modifiers, button, click_count: 1, first_mouse: false }.to_platform_input(),
            MouseUpEvent { position, modifiers, button, click_count: 1 }.to_platform_input(),
        ] {
            w.dispatch_event(event, cx);
        }
    }).unwrap();
    cx.run_until_parked();
    main.update(cx, |s, _, _| assert!(s.pending_online.is_none() && !s.snap.playing)).unwrap();
}

#[test]
fn progress_refresh_tracks_speed_dpi_and_clock_rollover() {
    let normal = progress_interval(192., 1., 1.25);
    assert!((Duration::from_millis(280)..Duration::from_millis(310)).contains(&normal));
    assert!(progress_interval(192., 1., 2.) < normal);
    assert!(progress_interval(192., 1.82, 1.25) <= Duration::from_millis(185));
    assert!(progress_interval(5., 0., 1.25) >= Duration::from_millis(99));
    assert_eq!(progress_interval(3600., 1., 1.), Duration::from_millis(500));
    assert_eq!(progress_interval(0., 1., 1.), Duration::from_millis(500));
    assert!(progress_interval(12., 1.9999, 1.) >= Duration::from_millis(99));
}

#[cfg(windows)]
#[gpui::test]
fn desktop_mini_scrubber_keeps_full_height_and_fine_preview(cx: &mut gpui::TestAppContext) {
    use gpui::{MouseButton, point};

    // Long timestamps leave the shortest possible lane. A preview must work
    // without a Desktop or transport attached, including cancellation on Esc.
    let dir = tempfile::tempdir().unwrap();
    let player = cx.new(|cx| AppState::new(cx, dir.path().to_owned()));
    let duration = 360_000_f32;
    player.update(cx, |s, _| {
        s.scan_rx = None;
        s.output_list_loading = true;
        s.reduced = true;
        let mut track = crate::hub::native_preview::demo_track();
        track.path = dir.path().join("unused.flac");
        s.snap.track = track.path.clone();
        s.tracks = vec![track];
        s.selected = Some(0);
        s.snap.source = s.engine.current_source();
        s.snap.duration = f64::from(duration);
        assert_eq!(s.transport_duration(), f64::from(duration));
    });
    let (mini, window) = cx.add_window_view(|_, cx| Mini::new(player.downgrade(), cx));
    let (preview, inspector) = mini.read_with(window, |m, _| (m.preview.clone(), m.inspector.clone()));
    let inset = layout::PAD + layout::stamp_width(duration) + layout::CLOCK_GAP + layout::RAIL_INSET;
    let center = 12. + layout::COVER + layout::RAIL_H * 0.5;
    let near_top = point(px(W * 0.5), px(center - 14.));
    let fine = point(px(W - inset), px(center - 42.));
    let left = MouseButton::Left;
    window.simulate_mouse_move(near_top, None, Default::default());
    assert!(preview.get().is_none());
    assert_eq!(inspector.point().unwrap().seconds, duration * 0.5);
    window.simulate_mouse_down(near_top, left, Default::default());
    assert_eq!(preview.get(), Some(duration * 0.5));
    window.simulate_mouse_move(fine, left, Default::default());
    assert!(inspector.point().unwrap().fine);
    assert!((preview.get().unwrap() / duration - 0.55).abs() < 0.0001);
    window.simulate_keystrokes("escape");
    window.simulate_mouse_up(fine, left, Default::default());
    assert!(preview.get().is_none() && inspector.point().is_none());
}

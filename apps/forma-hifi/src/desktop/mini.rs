#[cfg(test)]
pub(super) mod capture;
mod flight;
use super::*;
use crate::surface_preferences::SurfaceTarget;
use crate::visual::clock;
use forma_ui::{Button, ButtonVariant, IconKind, IconSource, Image, MediaScrubber, TactileSlider};
use forma_ui::{GlassSheet, GlassTier, SurfaceMaterial, SurfaceMaterialConfig};
use gpui::{ClickEvent, FocusHandle, FontWeight, KeyDownEvent, WindowControlArea, div, px, rgb};
use std::time::Instant;
use std::{cell::Cell, rc::Rc, time::Duration};

pub(super) struct Mini {
    owner: gpui::WeakEntity<AppState>,
    seek: FocusHandle,
    volume: FocusHandle,
    focus: FocusHandle,
    preview: Rc<Cell<Option<f32>>>,
    dragging: Rc<Cell<bool>>,
    pub(super) editing: bool,
    knobs: [(FocusHandle, Rc<Cell<bool>>); 2],
    song: u64,
    wake: Option<gpui::Task<()>>,
}

pub(super) const W: f32 = 384.;
pub(super) const H: f32 = 150.;

// The lane excludes the side padding, two clock labels, gaps and thumb insets.
// Refresh on half a physical pixel of travel or the next elapsed second.
// Input and transport changes still invalidate the player independently.
fn progress_interval(duration: f32, position: f32, scale: f32) -> Duration {
    let pixels = (W - 2. * (15. + 36. + 5. + 7.)) * scale.max(1.);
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
            preview: Default::default(),
            dragging: Default::default(),
            editing: false,
            knobs: std::array::from_fn(|_| (cx.focus_handle(), Rc::new(Cell::new(false)))),
            song: 0,
            wake: None,
        }
    }
}

fn surface(state: &AppState, radius: f32) -> impl IntoElement + use<> {
    let prefs = state.surfaces;
    let material = prefs.get(SurfaceTarget::Mini);
    let [primary, secondary, _] = state.displayed_art_light();
    let mut config = SurfaceMaterialConfig::new(material)
        .with_body_opacity(prefs.mini_opacity as f32 * 0.01)
        .with_optics_intensity(prefs.mini_optics as f32 * 0.01)
        .without_shadow();
    if state.stage_song_id() != 0 && material == SurfaceMaterial::AtmosphericSmoke {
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
        let state = player.read(cx);
        let reduced = state.reduced;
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
            .when(
                !reduced
                    && matches!(
                        material,
                        SurfaceMaterial::PrismLiquid | SurfaceMaterial::DichroicOpal
                    ),
                |card| card.on_mouse_move(cx.listener(|_, _, _, cx| cx.notify())),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, win, cx| {
                match event.keystroke.key.as_str() {
                    "space" if !event.is_held && !this.editing => {
                        cx.stop_propagation();
                        control(cx, move |s, w, cx| {
                            run(ShellAction::TogglePlayback, s, w, cx)
                        })
                    }
                    "escape" if !event.is_held => {
                        if this.editing {
                            this.editing = false;
                            this.focus.focus(win, cx);
                            cx.notify();
                        } else {
                            restore_main(cx);
                        }
                    }
                    _ => {}
                }
            }));
        if self.editing {
            self.wake = None;
            let mut options = div().flex().flex_col().gap(px(4.)).w_full();
            for row in SurfaceMaterial::ALL.chunks(3) {
                let mut tiles = div().w_full().flex().gap(px(4.));
                for &item in row {
                    let selected = item == material;
                    tiles = tiles.child(
                        div()
                            .id(("mini-material", item as usize))
                            .flex_1()
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(9.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .bg(rgb(if selected { p.text } else { p.surface_hover }))
                            .text_color(rgb(if selected { p.card } else { p.text }))
                            .hover(move |s| s.opacity(0.78))
                            .on_click(move |_, _, cx| {
                                control(cx, move |s, _, cx| {
                                    s.surfaces.set(SurfaceTarget::Mini, item);
                                    s.save_settings();
                                    cx.notify();
                                })
                            })
                            .child(item.name_zh()),
                    );
                }
                options = options.child(tiles);
            }
            let mut controls = div().flex().w_full().items_center().gap(px(12.));
            for (i, (label, value, low, high)) in [
                ("浓度", prefs.mini_opacity, 55., 98.),
                ("光感", prefs.mini_optics, 0., 180.),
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
                        .gap(px(7.))
                        .items_center()
                        .child(div().text_size(px(11.)).child(label))
                        .child(div().flex_1().min_w_0().child(slider))
                        .child(
                            div()
                                .w(px(30.))
                                .text_size(px(10.))
                                .child(format!("{value}%")),
                        ),
                );
            }
            let title = div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex_1()
                        .window_control_area(WindowControlArea::Drag)
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("迷你卡片材质"),
                )
                .child(
                    div()
                        .id("mini:done")
                        .cursor_pointer()
                        .px(px(6.))
                        .py(px(3.))
                        .text_size(px(12.))
                        .text_color(rgb(p.accent))
                        .child("完成")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.editing = false;
                            this.focus.focus(w, cx);
                            cx.notify()
                        })),
                );
            return shell.child(
                content()
                    .flex()
                    .flex_col()
                    .px(px(15.))
                    .py(px(9.))
                    .justify_between()
                    .child(title)
                    .child(options)
                    .child(controls),
            );
        }
        let (title, artist) = state.stage_metadata();
        let image = state.active_play_cover();
        let sleeve = if image.is_none() && state.pending_online.is_none() && state.now_online.is_none() {
            state.current_track().map(|t| AppState::record_sleeve(t, 51.))
        } else { None };
        // The single-window root has already refreshed this snapshot for the frame.
        let (playing, volume_level) = (state.snap.playing, state.snap.volume);
        let pending = state.pending_online.is_some();
        let can_prev = state.can_step_playback(-1);
        let can_next = state.can_step_playback(1);
        let can_play = state.selected.is_some()
            || pending
            || state.now_online.is_some()
            || !(state.tracks.is_empty()
                && state.manual_queue.is_empty()
                && state.online_queue.is_empty());
        let liked = if let Some(id) = state.now_online.as_ref().and_then(|song| song.id.as_ref()) {
            state.liked_online_ids.contains(id)
        } else {
            state
                .selected
                .is_some_and(|i| state.is_local_track_favorite(i))
        };
        let song = state.stage_song_id();
        if self.song != song {
            self.song = song;
            self.wake = None;
            self.preview.set(None);
        }
        let duration = state.transport_duration() as f32;
        let elapsed = state.stage_position().unwrap_or_default() as f32;
        let position = self
            .preview
            .get()
            .unwrap_or(elapsed)
            .clamp(0., duration.max(0.));
        if !playing || !window.is_visible() || self.preview.get().is_some() {
            self.wake = None;
        } else if self.wake.is_none() {
            let delay = progress_interval(duration, position, window.scale_factor());
            self.wake = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(delay).await;
                let _ = view.update(cx, |view, cx| {
                    view.wake = None;
                    cx.notify();
                });
            }));
        }
        let icon = IconSource::builtin;
        let button = |id: &'static str, label: &'static str, kind, enabled: bool, primary: bool| {
            Button::new(id.into(), label)
                .with_icon(icon(kind), if primary { 18. } else { 15. })
                .variant(if primary {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .square(true)
                .pill()
                .disabled(!enabled)
        };
        let play = if pending {
            ("取消加载", IconKind::Stop)
        } else if playing {
            ("暂停", IconKind::Pause)
        } else {
            ("播放", IconKind::Play)
        };
        let click = |action| {
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                control(cx, move |s, w, cx| run(action, s, w, cx));
            }
        };
        let seek = MediaScrubber::new(
            "mini:seek".into(),
            duration,
            position,
            &self.seek,
            self.preview.clone(),
            |_: &mut Self, at, _, cx| control(cx, move |s, _, cx| s.commit_seek(at, cx)),
        )
        .tactile(reduced)
        .into_element(p, cx);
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
        .label("音量")
        .fill(true)
        .step(0.01)
        .wheel_step(0.04)
        .reduced_motion(reduced)
        .into_element(p, m, cx);
        let cover = div()
            .size(px(51.))
            .rounded(px(11.))
            .overflow_hidden()
            .flex_none()
            .bg(rgb(p.surface_hover))
            .flex()
            .items_center()
            .justify_center()
            .map(|art| {
                if let Some(img) = image {
                    art.child(
                        Image::new(img, 51., 51.)
                            .with_corner_radius(11.)
                            .into_element(),
                    )
                } else if let Some(sleeve) = sleeve {
                    art.child(sleeve)
                } else {
                    art.child(
                        forma_ui::Icon::new(icon(IconKind::Disc), 26., p.text_muted).into_element(),
                    )
                }
            });
        let top = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(3.))
            .child(
                div()
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(cover)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(rgb(p.text_muted))
                                    .child(if pending {
                                        "正在加载…".to_owned()
                                    } else {
                                        artist
                                    }),
                            ),
                    ),
            )
            .child(
                button(
                    "mini:material",
                    "调整卡片材质",
                    IconKind::Sparkles,
                    true,
                    false,
                )
                .on_click(cx.listener(|this, _, w, cx| {
                    this.editing = true;
                    this.focus.focus(w, cx);
                    cx.notify();
                }))
                .into_element(p, m),
            )
            .child(
                button("mini:show", "返回主播放器", IconKind::Expand, true, false)
                    .on_click(|_, _, cx| {
                        restore_main(cx);
                    })
                    .into_element(p, m),
            )
            .child(
                button("mini:close", "关闭迷你播放器", IconKind::Close, true, false)
                    .on_click(|_, _, cx| {
                        restore_main(cx);
                    })
                    .into_element(p, m),
            );
        let stamp = |label: String| {
            div()
                .w(px(36.))
                .flex_none()
                .text_size(px(10.5))
                .font_family("Consolas")
                .text_color(rgb(p.text_muted))
                .text_center()
                .child(label)
        };
        let timeline = div()
            .flex()
            .items_center()
            .w_full()
            .gap(px(5.))
            .child(stamp(clock(f64::from(position))))
            .child(div().flex_1().min_w_0().child(seek))
            .child(stamp(if duration > 0. {
                clock(f64::from(duration))
            } else {
                "—:—".into()
            }));
        let bottom = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(
                button("mini:prev", "上一首", IconKind::Prev, can_prev, false)
                    .on_click(click(ShellAction::Previous))
                    .into_element(p, m),
            )
            .child(
                button("mini:play", play.0, play.1, can_play, true)
                    .on_click(click(ShellAction::TogglePlayback))
                    .into_element(p, m),
            )
            .child(
                button("mini:next", "下一首", IconKind::Next, can_next, false)
                    .on_click(click(ShellAction::Next))
                    .into_element(p, m),
            )
            .child(
                button(
                    "mini:like",
                    if liked { "取消喜欢" } else { "喜欢" },
                    if liked {
                        IconKind::HeartFilled
                    } else {
                        IconKind::Heart
                    },
                    can_play && !pending,
                    false,
                )
                .on_click(click(ShellAction::ToggleFavorite))
                .into_element(p, m),
            )
            .child(div().flex_1())
            .child(
                button(
                    "mini:mute",
                    "静音或恢复音量",
                    if volume_level < 0.001 {
                        IconKind::VolumeMute
                    } else {
                        IconKind::VolumeMid
                    },
                    true,
                    false,
                )
                .on_click(|_, _, cx| control(cx, move |s, _, cx| s.toggle_mute(cx)))
                .into_element(p, m),
            )
            .child(div().w(px(92.)).child(volume));
        shell.child(
            content()
                .flex()
                .flex_col()
                .justify_between()
                .px(px(15.))
                .py(px(12.))
                .child(top)
                .child(timeline)
                .child(bottom),
        )
    }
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

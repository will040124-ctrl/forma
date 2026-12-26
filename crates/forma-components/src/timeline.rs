use std::{
    cell::{Cell, OnceCell},
    marker::PhantomData,
    rc::Rc,
};

mod gesture;
mod player;

use forma_theme::{ControlMetrics, ControlPalette};
use gesture::Gesture;
use gpui::{
    Bounds, Context, DispatchPhase, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Role, Stateful, Window, canvas, div, point,
    prelude::*, px, rgb, rgba, size,
};

pub fn timeline_value_at(x: f32, width: f32, duration: f32) -> f32 {
    if !x.is_finite()
        || !width.is_finite()
        || width <= 0.0
        || !duration.is_finite()
        || duration <= 0.0
    {
        return 0.0;
    }
    (x / width).clamp(0.0, 1.0) * duration
}

/// Pointer inspection is separate from the drag preview and never seeks on hover.
#[derive(Clone, Default)]
pub struct ScrubInspector(Rc<Cell<Option<ScrubPoint>>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrubPoint {
    pub seconds: f32,
    pub anchor_x: f32,
    pub fine: bool,
    pointer_x: f32,
    relative: bool,
}

impl ScrubInspector {
    pub fn point(&self) -> Option<ScrubPoint> {
        self.0.get()
    }
    pub fn clear(&self) {
        self.0.set(None);
    }

    fn sample(&self, rail: (f32, f32, f32), x: f32, y: f32, duration: f32, dragging: bool) -> f32 {
        let (left, width, center) = rail;
        let fine = dragging && center - y >= 36.0;
        // Stay relative after leaving fine mode so lowering the pointer never
        // jumps back to the absolute position under it.
        let previous = self
            .point()
            .filter(|p| dragging && width > 0.0 && (fine || p.relative));
        let seconds = if let Some(p) = previous {
            let speed = if fine { 0.1 } else { 1.0 };
            (p.seconds + (x - p.pointer_x) * speed * duration / width).clamp(0.0, duration)
        } else {
            timeline_value_at(x - left, width, duration)
        };
        self.0.set(Some(ScrubPoint {
            seconds,
            fine,
            pointer_x: x,
            relative: previous.is_some(),
            anchor_x: left + width * seconds / duration.max(f32::EPSILON),
        }));
        seconds
    }
}

/// Compact playback timeline. Mouse motion previews the new position; the
/// engine is called only on release or on a direct keyboard or assistive adjustment.
pub struct MediaScrubber<V> {
    id: ElementId,
    duration: f32,
    position: f32,
    focus: FocusHandle,
    preview: Rc<Cell<Option<f32>>>,
    seek: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    tactile_motion: Option<bool>,
    line_motion: Option<(f32, f32)>,
    player_motion: Option<(f32, f32, f32)>,
    inspector: Option<ScrubInspector>,
    waveform: Option<std::sync::Arc<[f32]>>,
}

impl<V: 'static> MediaScrubber<V> {
    pub fn new(
        id: ElementId,
        duration: f32,
        position: f32,
        focus: &FocusHandle,
        preview: Rc<Cell<Option<f32>>>,
        seek: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let duration = if duration.is_finite() {
            duration.max(0.)
        } else {
            0.
        };
        let position = if position.is_finite() {
            position.clamp(0., duration)
        } else {
            0.
        };
        Self {
            id,
            duration,
            position,
            focus: focus.clone(),
            preview,
            seek: Rc::new(seek),
            tactile_motion: None,
            line_motion: None,
            player_motion: None,
            inspector: None,
            waveform: None,
        }
    }

    /// Enable hover inspection and 10x finer scrubbing 36px above the rail.
    pub fn inspect(
        mut self,
        inspector: ScrubInspector,
        waveform: Option<std::sync::Arc<[f32]>>,
    ) -> Self {
        self.inspector = Some(inspector);
        self.waveform = waveform;
        self
    }

    /// A bare line with a 32px hit target. The host animates its emphasis and
    /// thumb together with the time labels, independently of the transport.
    pub fn minimal_line(mut self, hover: f32, press: f32) -> Self {
        self.player_motion = None;
        self.line_motion = Some((hover.clamp(0., 1.), press.clamp(0., 1.)));
        self
    }

    /// Host-driven ceramic fader. A folded dock retains the progress line and
    /// the same 32 px hit area, so a click during the transition cannot jump.
    pub fn player_rail(mut self, hover: f32, press: f32, fold: f32) -> Self {
        self.line_motion = None;
        self.player_motion = Some((hover.clamp(0., 1.), press.clamp(0., 1.), fold.clamp(0., 1.)));
        self
    }

    /// Self-animated ceramic fader for panels and compact players.
    pub fn tactile(mut self, reduced_motion: bool) -> Self {
        self.line_motion = None;
        self.player_motion = None;
        self.tactile_motion = Some(reduced_motion);
        self
    }

    pub fn into_element(self, palette: ControlPalette, cx: &mut Context<V>) -> Stateful<Div> {
        let duration = self.duration;
        let line = self.line_motion;
        let host = self.player_motion;
        let fold = host.map_or(0., |levels| levels.2);
        let levels = host.map(|(h, p, _)| (h, p)).or(line);
        let active = self.preview.get().is_some() && duration > 0.;
        let playing_position = self
            .preview
            .get()
            .filter(|p| p.is_finite())
            .unwrap_or(self.position)
            .clamp(0., duration);
        let origin_ratio = if duration > 0. {
            self.position / duration
        } else {
            0.
        };
        let motion = self.tactile_motion.filter(|_| levels.is_none());
        let visual_id = crate::support::sub_id(&self.id, "scrubber-lane");
        let gesture_id = crate::support::sub_id(&self.id, "scrubber-gesture");
        let binding = Rc::new(OnceCell::new());
        let paint_binding = binding.clone();
        let ratio = if duration > 0.0 {
            playing_position / duration
        } else {
            0.0
        };
        let value = (duration > 0.).then_some(ratio);
        let enabled = duration > 0.;
        let rail = Rc::new(Cell::new((0.0, 0.0, 0.0)));
        let paint_rail = rail.clone();
        let draw_inspection = self.inspector.clone();
        let down_inspection = self.inspector.clone();
        let inspector = self.inspector.clone();
        let down_axis = rail.clone();
        let waveform = self.waveform.filter(|bins| !bins.is_empty());
        let value_at = move |position: gpui::Point<gpui::Pixels>, dragging: bool| {
            let (left, width, center) = rail.get();
            let x = f32::from(position.x);
            match &inspector {
                Some(i) => i.sample(
                    (left, width, center),
                    x,
                    position.y.into(),
                    duration,
                    dragging,
                ),
                None => timeline_value_at(x - left, width, duration),
            }
        };
        let down_value = value_at.clone();
        let hover_value = value_at.clone();
        let move_value = value_at.clone();
        let release_value = value_at;
        let end_inspection = self.inspector.clone();
        let release_inspection = self.inspector.clone();
        let hover_inspection = self.inspector.clone();
        let key_inspection = self.inspector;
        let hover_preview = self.preview.clone();
        let leave_preview = self.preview.clone();
        let move_preview = self.preview.clone();
        let release_preview = self.preview.clone();
        let update_drag = cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
            if move_preview.get().is_none() {
                return;
            }
            if event.pressed_button == Some(MouseButton::Left) {
                move_preview.set(Some(move_value(event.position, true)));
            } else {
                // A missed release or a task switch is a cancellation.
                move_preview.set(None);
                if let Some(i) = &end_inspection {
                    i.clear();
                }
            }
            cx.notify();
        });
        let release_seek = self.seek.clone();
        let finish_drag = cx.listener(move |view, event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left && release_preview.take().is_some() {
                let value = release_value(event.position, true);
                if let Some(i) = &release_inspection {
                    i.clear();
                }
                release_seek(view, value, window, cx);
                cx.notify();
            }
        });
        let focus = self.focus.clone();
        let hovered = Rc::new(Cell::new(false));
        let paint_hovered = hovered.clone();
        let scrub = div()
            .id(self.id)
            .w_full()
            .min_w_0()
            .h(px(if levels.is_some() { 32. } else { 24. }))
            .relative()
            .role(Role::Slider)
            .aria_orientation(gpui::Orientation::Horizontal)
            .aria_label(crate::control_text("播放进度", "Playback position"))
            .aria_value(format!(
                "{playing_position:.0} / {duration:.0} {}",
                crate::control_text("秒", "s")
            ))
            .aria_numeric_value(playing_position as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(duration as f64)
            .aria_numeric_value_step(1.)
            .tab_index(if enabled { 0 } else { -1 })
            .track_focus(&self.focus.clone().tab_stop(duration > 0.))
            .rounded(px(5.0))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |s| s.border_color(rgb(palette.focus_ring)))
            .when(duration > 0.0, |s| s.cursor_pointer())
            .when(duration > 0.0 && hover_inspection.is_some(), |s| {
                s.on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
                    if hover_preview.get().is_none() && event.pressed_button.is_none() {
                        hover_value(event.position, false);
                        cx.notify();
                    }
                }))
            })
            .when(motion.is_some() || hover_inspection.is_some(), |s| {
                s.on_hover(cx.listener(move |_, &is_hovered: &bool, _, cx| {
                    if !is_hovered
                        && leave_preview.get().is_none()
                        && let Some(i) = &hover_inspection
                    {
                        i.clear();
                    }
                    hovered.set(is_hovered);
                    cx.notify();
                }))
            })
            .when(fold > 0., |s| {
                s.child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, _| {
                            player::folded(w, b, value, palette);
                        },
                    )
                    .absolute()
                    .inset_0()
                    .opacity(fold),
                )
            })
            .child(
                canvas(
                    move |bounds, window, cx| {
                        // The lane is interactive even when the ceramic has faded away.
                        let (start, width) = player::axis(bounds);
                        paint_rail.set((f32::from(start.x), width, f32::from(start.y)));
                        let capture =
                            window.use_keyed_state(gesture_id, cx, |_, _| None::<Gesture>);
                        if (!active || width <= 0.) && capture.read(cx).is_some() {
                            capture.update(cx, |g, _| *g = None);
                        }
                        let _ = paint_binding.set(capture);
                        motion.map(|_| {
                            window.use_keyed_state(visual_id, cx, |_, _| {
                                crate::slider::SliderSpringState::new()
                            })
                        })
                    },
                    move |bounds, visual, window, cx| {
                        if enabled {
                            window.on_mouse_event(
                                move |event: &MouseMoveEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        update_drag(event, window, cx);
                                    }
                                },
                            );
                            window.on_mouse_event(
                                move |event: &MouseUpEvent, phase, window, cx| {
                                    if phase == DispatchPhase::Capture {
                                        finish_drag(event, window, cx);
                                    }
                                },
                            );
                        }
                        let (start, width) = player::axis(bounds);
                        if width <= 0. || fold >= 1. {
                            return;
                        }
                        let (hover, press) = if let Some(levels) = levels {
                            levels
                        } else if let Some(visual) = visual {
                            let engaged = enabled
                                && (active
                                    || paint_hovered.get()
                                    || bounds.contains(&window.mouse_position()));
                            let reduced = motion.unwrap_or(false) || cx.reduce_motion();
                            visual.update(cx, |spring, _| {
                                spring.step(engaged, active, reduced, window)
                            })
                        } else {
                            (0., if active { 1. } else { 0. })
                        };
                        if line.is_some() {
                            crate::slider::paint_axis(
                                window,
                                start,
                                width,
                                value,
                                palette,
                                hover.max(press),
                                press,
                            );
                            if active && (ratio - origin_ratio).abs() * width > 8. {
                                let origin = start + point(px(origin_ratio * width), px(0.));
                                crate::slider::paint_cut(
                                    window,
                                    origin,
                                    4.,
                                    1.4,
                                    rgb(palette.text).opacity(0.55 * press),
                                );
                            }
                            return;
                        }
                        crate::slider::paint_player_rail(
                            window, start, width, value, palette, hover, press,
                        );
                        if enabled {
                            player::PlaybackRail {
                                start,
                                width,
                                progress: width * ratio,
                                origin: width * origin_ratio,
                                active,
                                inspector: draw_inspection.as_ref(),
                                waveform: waveform.as_deref(),
                            }
                            .paint(window, palette, hover, press);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .opacity(1. - fold),
            );
        if duration <= 0.0 {
            return scrub;
        }

        let direct_preview = self.preview.clone();
        let direct_inspection = key_inspection.clone();
        let direct_seek = self.seek.clone();
        let scrub = crate::RangeActions::continuous(0., duration, 1.).bind(
            scrub,
            playing_position,
            cx.listener(move |view, &next, window, cx| {
                direct_preview.set(None);
                if let Some(i) = &direct_inspection {
                    i.clear();
                }
                direct_seek(view, next, window, cx);
                cx.notify();
            }),
        );
        let down_preview = self.preview.clone();
        let key_preview = self.preview;
        let key_seek = self.seek;
        scrub
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, event: &MouseDownEvent, window, cx| {
                    if down_axis.get().1 <= 0. {
                        return;
                    }
                    let Some(capture) = binding.get() else { return };
                    focus.focus(window, cx);
                    capture.update(cx, |g, cx| {
                        *g = Some(Gesture::start(
                            &focus,
                            down_preview.clone(),
                            down_inspection.clone(),
                            window,
                            cx,
                        ));
                    });
                    down_preview.set(Some(down_value(event.position, false)));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                let value = match event.keystroke.key.as_str() {
                    "left" => playing_position - 1.0,
                    "right" => playing_position + 1.0,
                    "home" => 0.0,
                    "end" => duration,
                    "escape" if key_preview.take().is_some() => {
                        if let Some(i) = &key_inspection {
                            i.clear();
                        }
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    _ => return,
                };
                key_preview.set(None);
                if let Some(i) = &key_inspection {
                    i.clear();
                }
                key_seek(view, value.clamp(0.0, duration), window, cx);
                cx.stop_propagation();
                cx.notify();
            }))
    }
}

/// Media scrubber: tick ruler, progress band, playhead and caller-owned drag.
pub struct Timeline<V> {
    id: ElementId,
    duration: f32,
    playhead: f32,
    width: f32,
    height: f32,
    step: f32,
    marks: usize,
    reduced: bool,
    label: String,
    focus: FocusHandle,
    drag: Rc<Cell<bool>>,
    on_seek: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    _view: PhantomData<fn(&mut V)>,
}

impl<V: 'static> Timeline<V> {
    pub fn new(
        id: ElementId,
        duration: f32,
        playhead: f32,
        focus: &FocusHandle,
        drag: Rc<Cell<bool>>,
        on_seek: impl Fn(&mut V, f32, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let duration = if duration.is_finite() {
            duration.max(0.)
        } else {
            0.
        };
        Self {
            id,
            duration,
            playhead: if playhead.is_finite() {
                playhead.clamp(0., duration)
            } else {
                0.
            },
            width: 560.0,
            height: 56.0,
            step: (duration / 100.0).max(0.01),
            marks: 10,
            reduced: false,
            label: crate::control_text("时间标尺", "Time ruler").into(),
            focus: focus.clone(),
            drag,
            on_seek: Rc::new(on_seek),
            _view: PhantomData,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(80.0);
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step.max(0.0);
        self
    }

    pub fn marks(mut self, marks: usize) -> Self {
        self.marks = marks.clamp(2, 4096);
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn into_element(
        self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<V>,
    ) -> Stateful<Div> {
        let width = self.width;
        let height = self.height;
        let duration = self.duration;
        let playhead = self.playhead;
        let step = self.step;
        let actions = crate::RangeActions::stepped(0., duration, step);
        let norm = if duration > 0.0 {
            (playhead / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let id = crate::support::sub_id(&self.id, "ruler");
        let reduced = self.reduced;
        let marks = self.marks;
        let drag = self.drag;
        let paint_drag = drag.clone();
        let focus = self.focus;
        let paint_focus = focus.clone();
        let seek = self.on_seek;
        let move_seek = seek.clone();
        let down_seek = seek.clone();
        let travel = Rc::new(Cell::new((0., 0.)));
        let axis = travel.clone();
        let view = cx.entity().downgrade();
        let root = div()
            .id(self.id)
            .relative()
            .w(px(width))
            .h(px(height))
            .role(Role::Slider)
            .aria_orientation(gpui::Orientation::Horizontal)
            .aria_label(self.label)
            .aria_numeric_value(playhead as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(duration as f64)
            .aria_numeric_value_step(actions.increment() as f64)
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0))
            .child(
                canvas(
                    move |_, w, cx| {
                        w.use_keyed_state(id, cx, |_, _| crate::slider::SliderSpringState::new())
                    },
                    move |b, visual, w, cx| {
                        let left = b.left() + px(10.);
                        let span = (f32::from(b.size.width) - 20.).max(0.);
                        travel.set((f32::from(left), span));
                        if span <= 0. {
                            return;
                        }
                        if duration <= 0. || !paint_focus.is_focused(w) {
                            paint_drag.set(false);
                        }
                        let held = paint_drag.get();
                        let over = held
                            || (duration > 0.
                                && b.contains(&w.mouse_position())
                                && !w.last_input_was_touch());
                        let reduced = reduced || cx.reduce_motion();
                        let (hover, press) =
                            visual.update(cx, |v, _| v.step(over, held, reduced, w));
                        let start = point(left, b.top() + px(18.));
                        let ink = rgb(palette.text_muted);
                        let ticks = marks.min((span / 3.) as usize + 2);
                        w.with_unsnapped_paint(|w| {
                            for i in 0..ticks {
                                let long = i % 5 == 0 || i == ticks - 1;
                                let x = span * i as f32 / (ticks - 1) as f32;
                                let mark = Bounds::new(
                                    start + point(px(x - 0.6), px(16.)),
                                    size(px(1.2), px(if long { 10. } else { 5. })),
                                );
                                w.paint_quad(gpui::fill(
                                    mark,
                                    ink.opacity(if long { 0.75 } else { 0.36 }),
                                ));
                            }
                        });
                        crate::slider::paint_fader(w, start, span, norm, palette, hover, press);
                        // The same width is used for hit testing and painting, including
                        // in a shrinking flex column. A captured drag can leave the lane.
                        if !held {
                            return;
                        }
                        let moving = paint_drag.clone();
                        let pointer = view.clone();
                        let move_seek = move_seek.clone();
                        w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                            if phase != DispatchPhase::Capture || !moving.get() {
                                return;
                            }
                            if e.pressed_button != Some(MouseButton::Left) {
                                moving.set(false);
                                w.refresh();
                                return;
                            }
                            let t =
                                timeline_value_at(f32::from(e.position.x - left), span, duration);
                            let _ = pointer.update(cx, |s, cx| move_seek(s, t, w, cx));
                            cx.stop_propagation();
                        });
                        let up = paint_drag.clone();
                        w.on_mouse_event(move |e: &MouseUpEvent, phase, w, _| {
                            if phase == DispatchPhase::Capture
                                && e.button == MouseButton::Left
                                && up.replace(false)
                            {
                                w.refresh();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        if duration <= 0. {
            return root.opacity(0.48);
        }
        let direct_seek = seek.clone();
        let direct_drag = drag.clone();
        let root = actions.bind(
            root,
            playhead,
            cx.listener(move |view, &next, window, cx| {
                direct_drag.set(false);
                direct_seek(view, next, window, cx);
                cx.notify();
            }),
        );
        root.track_focus(&focus.clone().tab_stop(true))
            .tab_index(0)
            .cursor_pointer()
            .block_mouse_except_scroll()
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .on_hover(|_, window, _| window.refresh())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let (left, width) = axis.get();
                    if width <= 0. {
                        return;
                    }
                    focus.focus(window, cx);
                    drag.set(true);
                    down_seek(
                        view,
                        timeline_value_at(f32::from(event.position.x) - left, width, duration),
                        window,
                        cx,
                    );
                    cx.notify();
                    cx.stop_propagation();
                }),
            )
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if let Some(next) =
                    crate::slider_key_value(&event.keystroke, playhead, 0., duration, step)
                {
                    cx.stop_propagation();
                    if next != playhead {
                        seek(view, next, window, cx);
                    }
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_is_absolute_until_fine_drag_and_preserves_release_position() {
        let i = ScrubInspector::default();
        let rail = (10.0, 200.0, 80.0);
        assert_eq!(i.sample(rail, 110.0, 80.0, 100.0, false), 50.0);
        assert_eq!(i.sample(rail, 150.0, 30.0, 100.0, true), 52.0);
        assert!(i.point().unwrap().fine);
        assert_eq!(i.sample(rail, 150.0, 80.0, 100.0, true), 52.0);
        assert_eq!(i.sample(rail, 500.0, 80.0, 100.0, true), 100.0);
        i.clear();
        assert!(i.point().is_none());
        assert_eq!(i.sample(rail, 20.0, 80.0, 100.0, false), 5.0);
    }

    #[test]
    fn seek_maps_and_clamps() {
        assert_eq!(timeline_value_at(0.0, 200.0, 100.0), 0.0);
        assert_eq!(timeline_value_at(100.0, 200.0, 100.0), 50.0);
        assert_eq!(timeline_value_at(500.0, 200.0, 100.0), 100.0);
        assert_eq!(timeline_value_at(f32::NAN, 200.0, 100.0), 0.0);
    }
}

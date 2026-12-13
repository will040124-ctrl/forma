use std::{
    cell::Cell,
    marker::PhantomData,
    rc::Rc,
    time::Instant,
};

use forma_motion::{MotionPreset, MotionValue};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, Context, DispatchPhase, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Role, Stateful, Window, canvas, div, point, prelude::*,
    px, rgb, rgba, size,
};
use crate::support::{cap_finish, well_finish};

pub fn timeline_value_at(x: f32, width: f32, duration: f32) -> f32 {
    if !x.is_finite() || !width.is_finite() || width <= 0.0 || duration <= 0.0 {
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
    pub fn point(&self) -> Option<ScrubPoint> { self.0.get() }
    pub fn clear(&self) { self.0.set(None); }

    fn sample(&self, rail: (f32, f32, f32), x: f32, y: f32, duration: f32, dragging: bool) -> f32 {
        let (left, width, center) = rail;
        let fine = dragging && center - y >= 36.0;
        // Stay relative after leaving fine mode so lowering the pointer never
        // jumps back to the absolute position under it.
        let previous = self.point().filter(|p| dragging && width > 0.0 && (fine || p.relative));
        let seconds = if let Some(p) = previous {
            let speed = if fine { 0.1 } else { 1.0 };
            (p.seconds + (x - p.pointer_x) * speed * duration / width).clamp(0.0, duration)
        } else {
            timeline_value_at(x - left, width, duration)
        };
        self.0.set(Some(ScrubPoint {
            seconds, fine, pointer_x: x, relative: previous.is_some(),
            anchor_x: left + width * seconds / duration.max(f32::EPSILON),
        }));
        seconds
    }
}

/// Compact playback timeline. Mouse motion previews the new position; the
/// engine is called only on release or on a keyboard adjustment.
pub struct MediaScrubber<V> {
    id: ElementId,
    duration: f32,
    position: f32,
    focus: FocusHandle,
    preview: Rc<Cell<Option<f32>>>,
    seek: Rc<dyn Fn(&mut V, f32, &mut Window, &mut Context<V>)>,
    tactile_motion: Option<bool>,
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
        Self { id, duration: duration.max(0.0), position, focus: focus.clone(), preview, seek: Rc::new(seek), tactile_motion: None, inspector: None, waveform: None }
    }

    /// Enable hover inspection and 10x finer scrubbing 36px above the rail.
    pub fn inspect(mut self, inspector: ScrubInspector, waveform: Option<std::sync::Arc<[f32]>>) -> Self {
        self.inspector = Some(inspector);
        self.waveform = waveform;
        self
    }

    pub fn tactile(mut self, reduced_motion: bool) -> Self {
        self.tactile_motion = Some(reduced_motion);
        self
    }

    pub fn into_element(self, palette: ControlPalette, cx: &mut Context<V>) -> Stateful<Div> {
        const INSET: f32 = 7.0;
        let playing_position = self.preview.get().unwrap_or(self.position).clamp(0.0, self.duration);
        let active = self.preview.get().is_some();
        let duration = self.duration;
        let motion = self.tactile_motion;
        let visual_id = crate::support::sub_id(&self.id, "scrubber-lane");
        let shadow = crate::support::cap_shadow(palette);
        let ratio = if duration > 0.0 { playing_position / duration } else { 0.0 };
        let rail = Rc::new(Cell::new((0.0, 0.0, 0.0)));
        let paint_rail = rail.clone();
        let inspector = self.inspector.clone();
        let waveform = self.waveform.filter(|bins| !bins.is_empty());
        let value_at = move |position: gpui::Point<gpui::Pixels>, dragging: bool| {
            let (left, width, center) = rail.get();
            let x = f32::from(position.x);
            match &inspector {
                Some(i) => i.sample((left, width, center), x, position.y.into(), duration, dragging),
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
        let release_seek = self.seek.clone();
        let update_drag = cx.listener(move |view, event: &MouseMoveEvent, window, cx| {
            if move_preview.get().is_none() {
                return;
            }
            let value = move_value(event.position, true);
            if event.pressed_button == Some(MouseButton::Left) {
                move_preview.set(Some(value));
            } else if move_preview.take().is_some() {
                if let Some(i) = &end_inspection { i.clear(); }
                release_seek(view, value, window, cx);
            }
            cx.notify();
        });
        let release_seek = self.seek.clone();
        let finish_drag = cx.listener(move |view, event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left && release_preview.take().is_some() {
                let value = release_value(event.position, true);
                if let Some(i) = &release_inspection { i.clear(); }
                release_seek(view, value, window, cx);
                cx.notify();
            }
        });
        let focus = self.focus.clone();
        let hovered = Rc::new(Cell::new(false));
        let paint_hovered = hovered.clone();
        let scrub = div().id(self.id).w_full().min_w_0().h(px(24.0)).relative()
            .role(Role::Slider).aria_label("播放进度")
            .aria_value(format!("{playing_position:.0} / {duration:.0} 秒"))
            .tab_index(if duration > 0.0 { 0 } else { -1 })
            .track_focus(&self.focus).rounded(px(5.0)).border_1()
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
                    if !is_hovered && leave_preview.get().is_none()
                        && let Some(i) = &hover_inspection { i.clear(); }
                    hovered.set(is_hovered);
                    cx.notify();
                }))
            })
            .child(canvas(move |_, window, cx| {
                motion.map(|_| window.use_keyed_state(visual_id, cx, |_, _| {
                    (
                        MotionValue::new(0.0, MotionPreset::Natural).with_bounded_spring(),
                        MotionValue::new(0.0, MotionPreset::Snappy).with_bounded_spring(),
                        Option::<Instant>::None,
                    )
                }))
            }, move |bounds, visual, window, cx| {
                if duration > 0.0 {
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture { update_drag(event, window, cx); }
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture { finish_drag(event, window, cx); }
                    });
                }
                let width = (f32::from(bounds.size.width) - INSET * 2.0).max(0.0);
                let left = bounds.origin.x + px(INSET);
                let center = bounds.origin.y + bounds.size.height / 2.0;
                paint_rail.set((f32::from(left), width, center.into()));
                if width == 0.0 { return; }
                let (engage, press) = if let Some(visual) = visual {
                    let engaged = duration > 0.0
                        && (active || paint_hovered.get() || bounds.contains(&window.mouse_position()));
                    let reduced = motion.unwrap_or(false);
                    visual.update(cx, |(eng_spring, press_spring, previous), _| {
                        let now = Instant::now();
                        eng_spring.set_reduced(reduced);
                        press_spring.set_reduced(reduced);
                        eng_spring.retarget(if engaged { 1.0 } else { 0.0 });
                        press_spring.retarget(if active { 1.0 } else { 0.0 });
                        let dt = match *previous {
                            Some(prev) => {
                                let raw = now.duration_since(prev).as_secs_f32();
                                if raw > 0.032 { 1.0 / 120.0 } else { raw.clamp(1.0 / 240.0, 1.0 / 45.0) }
                            }
                            None => 1.0 / 120.0,
                        };
                        let moving = eng_spring.step(dt) | press_spring.step(dt);
                        if moving {
                            *previous = Some(now);
                            window.request_animation_frame();
                        } else {
                            *previous = None;
                        }
                        (eng_spring.value().clamp(0.0, 1.0), press_spring.value().clamp(0.0, 1.0))
                    })
                } else {
                    (0.0, if active { 1.0 } else { 0.0 })
                };
                let wave = if waveform.is_some() { press } else { 0.0 };
                let thickness = (4.0 + 3.5 * engage) * (1.0 - 0.80 * wave);
                let half_t = px(thickness * 0.5);
                let rail_bounds = Bounds {
                    origin: point(left, center - half_t),
                    size: size(px(width), px(thickness)),
                };
                let rail_color = if motion.is_some() {
                    let well = rgba(palette.elevation().well_bg);
                    let well_h = rgba(palette.elevation().well_hover);
                    gpui::Rgba {
                        r: well.r + (well_h.r - well.r) * engage,
                        g: well.g + (well_h.g - well.g) * engage,
                        b: well.b + (well_h.b - well.b) * engage,
                        a: well.a + (well_h.a - well.a) * engage,
                    }
                } else {
                    rgba((palette.text_muted << 8) | 0x52)
                };
                if let Some(rail) = crate::slider::smooth_capsule_path(rail_bounds) {
                    window.paint_path(rail, well_finish(rail_color, false));
                }
                if duration <= 0.0 { return; }
                let progress = width * ratio;
                if progress > 0.0 {
                    let fill_bounds = Bounds {
                        size: size(px(progress.max(thickness).min(width)), px(thickness)),
                        ..rail_bounds
                    };
                    if let Some(fill_path) = crate::slider::smooth_capsule_path(fill_bounds) {
                        window.paint_path(fill_path, cap_finish(rgb(palette.accent), 0.0));
                    }
                }
                if wave > 0.01 && let Some(samples) = waveform.as_deref() {
                    let count = ((width / 3.0) as usize).clamp(1, samples.len());
                    let pitch = width / count as f32;
                    for i in 0..count {
                        let span = &samples[i * samples.len() / count..(i + 1) * samples.len() / count];
                        let level = span.iter().copied().fold(0.0_f32, f32::max).clamp(0.0, 1.0);
                        let h = (2.0 + 18.0 * level) * wave;
                        let offset = (i as f32 + 0.5) * pitch;
                        let bar = Bounds {
                            origin: point(left + px(offset - 0.31 * pitch), center - px(h * 0.5)),
                            size: size(px(0.62 * pitch), px(h)),
                        };
                        let color = if offset <= progress { rgb(palette.accent) } else { rgb(palette.text_muted).opacity(0.56) };
                        window.paint_quad(gpui::fill(bar, color.opacity(wave)));
                    }
                }
                let x = left + px(progress);
                let pos = point(x, center);
                let radius = if motion.is_some() {
                    5.75 + 2.25 * engage + 0.85 * press
                } else if active {
                    6.5
                } else {
                    4.5
                };
                if motion.is_some() && (engage > 0.01 || press > 0.01) {
                    let halo_r = radius + 3.0 * engage + 1.6 * press;
                    let halo_bounds = Bounds {
                        origin: pos - point(px(halo_r), px(halo_r)),
                        size: size(px(halo_r * 2.0), px(halo_r * 2.0)),
                    };
                    if let Some(halo) = crate::slider::smooth_capsule_path(halo_bounds) {
                        window.paint_path(
                            halo,
                            rgb(palette.accent).opacity((0.075 * engage + 0.045 * press).clamp(0.0, 0.12)),
                        );
                    }
                }
                let dot = Bounds {
                    origin: pos - point(px(radius), px(radius)),
                    size: size(px(radius * 2.0), px(radius * 2.0)),
                };
                if motion.is_some() {
                    window.paint_drop_shadows(dot, gpui::Corners::all(px(radius)), &shadow);
                }
                let (thumb, border) = if motion.is_some() {
                    (rgb(0xf2f4f7), rgba(palette.elevation().cap_border))
                } else {
                    (rgb(palette.accent), rgb(palette.on_accent))
                };
                if let Some(knob) = crate::slider::smooth_capsule_path(dot) {
                    window.paint_path(knob, cap_finish(thumb, press));
                }
                if let Some(rim) = crate::slider::smooth_circle_ring_path(pos, (radius - 0.5).max(0.5), 1.0) {
                    window.paint_path(rim, border);
                }
            }).absolute().inset_0());
        if duration <= 0.0 { return scrub; }

        let down_preview = self.preview.clone();
        let key_preview = self.preview;
        let key_seek = self.seek;
        scrub.on_mouse_down(MouseButton::Left, cx.listener(move |_, event: &MouseDownEvent, window, cx| {
            focus.focus(window, cx);
            down_preview.set(Some(down_value(event.position, false)));
            cx.stop_propagation();
            cx.notify();
        }))
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
            let value = match event.keystroke.key.as_str() {
                "left" => playing_position - 1.0,
                "right" => playing_position + 1.0,
                "home" => 0.0,
                "end" => duration,
                "escape" if key_preview.take().is_some() => {
                    if let Some(i) = &key_inspection { i.clear(); }
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                _ => return,
            };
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
        let duration = duration.max(0.0);
        Self {
            id,
            duration,
            playhead: playhead.clamp(0.0, duration),
            width: 560.0,
            height: 56.0,
            step: (duration / 100.0).max(0.01),
            marks: 10,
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
        self.marks = marks.max(2);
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
        let norm = if duration > 0.0 {
            (playhead / duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let x = norm * width;
        let origin = Rc::new(Cell::new(0.0));
        let paint_origin = origin.clone();
        let drag = self.drag.clone();
        let ruler_y = height - 18.0;

        let mut root = div()
            .id(self.id)
            .relative()
            .w(px(width))
            .h(px(height))
            .rounded(px(metrics.control_radius))
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| bounds,
                    move |_outer, bounds, _window, _| {
                        paint_origin.set(f32::from(bounds.origin.x));
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .top(px(ruler_y))
                    .h(px(1.0))
                    .bg(rgb(palette.border)),
            );

        for index in 0..self.marks {
            let t = index as f32 / (self.marks - 1) as f32;
            root = root.child(
                div()
                    .absolute()
                    .left(px(t * (width - 1.0)))
                    .top(px(ruler_y))
                    .w(px(1.0))
                    .h(px(if index % 5 == 0 { 8.0 } else { 4.0 }))
                    .bg(rgb(palette.border)),
            );
        }

        root = root
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(18.0))
                    .w(px(x))
                    .h(px(3.0))
                    .rounded_full()
                    .bg(rgb(palette.text)),
            )
            .child(
                div()
                    .absolute()
                    .left(px((x - 2.0).max(0.0)))
                    .top(px(8.0))
                    .w(px(4.0))
                    .h(px(height - 30.0))
                    .rounded_full()
                    .bg(rgb(palette.text)),
            )
            .child(
                div()
                    .absolute()
                    .left(px((x - 5.0).clamp(0.0, width - 10.0)))
                    .top(px(4.0))
                    .w(px(10.0))
                    .h(px(10.0))
                    .rounded_full()
                    .bg(rgb(palette.text))
                    .border_2()
                    .border_color(rgb(palette.card)),
            );

        let focus = self.focus.clone();
        let seek = self.on_seek.clone();
        let origin_down = origin.clone();
        let origin_move = origin.clone();
        let drag_down = drag.clone();
        let drag_move = drag.clone();
        let drag_up = drag.clone();

        root.on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let seek = seek.clone();
                move |view: &mut V,
                      event: &MouseDownEvent,
                      window: &mut Window,
                      cx: &mut Context<V>| {
                    focus.focus(window, cx);
                    drag_down.set(true);
                    let local = f32::from(event.position.x) - origin_down.get();
                    seek(
                        view,
                        timeline_value_at(local, width, duration),
                        window,
                        cx,
                    );
                }
            }),
        )
        .on_mouse_move(cx.listener({
            let seek = seek.clone();
            move |view: &mut V,
                  event: &MouseMoveEvent,
                  window: &mut Window,
                  cx: &mut Context<V>| {
                if !drag_move.get() {
                    return;
                }
                let local = f32::from(event.position.x) - origin_move.get();
                seek(
                    view,
                    timeline_value_at(local, width, duration),
                    window,
                    cx,
                );
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener({
                let drag_up = drag_up.clone();
                move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                    drag_up.set(false);
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener({
                let drag_up = drag_up.clone();
                move |_: &mut V, _: &MouseUpEvent, _: &mut Window, _: &mut Context<V>| {
                    drag_up.set(false);
                }
            }),
        )
        .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
            let next = match event.keystroke.key.as_str() {
                "left" => playhead - step,
                "right" => playhead + step,
                "home" => 0.0,
                "end" => duration,
                _ => return,
            };
            cx.stop_propagation();
            seek(view, next.clamp(0.0, duration), window, cx);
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

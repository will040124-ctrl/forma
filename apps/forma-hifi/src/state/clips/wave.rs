use forma_ui::{ControlFeedback as _, ReliefKind, ReliefMotion};
use super::*;
use gpui::{
    Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, canvas, fill, point, px,
    rgb, rgba, size,
};

#[derive(Clone, Copy)]
struct Drag {
    start: f64,
    edge: Option<bool>,
}

#[derive(Default)]
pub(super) struct Wave {
    samples: Option<Arc<[f32]>>,
    failed: bool,
    bounds: Rc<Cell<[f32; 2]>>,
    cancel: Arc<AtomicBool>,
    drag: Option<Drag>,
}

impl Drop for Wave {
    fn drop(&mut self) {
        self.cancel.store(true, AtomicOrdering::Relaxed);
    }
}

impl Clips {
    pub(crate) fn cancel_wave(&self) {
        if let Some(draft) = &self.draft {
            draft.wave.cancel.store(true, AtomicOrdering::Relaxed);
        }
    }
}

impl Wave {
    pub(super) fn envelope(&self) -> Vec<u8> {
        self.samples
            .as_deref()
            .unwrap_or_default()
            .chunks(2)
            .map(|pair| (pair.iter().copied().fold(0f32, f32::max) * 255.).round() as u8)
            .collect()
    }
    pub(super) fn load(source: &Source, cx: &mut Context<AppState>) -> Self {
        let wave = Self::default();
        let cancel = wave.cancel.clone();
        let token = cancel.clone();
        let path = source.path.clone();
        let cue = source.cue_start.unwrap_or(0.);
        let length = source.duration;
        let job = cx
            .background_executor()
            .spawn(async move { crate::seek_preview::waveform(&path, cue, length, &cancel) });
        cx.spawn(async move |weak, cx| {
            let samples = job.await;
            let _ = weak.update(cx, |s, cx| {
                if !token.load(AtomicOrdering::Relaxed)
                    && let Some(d) = s.clips.draft.as_mut()
                    && Arc::ptr_eq(&token, &d.wave.cancel)
                {
                    d.wave.failed = samples.is_none();
                    d.wave.samples = samples;
                    cx.notify();
                }
            });
        })
        .detach();
        wave
    }

    fn seconds(&self, x: f32, duration: f64) -> f64 {
        let [left, w] = self.bounds.get();
        duration * f64::from(((x - left) / w.max(1.)).clamp(0., 1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waveform_scales_to_the_viewport_and_releases_the_decoder() {
        let wave = Wave::default();
        let cancel = wave.cancel.clone();
        wave.bounds.set([54., 320.]);
        for (x, position) in [
            (0., 0.),
            (54., 0.),
            (134., 60.),
            (214., 120.),
            (374., 240.),
            (500., 240.),
        ] {
            assert_eq!(wave.seconds(x, 240.), position);
        }
        drop(wave);
        assert!(cancel.load(AtomicOrdering::Relaxed));
    }
}

impl Draft {
    fn wave_drag(&mut self, x: f32, finish: bool) {
        let Some(Drag { start, edge }) = self.wave.drag else {
            return;
        };
        let time = self.wave.seconds(x, self.source.duration);
        if let Some(right) = edge {
            self.move_edge(right, time);
        } else if (time - start).abs() >= MIN_SPAN {
            self.set_range(start, time);
        } else if finish {
            self.move_edge((time - self.b).abs() < (time - self.a).abs(), time);
        }
        if finish {
            self.wave.drag = None;
        }
    }
}

impl AppState {
    pub(super) fn clip_wave(
        &self,
        draft: &Draft,
        height: f32,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let p = self.palette();
        let start = draft.a / draft.source.duration;
        let end = draft.b / draft.source.duration;
        let pos = self
            .stage_position()
            .filter(|_| {
                self.current_track()
                    .is_some_and(|t| draft.source.identifies(t))
            })
            .map(|t| (t / draft.source.duration).clamp(0., 1.));
        let bounds = draft.wave.bounds.clone();
        let samples = draft.wave.samples.clone();
        let held = draft.wave.drag.and_then(|drag| drag.edge);
        let material = self.surfaces.get(SurfaceTarget::Search);
        let message = if draft.wave.failed {
            "无法读取波形，仍可拖动选段"
        } else {
            "正在读取波形…"
        };
        div()
            .id("clip:waveform")
            .w_full()
            .h(px(height))
            .flex_none()
            .relative()
            .overflow_hidden()
            .rounded(px(12.))
            .child(forma_ui::instrument_panel(p, 12., material))
            .cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(d) = &mut s.clips.draft {
                        let start = d.wave.seconds(e.position.x.into(), d.source.duration);
                        let eps =
                            d.source.duration * 8. / f64::from(d.wave.bounds.get()[1].max(1.));
                        let right = (d.b - start).abs() < (d.a - start).abs();
                        let edge =
                            ((start - if right { d.b } else { d.a }).abs() <= eps).then_some(right);
                        d.wave.drag = Some(Drag { start, edge });
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.dragging()
                    && let Some(d) = &mut s.clips.draft
                    && d.wave.drag.is_some()
                {
                    d.wave_drag(e.position.x.into(), false);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    if let Some(d) = &mut s.clips.draft {
                        d.wave_drag(e.position.x.into(), true);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| {
                    if let Some(d) = &mut s.clips.draft
                        && d.wave.drag.is_some()
                    {
                        d.wave_drag(e.position.x.into(), true);
                        cx.notify();
                    }
                }),
            )
            .when(samples.is_none(), |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(rgb(p.text_muted))
                        .child(message),
                )
            })
            .child(
                canvas(
                    move |b, _, _| bounds.set([b.origin.x.into(), b.size.width.into()]),
                    move |b, _, window, _| {
                        let w = f32::from(b.size.width);
                        let h = f32::from(b.size.height);
                        let a = w * start as f32;
                        let z = w * end as f32;
                        let rect = |x: f32, y: f32, width: f32, height: f32| {
                            Bounds::new(
                                point(b.origin.x + px(x), b.origin.y + px(y)),
                                size(px(width), px(height)),
                            )
                        };
                        window.paint_quad(fill(
                            rect(a, 0., (z - a).max(1.), h),
                            rgba((p.accent << 8) | 35),
                        ));
                        if let Some(data) = samples.filter(|v| !v.is_empty()) {
                            let columns = ((w / 3.6) as usize).clamp(1, data.len());
                            for i in 0..columns {
                                let x = w * (i as f32 + 0.5) / columns as f32;
                                let level = data
                                    [i * data.len() / columns..(i + 1) * data.len() / columns]
                                    .iter()
                                    .copied()
                                    .fold(0f32, f32::max);
                                let height = (h * 0.77 * level.sqrt()).max(2.);
                                let color = if x >= a && x <= z {
                                    rgb(p.accent)
                                } else {
                                    rgba((p.text_muted << 8) | 99)
                                };
                                window.paint_quad(
                                    fill(rect(x - 1.1, (h - height) * 0.5, 2.2, height), color)
                                        .corner_radii(px(1.1)),
                                );
                            }
                        }
                        for (right, x) in [(false, a), (true, z)] {
                            let x = x.clamp(5., (w - 5.).max(5.));
                            window.paint_quad(fill(rect(x - 1., 0., 2., h), rgb(p.accent)));
                            // The edge line and its grip share the same exact
                            // time coordinate even at the mechanical stop.
                            let pressure = if held == Some(right) { 0.84 } else { 0. };
                            forma_ui::paint_keycap(
                                rect(x - 5., (h - 26.) * 0.5, 10., 26.),
                                5.,
                                p,
                                pressure,
                                window,
                            );
                            window.paint_quad(
                                fill(rect(x - 0.7, (h - 11.) * 0.5, 1.4, 11.), rgb(p.text))
                                    .corner_radii(px(0.7)),
                            );
                        }
                        if let Some(time) = pos {
                            let x = w * time as f32;
                            window.paint_quad(fill(rect(x - 0.8, 0., 1.6, h), rgb(0xe7804b)));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(draft.markers.iter().rev().map(|&(index, a, b)| {
                let duration = draft.source.duration;
                let color = if self.theme_light { 0xa85729 } else { 0xffc27c };
                let motion = ReliefMotion::default();
                let marker = motion.clone();
                div()
                    .id(gpui::ElementId::named_usize("clip:marker", index))
                    .absolute()
                    .left(gpui::relative((a / duration) as f32))
                    .w(gpui::relative(((b - a) / duration) as f32))
                    .min_w(px(7.))
                    .h(px(12.))
                    .bottom_0()
                    .role(gpui::Role::Button)
                    .aria_label(self.clips.db.items[index].name.clone())
                    .tab_index(0)
                    .cursor_pointer()
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .focus_visible(move |r| r.bg(rgb(p.focus_ring).opacity(0.22)))
                    .relief_feedback(p, false, self.reduced, ReliefKind::Inscription, motion.clone())
                    .child(motion.wrap(
                        canvas(
                            |_, _, _| (),
                            move |b, _, w, _| {
                                let pose = marker.pose();
                                let ink = rgb(color);
                                let light = 0.18 + 0.08 * pose.hover - 0.22 * pose.press;
                                let top = ink.blend(rgb(0xfff6df).opacity(light));
                                let bottom = ink.blend(rgb(0x1f1007).opacity(0.20 - 0.18 * pose.press));
                                let finish = gpui::linear_gradient(
                                    180.,
                                    gpui::linear_color_stop(top, 0.),
                                    gpui::linear_color_stop(bottom, 1.),
                                );
                                w.paint_quad(fill(b, finish).corner_radii(px(2.5)));
                            },
                        )
                        .h(px(5.))
                        .w_full(),
                    ))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |s, _: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        s.clips.reveal_marker(index);
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }
}

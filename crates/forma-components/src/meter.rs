//! Stereo level readout in dBFS. Values are provided by the caller, never
//! sampled on the UI thread. A static reading schedules no continuing frames.
use crate::{numeric::Domain, support::sub_id};
use forma_material::SurfaceInset;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, Div, ElementId, Role, Stateful, Window, canvas, div, fill, point, prelude::*, px, rgb,
    size,
};
use std::time::Instant;

const FLOOR: f32 = -60.;
fn level(v: f32) -> f32 {
    Domain::new(FLOOR, 0., 1.).limit(v)
}
fn fraction(v: f32) -> f32 {
    ((level(v) - FLOOR) / -FLOOR).clamp(0., 1.)
}

struct Reading {
    value: f32,
    peak: f32,
    hold: f32,
    last: Option<Instant>,
}

impl Reading {
    fn at(value: f32) -> Self {
        Self {
            value,
            peak: value,
            hold: 0.,
            last: None,
        }
    }

    fn advance(&mut self, target: f32, dt: f32, reduced: bool) -> bool {
        if reduced {
            *self = Self::at(target);
            return false;
        }
        if target >= self.peak {
            self.peak = target;
            self.hold = 0.;
        } else {
            if self.hold == 0. && self.value == self.peak {
                self.hold = 0.42;
            }
            let fall = (dt - self.hold).max(0.);
            self.hold = (self.hold - dt).max(0.);
            self.peak = (self.peak - 24. * fall).max(target);
        }
        // Fast attack, a slower release and a separate peak hold.
        let tau = if target > self.value { 0.022 } else { 0.145 };
        self.value += (target - self.value) * (1. - (-dt / tau).exp());
        if (self.value - target).abs() < 0.015 {
            self.value = target;
        }
        self.peak = self.peak.max(self.value);
        if (self.peak - target).abs() < 0.015 {
            self.peak = target;
        }
        self.value != target || self.peak != target
    }

    fn sample(&mut self, target: f32, reduced: bool, w: &mut Window) {
        let now = Instant::now();
        let dt = self.last.map_or(1. / 120., |t| {
            now.saturating_duration_since(t).as_secs_f32()
        });
        if self.advance(target, dt, reduced) {
            self.last = Some(now);
            w.request_animation_frame();
        } else {
            self.last = None;
        }
    }
}

/// Two calibrated instruments. Supply two levels in dBFS. Non-finite input
/// below the floor means silence. Positive readings light the overload end.
pub struct StereoMeter {
    id: ElementId,
    db: [f32; 2],
    label: String,
    reduced: bool,
}

impl StereoMeter {
    pub fn new(id: ElementId, db: [f32; 2]) -> Self {
        Self {
            id,
            db,
            label: crate::control_text("电平", "Level").to_owned(),
            reduced: false,
        }
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    pub fn reduced_motion(mut self, v: bool) -> Self {
        self.reduced = v;
        self
    }
    pub fn into_element(self, p: ControlPalette, m: ControlMetrics) -> Stateful<Div> {
        let mut group = div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .gap(px(5.))
            .w_full()
            .flex_none();
        for (i, id) in ["L", "R"].into_iter().enumerate() {
            let input = self.db[i];
            let db = level(input);
            let reduced = self.reduced;
            let text = if db <= FLOOR {
                "−∞".to_owned()
            } else {
                format!("{db:.1}")
            };
            let ink = if input >= 0. { p.error } else { p.text };
            let value = div()
                .id(sub_id(&self.id, id))
                .relative()
                .h(px(13.))
                .flex_1()
                .min_w_0()
                .role(Role::Meter)
                .aria_label(format!("{} {id}", self.label))
                .aria_numeric_value(db as f64)
                .aria_min_numeric_value(FLOOR as f64)
                .aria_max_numeric_value(0.)
                .aria_value(format!("{text} dBFS"))
                .child(
                    canvas(
                        |_, _, _| {},
                        move |b, _, w, cx| {
                            let reduced = reduced || cx.reduce_motion();
                            let (lit, peak) = w.with_global_id("level".into(), |gid, w| {
                                w.with_element_state(gid, |prior: Option<Reading>, w| {
                                    let mut r = prior.unwrap_or_else(|| Reading::at(db));
                                    r.sample(db, reduced, w);
                                    ((fraction(r.value), fraction(r.peak)), r)
                                })
                            });
                            let width = f32::from(b.size.width);
                            if width < 8. {
                                return;
                            }
                            let floor = SurfaceInset::selector_channel(!p.is_dark());
                            forma_gpui::paint_surface_inset(w, b, 3.2, floor);
                            let cells = ((width - 6.) / 5.).round().clamp(4., 104.) as usize;
                            let pitch = (width - 6.) / cells as f32;
                            let count = (cells as f32 * lit).round() as usize;
                            let peak_cell = (cells as f32 * peak).ceil() as usize;
                            for k in 0..cells {
                                let bar = Bounds::new(
                                    b.origin + point(px(3. + pitch * k as f32), px(2.65)),
                                    size(px((pitch - 1.15).max(0.6)), px(7.7)),
                                );
                                let tone = if k + 1 == cells && input >= 0. {
                                    rgb(p.error)
                                } else if (k + 1) as f32 / cells as f32 > 0.9 {
                                    rgb(if p.is_dark() { 0xe1bd81 } else { 0x97622c })
                                } else {
                                    rgb(p.accent)
                                };
                                let color = if k < count || k + 1 == peak_cell {
                                    tone
                                } else {
                                    rgb(p.text).opacity(if p.is_dark() { 0.10 } else { 0.07 })
                                };
                                w.paint_quad(fill(bar, color).corner_radii(px(0.65)));
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            group = group.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(m.meta_size))
                    .child(div().w(px(12.)).text_color(rgb(p.text_muted)).child(id))
                    .child(value)
                    .child(
                        div()
                            .w(px(38.))
                            .text_right()
                            .text_color(rgb(ink))
                            .child(text),
                    ),
            );
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_hold_then_release_without_an_idle_clock() {
        assert_eq!(fraction(f32::NEG_INFINITY), 0.);
        assert_eq!(fraction(f32::NAN), 0.);
        assert_eq!(fraction(1.), 1.);
        let mut r = Reading::at(-6.);
        assert!(!r.advance(-6., 0.1, false));
        assert!(r.advance(-30., 0.2, false));
        assert_eq!(r.peak, -6.);
        assert!(r.value < r.peak);
        for _ in 0..300 {
            r.advance(-30., 1. / 120., false);
        }
        assert!(!r.advance(-30., 0.1, false));
        assert_eq!((r.peak, r.value), (-30., -30.));
        assert!(!r.advance(-2., 0., true));
        assert_eq!((r.peak, r.value), (-2., -2.));
    }
}

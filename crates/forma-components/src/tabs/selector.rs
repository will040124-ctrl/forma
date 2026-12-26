//! The captions are printed on the glass. There is only one moving part.
//! Read actual row centres during prepaint so translated headings, scrolling
//! and fractional desktop scales never introduce a second set of spacings.
mod drag;

use crate::{ReliefMotion, relief::Cap};
use forma_material::SurfaceInset;
use forma_theme::ControlPalette;
use gpui::{
    App, Bounds, Canvas, FocusHandle, Hitbox, Pixels, SpringConfig, SpringState, Window, canvas,
    fill, point, prelude::*, px, rgb, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

const AXIS: f32 = 7.2;
const CAP_WIDTH: f32 = 12.8;
const CAP_HEIGHT: f32 = 20.8;
// The stem runs in the slot. The two shoulders of the glazed cap always
// overlap the opening, including when the stem touches either stop.
const SLOT_WIDTH: f32 = 4.8;
pub(super) const LABEL_INSET: f32 = 22.;

pub(super) struct Selector {
    active: usize,
    positions: Rc<[Cell<Option<Pixels>>]>,
    motion: ReliefMotion,
    input: Rc<RefCell<Option<drag::Grip>>>,
}

impl Selector {
    pub(super) fn new(active: usize, count: usize) -> Self {
        Self {
            active,
            positions: vec![Cell::new(None); count].into(),
            motion: ReliefMotion::default(),
            input: Rc::default(),
        }
    }

    pub(super) fn active_motion(&self) -> ReliefMotion {
        self.motion.clone()
    }

    /// The tab list owns focus. The track itself is only a canvas, so
    /// cancellation must be handled by that same keyboard target.
    pub(super) fn cancellation(&self) -> impl Fn() -> bool + use<> {
        let input = self.input.clone();
        move || input.borrow().as_ref().is_some_and(drag::Grip::cancel)
    }

    pub(super) fn measure(&self, index: usize) -> Canvas<()> {
        let slots = self.positions.clone();
        canvas(
            move |b, _, _| slots[index].set(Some(b.center().y)),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn overlay(
        self,
        palette: ControlPalette,
        reduced: bool,
        focus: FocusHandle,
        change: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Canvas<Option<Hitbox>> {
        // Only the guide accepts a drag. A press anywhere on the legend
        // keeps normal tab click and cancellation semantics.
        let measured = self.positions.clone();
        canvas(
            move |bounds, w, _| drag::hitbox(&measured, bounds, w),
            move |bounds, hit, w, cx| {
                let Some(hit) = hit else { return };
                if bounds.is_empty() {
                    return;
                }
                let rows = &self.positions;
                let (Some(start), Some(end), Some(goal)) = (
                    rows[0].get(),
                    rows[rows.len() - 1].get(),
                    rows[self.active].get(),
                ) else {
                    return;
                };
                let target = Target {
                    index: self.active,
                    first: (start - bounds.top()).into(),
                    last: (end - bounds.top()).into(),
                    position: (goal - bounds.top()).into(),
                    scale: w.scale_factor(),
                };
                if target.first > target.last {
                    return;
                }
                let reduced = reduced || cx.reduce_motion();
                let pose = self.motion.pose();
                let (grip, pressure) = drag::Grip::retained(&focus, target, reduced, w, cx);
                self.input.replace(Some(grip.clone()));
                let direct = grip.offset(bounds, target);
                let (offset, lift) = w.with_global_id("porcelain-selector".into(), |id, w| {
                    w.with_element_state(id, |previous: Option<Carriage>, w| {
                        let mut carriage = previous.unwrap_or_else(|| Carriage::at(target));
                        if let Some(position) = direct {
                            carriage.axis = SpringState {
                                position,
                                velocity: 0.,
                            };
                            carriage.last_tick = Some(Instant::now());
                        } else {
                            carriage.advance(target, Instant::now(), reduced);
                        }
                        if direct.is_none() && carriage.last_tick.is_some() {
                            w.request_animation_frame();
                        }
                        ((carriage.axis.position, carriage.lift()), carriage)
                    })
                });
                let x = w.pixel_snap(bounds.left() + px(AXIS));
                paint_slot(x, start, end, palette.is_dark(), w);
                // As it comes to a stop the cap settles back on its seat.
                // Its width and height are rigid during travel and reversals.
                let mut cap = Cap::neutral(palette);
                cap.hover = (pose.hover + 0.34 * lift).min(1.);
                cap.pressure = (0.28 + 0.72 * pose.press.max(pressure)) * (1. - lift);
                let y = bounds.top() + px(offset);
                let centre = point(x, y);
                let body = Bounds::centered_at(centre, size(px(CAP_WIDTH), px(CAP_HEIGHT)));
                cap.paint(body, 4.4, w);
                // One recessed index cut through the glaze, aligned with the
                // axis of the label. Both lips belong to the ceramic face.
                let mark = Bounds::centered_at(centre, size(px(6.4), px(1.28)));
                w.paint_quad(
                    fill(
                        mark + point(px(0.), px(0.76)),
                        rgb(0xfffdf6).opacity(if palette.is_dark() { 0.15 } else { 0.80 }),
                    )
                    .corner_radii(px(0.43)),
                );
                w.paint_quad(fill(mark, rgb(palette.accent).opacity(0.90)).corner_radii(px(0.43)));
                grip.bind(hit, centre, self.positions, focus, change, w);
            },
        )
        .absolute()
        .inset_0()
    }
}

fn paint_slot(x: Pixels, top: Pixels, bottom: Pixels, dark: bool, w: &mut Window) {
    let end = px(SLOT_WIDTH * 0.5 + 0.85);
    let channel = Bounds::new(
        point(x - px(SLOT_WIDTH * 0.5), top - end),
        size(px(SLOT_WIDTH), bottom - top + end * 2.),
    );
    forma_gpui::paint_surface_inset(
        w,
        channel,
        SLOT_WIDTH * 0.5,
        SurfaceInset::selector_channel(!dark),
    );
}

#[derive(Clone, Copy)]
struct Target {
    index: usize,
    first: f32,
    last: f32,
    position: f32,
    scale: f32,
}

struct Carriage {
    target: Target,
    axis: SpringState,
    last_tick: Option<Instant>,
}

impl Carriage {
    fn at(target: Target) -> Self {
        Self {
            target,
            axis: SpringState {
                position: target.position,
                velocity: 0.,
            },
            last_tick: None,
        }
    }

    fn lift(&self) -> f32 {
        // Maximum elevation at transit speed. Near rest the continuous
        // slope eases the change in the contact shadow.
        let v = (self.axis.velocity.abs() / 400.).min(1.);
        v * (2. - v)
    }

    fn advance(&mut self, target: Target, now: Instant, snap: bool) {
        let old = self.target;
        if snap
            || old.scale != target.scale
            || (old.first - target.first).abs() > 0.5
            || (old.last - target.last).abs() > 0.5
            || (old.index == target.index
                && (self.last_tick.is_none() || (old.position - target.position).abs() > 0.5))
        {
            *self = Self::at(target);
            return;
        }
        let dt = self.last_tick.map_or(1. / 120., |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let spring = SpringConfig::new(784., 56., 1.);
        self.axis = spring.step(self.axis, target.position, dt);
        self.target = target;
        if self.axis.position < target.first || self.axis.position > target.last {
            self.axis.position = self.axis.position.clamp(target.first, target.last);
            self.axis.velocity = 0.;
        }
        if spring.is_settled(self.axis, target.position, 0.18 / target.scale.max(1.)) {
            *self = Self::at(target);
        } else {
            self.last_tick = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn row(index: usize) -> Target {
        Target {
            index,
            first: 40.,
            last: 342.,
            position: [40., 78., 153., 191., 266., 304., 342.][index],
            scale: 1.25,
        }
    }

    #[test]
    fn retargeting_preserves_motion_and_stays_within_the_channel() {
        for hz in [30., 60., 90., 120., 144.] {
            let tick = Duration::from_secs_f32(1. / hz);
            let mut clock = Instant::now();
            let mut s = Carriage::at(row(0));
            s.advance(row(6), clock, false);
            clock += tick;
            s.advance(row(6), clock, false);
            assert!(s.lift() > 0.);
            let moving = s.axis;
            s.advance(row(1), clock, false);
            assert!((moving.position - s.axis.position).abs() < 0.001);
            assert!((moving.velocity - s.axis.velocity).abs() < 0.001);
            for _ in 0..hz as usize {
                clock += tick;
                s.advance(row(1), clock, false);
                assert!((40.0..=342.0).contains(&s.axis.position));
            }
            assert_eq!(s.axis.position, 78.);
            assert!(s.last_tick.is_none());
            assert_eq!(s.lift(), 0.);
        }
    }

    #[test]
    fn no_initial_flight_and_snap_on_resize_scale_or_reduced_motion() {
        let mut s = Carriage::at(row(2));
        let now = Instant::now();
        assert_eq!(s.axis.position, 153.);
        s.advance(row(3), now, true);
        assert_eq!(s.axis.position, 191.);
        s.advance(
            Target {
                scale: 2.,
                ..row(6)
            },
            now,
            false,
        );
        assert_eq!(s.axis.position, 342.);
        s.advance(
            Target {
                scale: 2.,
                last: 360.,
                ..row(4)
            },
            now,
            false,
        );
        assert_eq!(s.axis.position, 266.);
        assert_eq!(s.lift(), 0.);
    }
}

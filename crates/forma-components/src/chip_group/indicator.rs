//! Navigation meters follow the measured position of the active tab.
use crate::feedback::interaction;
use forma_theme::ControlPalette;
use gpui::{
    Bounds, Canvas, Pixels, Size, SpringConfig, SpringState, canvas, fill, point, prelude::*, px,
    rgb, size,
};
use std::{
    cell::Cell,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Style {
    Navigation,
    Sidebar,
}

pub(crate) struct Indicator {
    pub index: usize,
    style: Style,
    layout: u64,
    button: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Indicator {
    pub fn new<'a>(
        labels: impl Iterator<Item = &'a str>,
        index: usize,
        style: Style,
        align_end: bool,
        font_size: f32,
    ) -> Self {
        let mut layout = DefaultHasher::new();
        style.hash(&mut layout);
        align_end.hash(&mut layout);
        font_size.to_bits().hash(&mut layout);
        for label in labels {
            label.hash(&mut layout);
        }
        Self {
            index,
            style,
            layout: layout.finish(),
            button: Rc::new(Cell::new(None)),
        }
    }

    pub fn measure(&self) -> Canvas<()> {
        let button = self.button.clone();
        canvas(
            move |bounds, _, _| button.set(Some(bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub fn underlay(&self, p: ControlPalette, reduced: bool) -> impl IntoElement + use<> {
        let button = self.button.clone();
        let (layout, index, style) = (self.layout, self.index, self.style);
        interaction(false, reduced, move |track, state, window| {
            let Some(bounds) = button.get() else { return };
            let bounds = bounds.intersect(&track);
            if bounds.is_empty() {
                return;
            }
            let target = Target {
                layout,
                index,
                scale: window.scale_factor(),
                track: track.size,
                slot: Bounds::new(bounds.origin - track.origin, bounds.size),
                vertical: style == Style::Sidebar,
            };
            let (cap, speed) = window.with_global_id("active-slot".into(), |id, window| {
                window.with_element_state(id, |prior: Option<Slide>, window| {
                    let mut slide = prior.unwrap_or_else(|| Slide::at(target));
                    slide.advance(target, Instant::now(), state.reduced);
                    if slide.last.is_some() {
                        window.request_animation_frame();
                    }
                    let cap = slide.bounds(track);
                    ((cap, (slide.start.velocity.abs() / 710.).min(1.)), slide)
                })
            });
            if cap.is_empty() {
                return;
            }
            let center = cap.center();
            let gap = (f32::from(cap.size.width) / 3.).clamp(2.4, 4.);
            for (i, height) in [6., 13., 9.].into_iter().enumerate() {
                let h = height + speed * [4., -4., 2.5][i];
                let width = (gap * 0.51).clamp(1.35, 2.);
                let origin = center + point(px((i as f32 - 1.) * gap - width * 0.5), px(-h * 0.5));
                let bar = Bounds::new(origin, size(px(width), px(h)));
                let alpha = if style == Style::Navigation {
                    1. - 0.91 * speed
                } else {
                    1.
                };
                window.paint_quad(
                    fill(bar, rgb(p.accent).opacity(alpha)).corner_radii(px(width * 0.5)),
                );
            }
        })
    }
}

#[derive(Clone, Copy)]
struct Target {
    layout: u64,
    index: usize,
    scale: f32,
    track: Size<Pixels>,
    slot: Bounds<Pixels>,
    vertical: bool,
}

impl Target {
    fn edges(self) -> (f32, f32) {
        if self.vertical {
            (self.slot.top().into(), self.slot.bottom().into())
        } else {
            (self.slot.left().into(), self.slot.right().into())
        }
    }

    fn reflowed(self, next: Self) -> bool {
        let changed = |a: Pixels, b: Pixels| f32::from(a - b).abs() > 0.25;
        self.layout != next.layout
            || self.scale != next.scale
            || changed(self.track.width, next.track.width)
            || changed(self.track.height, next.track.height)
            || (self.vertical && changed(self.slot.left(), next.slot.left()))
            || (!self.vertical && changed(self.slot.top(), next.slot.top()))
            || (self.index == next.index
                && (changed(self.slot.left(), next.slot.left())
                    || changed(self.slot.top(), next.slot.top())
                    || changed(self.slot.size.width, next.slot.size.width)
                    || changed(self.slot.size.height, next.slot.size.height)))
    }
}

struct Slide {
    target: Target,
    start: SpringState,
    end: SpringState,
    last: Option<Instant>,
}

impl Slide {
    fn at(target: Target) -> Self {
        let edge = |x| SpringState {
            position: x,
            velocity: 0.,
        };
        let (start, end) = target.edges();
        Self {
            target,
            start: edge(start),
            end: edge(end),
            last: None,
        }
    }

    fn bounds(&self, track: Bounds<Pixels>) -> Bounds<Pixels> {
        let mut slot = self.target.slot;
        let start = px(self.start.position);
        let span = px((self.end.position - self.start.position).max(0.));
        if self.target.vertical {
            slot.origin.y = start;
            slot.size.height = span;
        } else {
            slot.origin.x = start;
            slot.size.width = span;
        }
        Bounds::new(track.origin + slot.origin, slot.size).intersect(&track)
    }

    fn advance(&mut self, target: Target, now: Instant, snap: bool) {
        if snap
            || self.target.reflowed(target)
            || (self.last.is_none() && self.target.index == target.index)
        {
            *self = Self::at(target);
            return;
        }
        let dt = self.last.map_or(1. / 120., |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let spring = SpringConfig::new(900., 60., 1.);
        let (start, end) = target.edges();
        self.target = target;
        self.start = spring.step(self.start, start, dt);
        self.end = spring.step(self.end, end, dt);
        let eps = 0.18 / target.scale.max(1.);
        if spring.is_settled(self.start, start, eps) && spring.is_settled(self.end, end, eps) {
            *self = Self::at(target);
        } else {
            self.last = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn target(index: usize, x: f32, y: f32, vertical: bool) -> Target {
        Target {
            layout: 1,
            index,
            scale: 1.25,
            track: size(px(280.), px(120.)),
            vertical,
            slot: Bounds::new(point(px(x), px(y)), size(px(58.), px(32.))),
        }
    }

    #[test]
    fn switches_retarget_mid_flight_and_snap_on_reflow() {
        let first = target(0, 0., 0., false);
        let last = target(2, 200., 0., false);
        let mut s = Slide::at(first);
        let now = Instant::now();
        s.advance(last, now, false);
        let midway = s.start.position;
        assert!(midway > 0. && midway < 200.);
        s.advance(first, now, false);
        assert_eq!(midway, s.start.position);
        s.advance(first, now + Duration::from_secs(1), false);
        assert!(s.last.is_none());
        s.advance(target(3, 40., 40., false), now, false);
        assert!(s.last.is_none());
        assert_eq!(s.start.position, 40.);
        s.advance(last, now, true);
        assert_eq!(s.start.position, 200.);
    }

    #[test]
    fn navigation_keeps_cross_axis_and_uses_new_scroll_origin() {
        let a = target(1, 10., 0., true);
        let z = target(3, 10., 70., true);
        let mut s = Slide::at(a);
        s.advance(z, Instant::now(), false);
        let b = s.bounds(Bounds::new(point(px(20.), px(-30.)), a.track));
        assert_eq!(b.left(), px(30.));
        assert!(b.top() > px(-30.) && b.top() < px(40.));
    }
}

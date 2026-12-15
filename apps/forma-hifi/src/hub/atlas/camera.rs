//! Navigating a collection changes the viewport only. Record one stop per
//! gesture, even if the wheel reports a burst of separate input events.
use super::*;
use std::time::Instant;

#[derive(Default)]
pub(super) struct History {
    past: Vec<View>,
    future: Vec<View>,
    wheel: Option<Instant>,
    pad: Option<PadGesture>,
}

struct PadGesture {
    last: Instant,
    // Only a gesture that started on the full map can leave it. Momentum
    // from zooming out inside a district must stop at the map boundary.
    outward: Option<f32>,
}

impl History {
    fn wheel_home(&mut self, e: &ScrollEvent, full: bool, now: Instant) -> bool {
        use gpui::TouchPhase;
        if matches!(e.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.pad = None;
            return false;
        }
        match e.delta {
            ScrollDelta::Lines(d) => {
                self.pad = None;
                full && d.y < 0. && -d.y >= d.x.abs()
            }
            ScrollDelta::Pixels(d) => {
                // Windows emits Started/Ended. Also handle Moved-only streams.
                if e.touch_phase == TouchPhase::Started
                    || self
                        .pad
                        .as_ref()
                        .is_some_and(|p| now.duration_since(p.last).as_millis() > 180)
                {
                    self.pad = None;
                }
                let pad = self.pad.get_or_insert(PadGesture {
                    last: now,
                    outward: full.then_some(0.),
                });
                pad.last = now;
                let (x, y) = (f32::from(d.x), f32::from(d.y));
                if !full || y > 0. || x.abs() > y.abs() {
                    pad.outward = None;
                }
                if let Some(distance) = &mut pad.outward {
                    *distance -= y;
                    return *distance >= 48.;
                }
                false
            }
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct Flight {
    from: View,
    to: View,
    began: Instant,
    wheel: bool,
    seconds: f32,
}

impl Flight {
    fn new(from: View, to: View, wheel: bool) -> Self {
        let steps = (from.zoom / to.zoom).log2().abs();
        let seconds = if wheel {
            0.156
        } else {
            (0.24 + 0.054 * steps + 0.18 * Self::distance(from, to)).min(0.70)
        };
        Self {
            from,
            to,
            began: Instant::now(),
            wheel,
            seconds,
        }
    }
    fn distance(a: View, b: View) -> f32 {
        (a.center[0] - b.center[0]).hypot(a.center[1] - b.center[1]) * a.zoom.min(b.zoom)
    }
    pub(super) fn at_seconds(&self, elapsed: f32) -> View {
        self.sample(elapsed / self.seconds)
    }
    fn sample(&self, t: f32) -> View {
        if t >= 1. {
            return self.to;
        }
        if t <= 0. {
            return self.from;
        }
        let a = self.from;
        let b = self.to;
        // Wheel impulses start moving immediately. A new impulse may
        // interrupt a running one without resetting to a flat easing curve.
        let p = if self.wheel {
            1. - (1. - t).powi(3)
        } else {
            smooth_progress(t, 0., 1.)
        };
        let scale = a.zoom * (b.zoom / a.zoom).powf(p);
        let anchor = if (a.zoom - b.zoom).abs() > 0.0001 {
            ((1. / a.zoom - 1. / scale) / (1. / a.zoom - 1. / b.zoom)).clamp(0., 1.)
        } else {
            p
        };
        // Re-establish context on long trips between magnified areas.
        // Interpolating viewport width avoids flying past 100 screens of
        // unreadable terrain on the way to an equally magnified location.
        let far = if self.wheel {
            0.
        } else {
            smooth_progress(Self::distance(a, b), 0.32, 1.05)
        };
        let span = (a.center[0] - b.center[0]).hypot(a.center[1] - b.center[1]);
        let pan = anchor + (p - anchor) * far;
        let zoom = 1. / (1. / scale + far * span * 3.15 * p * (1. - p));
        View::new(
            std::array::from_fn(|i| a.center[i] + (b.center[i] - a.center[i]) * pan),
            zoom,
        )
    }
}

impl Atlas {
    pub(super) fn advance(&mut self, reduced: bool) {
        if let Some(f) = self.flight {
            let elapsed = if reduced {
                f.seconds
            } else {
                f.began.elapsed().as_secs_f32()
            };
            self.view = f.at_seconds(elapsed);
            if elapsed >= f.seconds {
                self.flight = None;
            }
        }
    }
    pub(super) fn remember(&mut self, view: View) {
        let h = &mut self.history;
        h.wheel = None;
        if h.past.last() != Some(&view) {
            if h.past.len() >= 32 {
                h.past.remove(0);
            }
            h.past.push(view);
        }
        h.future.clear();
    }
    fn start_flight(&mut self, to: View, wheel: bool) {
        self.drag = None;
        self.hover = None;
        self.pack = None;
        self.over = None;
        self.locating = None;
        self.flight = (self.view != to).then(|| Flight::new(self.view, to, wheel));
    }
    pub(super) fn fly(&mut self, to: View) {
        if self.view != to {
            self.remember(self.view);
        }
        self.start_flight(to, false);
    }
    pub(super) fn zoom(&mut self, by: f32) {
        let v = self.flight.map_or(self.view, |f| f.to);
        self.fly(View::new(v.center, v.zoom * by));
    }
    pub(super) fn wheel(&mut self, by: f32, at: Pt, dims: Pt, instant: bool) {
        if !by.is_finite() || (by - 1.).abs() < 1e-6 {
            return;
        }
        let now = Instant::now();
        let start = self
            .flight
            .filter(|f| f.wheel)
            .map_or(self.view.zoom, |f| f.to.zoom);
        // Repeated ticks at the lower limit must not perpetually restart
        // the last zoom animation and prevent it reaching the overview.
        if start <= 1. && by < 1. && self.flight.is_some_and(|f| f.wheel) {
            return;
        }
        let to = self.view.zoom_at(by * start / self.view.zoom, at, dims);
        if to == self.view && self.flight.is_none() {
            return;
        }
        if self
            .history
            .wheel
            .is_none_or(|t| now.duration_since(t).as_secs_f32() > 0.36)
        {
            self.remember(self.view);
        }
        self.history.wheel = Some(now);
        self.start_flight(to, true);
        self.advance(instant);
    }
    pub(super) fn enter_region(&mut self, k: usize) {
        if let Some(r) = self.sheet.as_ref().and_then(|s| s.world.regions.get(k)) {
            let target = View::new(r.center, (0.415 / r.axes[1]).clamp(2.10, 4.));
            self.choice.clear();
            self.fly(target);
        }
    }
    pub(super) fn can_travel(&self, forward: bool) -> bool {
        if forward {
            !self.history.future.is_empty()
        } else {
            !self.history.past.is_empty()
        }
    }
    pub(in crate::hub) fn travel(&mut self, forward: bool) {
        let h = &mut self.history;
        let (source, destination) = if forward {
            (&mut h.future, &mut h.past)
        } else {
            (&mut h.past, &mut h.future)
        };
        let Some(target) = source.pop() else {
            return;
        };
        destination.push(self.flight.map_or(self.view, |f| f.to));
        h.wheel = None;
        self.start_flight(target, false);
    }
}

impl AppState {
    pub(super) fn atlas_wheel(
        &mut self,
        e: &ScrollEvent,
        dims: Option<Pt>,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if !self.atlas.open
            || self.atlas.drag.is_some()
            || self.atlas.naming.is_some()
            || self.editor.visible()
            || self.immersive.sheet_open
            || self.search_open
            || self.login_open
            || self.online_open
            || self.overlay.read(cx).is_visible()
        {
            return;
        }
        let now = Instant::now();
        let full = self.atlas.view.zoom == 1.
            && self.atlas.flight.is_none()
            && !self.atlas.catalog
            && !self.atlas.select_box;
        if self.atlas.history.wheel_home(e, full, now) {
            self.close_atlas(cx);
            self.album_wheel_close = Some(now);
            self.page_origin_camera = Some(PageOriginCamera::Overview);
            self.unfocus(cx);
            return;
        }
        let Some(dims) = dims else { return };
        let dy = match e.delta {
            ScrollDelta::Lines(d) if d.y.abs() >= d.x.abs() => d.y,
            ScrollDelta::Pixels(d) if d.y.abs() >= d.x.abs() => f32::from(d.y) / 30.,
            _ => return,
        };
        let at = self.atlas.point(e.position);
        self.atlas.wheel(
            (dy.clamp(-8., 8.) * 0.16).exp(),
            at,
            dims,
            matches!(e.delta, ScrollDelta::Pixels(_)) || self.reduced,
        );
        cx.notify();
    }

    pub(super) fn atlas_nav(&self, forward: bool, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let enabled = self.atlas.can_travel(forward);
        let id = if forward {
            "atlas:next-view"
        } else {
            "atlas:last-view"
        };
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(if forward {
                "前进到下一个视野 Alt+Right"
            } else {
                "回到上一个视野 Alt+Left"
            })
            .size(px(26.))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .opacity(if enabled { 1. } else { 0.29 })
            .when(enabled, |d| {
                d.tab_index(0)
                    .cursor_pointer()
                    .hover(move |b| b.bg(rgba(p.elevation().well_hover)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        s.atlas.travel(forward);
                        cx.notify();
                    }))
            })
            .child(
                Icon::builtin(
                    if forward {
                        IconKind::ChevronRight
                    } else {
                        IconKind::ChevronLeft
                    },
                    14.,
                    p.text,
                )
                .into_element(),
            )
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackpad_needs_a_new_deliberate_gesture_at_overview() {
        use gpui::{TouchPhase, point};
        let now = Instant::now();
        let mut h = History::default();
        let movement = |y, touch_phase| ScrollEvent {
            delta: ScrollDelta::Pixels(point(px(0.), px(y))),
            touch_phase,
            ..Default::default()
        };
        let moved = TouchPhase::Moved;
        assert!(!h.wheel_home(&movement(-120., TouchPhase::Started), false, now));
        assert!(!h.wheel_home(&movement(-75., moved), true, now));
        assert!(!h.wheel_home(&movement(-20., TouchPhase::Started), true, now));
        assert!(h.wheel_home(&movement(-30., moved), true, now));
        assert!(!h.wheel_home(&movement(0., TouchPhase::Cancelled), true, now));
        assert!(!h.wheel_home(&movement(-22., moved), true, now));
        let later = now + std::time::Duration::from_millis(250);
        assert!(!h.wheel_home(&movement(-27., moved), true, later));
    }

    #[test]
    fn fast_wheel_reaches_overview_without_restarting_the_animation() {
        let mut atlas = Atlas {
            view: View::new([0.5; 2], 1.4),
            ..Default::default()
        };
        atlas.wheel(0.5, [250., 100.], [500., 200.], false);
        let flight = atlas.flight.unwrap();
        atlas.view = flight.sample(0.5);
        atlas.wheel(0.5, [250., 100.], [500., 200.], false);
        assert_eq!(atlas.flight.unwrap().from, flight.from);
        atlas.advance(true);
        assert_eq!(atlas.view, View::default());
    }

    #[test]
    fn zoom_preserves_anchor_in_flight_and_coalesces_wheel_steps() {
        let dims = [920., 384.];
        let at = [250., 183.];
        let mut a = Atlas::default();
        let p = a.view.coord(at, dims);
        a.wheel(1.6, at, dims, false);
        let f = a.flight.unwrap();
        for step in 0..=16 {
            let loc = f.sample(step as f32 / 16.).pixel(p, dims);
            assert!((loc[0] - at[0]).abs() < 0.01 && (loc[1] - at[1]).abs() < 0.01);
        }
        a.wheel(1.5, at, dims, true);
        assert!((a.view.zoom - 2.4).abs() < 0.001);
        assert_eq!(a.history.past.len(), 1);
        let end = a.view;
        a.travel(false);
        a.advance(true);
        assert_eq!(a.view, View::default());
        a.travel(true);
        a.advance(true);
        assert_eq!(a.view, end);
        a.travel(false);
        a.advance(true);
        a.zoom(1.5);
        assert!(!a.can_travel(true));
    }
    #[test]
    fn long_jumps_reveal_context_and_can_be_interrupted() {
        let mut a = Atlas {
            view: View::new([0.1, 0.4], 90.),
            ..Default::default()
        };
        a.fly(View::new([0.9, 0.3], 110.));
        let f = a.flight.unwrap();
        a.view = f.sample(0.5);
        assert!(a.view.zoom < 2.);
        let new = View::new([0.3, 0.5], 5.);
        a.fly(new);
        assert_eq!(a.flight.unwrap().sample(0.), a.view);
        a.advance(true);
        assert_eq!(a.view, new);
        assert!(a.flight.is_none());
    }
}

use super::Drag;
use crate::relief::Cap;
use forma_motion::{MotionPreset, MotionValue};
use forma_theme::ControlPalette;
use gpui::{
    Bounds, CachedPath, LineCap, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, Window,
    point, px, rgb, size,
};
use std::{cell::Cell, rc::Rc, time::Instant};

pub(super) struct Dial {
    pub gesture: Rc<Cell<Option<Drag>>>,
    turn: MotionValue,
    hover: MotionValue,
    hold: MotionValue,
    last: Option<Instant>,
    bounds: Option<Bounds<Pixels>>,
    marks: [CachedPath; 2],
}

impl Dial {
    pub fn new(position: f32) -> Self {
        let spring = |x| MotionValue::new(x, MotionPreset::Snappy).with_bounded_spring();
        Self {
            gesture: Rc::default(),
            turn: spring(position),
            hover: spring(0.),
            hold: spring(0.),
            last: None,
            bounds: None,
            marks: Default::default(),
        }
    }

    pub fn update(
        &mut self,
        position: f32,
        hover: bool,
        held: bool,
        reduced: bool,
        w: &mut Window,
    ) {
        let now = Instant::now();
        let dt = self.last.map_or(1. / 120., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        // Manual adjustment has no lag. Discrete steps and reset settle into
        // position without overshoot or travelling across the bottom gap.
        self.turn.set_reduced(reduced || held);
        self.hover.set_reduced(reduced);
        self.hold.set_reduced(reduced);
        self.turn.retarget(position);
        self.hover.retarget(if hover || held { 1. } else { 0. });
        self.hold.retarget(if held { 1. } else { 0. });
        let moving = self.turn.step(dt) | self.hover.step(dt) | self.hold.step(dt);
        self.last = moving.then_some(now);
        if moving {
            w.request_animation_frame();
        }
    }

    pub fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        p: ControlPalette,
        disabled: bool,
        w: &mut Window,
    ) {
        if bounds.is_empty() {
            return;
        }
        let center = bounds.center();
        let d = f32::from(bounds.size.width.min(bounds.size.height));
        let alpha = if disabled { 0.46 } else { 1. };
        let s = (d / 88.).clamp(0.77, 1.5);
        if self.bounds != Some(bounds) {
            self.bounds = Some(bounds);
            self.marks = Default::default();
        }
        // One retained path per line weight. The graduations belong to the
        // panel and never rotate with the shaft.
        let divisions = if d < 68. { 12 } else { 20 };
        for (i, major) in [false, true].into_iter().enumerate() {
            let color = rgb(p.text).opacity(alpha * if major { 0.68 } else { 0.33 });
            w.paint_cached_path(&mut self.marks[i], color, || {
                let mut ticks = stroke(s * if major { 1.45 } else { 1.05 });
                for n in 0..=divisions {
                    if (n % (divisions / 4) == 0) != major {
                        continue;
                    }
                    let direction = radial(n as f32 / divisions as f32);
                    ticks.move_to(center + direction * (d * if major { 0.413 } else { 0.443 }));
                    ticks.line_to(center + direction * (d * 0.476));
                }
                ticks.build().ok()
            });
        }

        // A short ceramic cylinder. Its shoulder and contact shadow are
        // illuminated in panel space, independently of the current setting.
        let r = 0.354 * d;
        let mut cap = Cap::neutral(p);
        cap.opacity = alpha;
        cap.hover = self.hover.value();
        cap.pressure = self.hold.value() * 0.22;
        cap.paint(
            Bounds {
                origin: center - point(px(r), px(r)),
                size: size(px(2. * r), px(2. * r)),
            },
            r,
            w,
        );

        // A single milled slot. The upper-left cut is dark and the opposite
        // lip catches the source. Only the centreline follows the angle.
        let axis = radial(self.turn.value());
        let a = center + axis * (r * 0.43);
        let b = center + axis * (r * 0.81);
        let mut slot = |x, y, width, color| {
            let offset = point(px(x * s), px(y * s));
            let mut path = stroke(width * s);
            path.move_to(a + offset);
            path.line_to(b + offset);
            if let Ok(path) = path.build() {
                w.paint_path(path, color);
            }
        };
        let dark = p.is_dark();
        slot(
            0.35,
            0.59,
            2.85,
            rgb(0xffffff).opacity(alpha * if dark { 0.29 } else { 0.9 }),
        );
        slot(
            -0.23,
            -0.41,
            2.82,
            rgb(0x180f09).opacity(alpha * if dark { 0.83 } else { 0.48 }),
        );
        let ink = rgb(if dark { 0xf5eede } else { 0x403831 });
        slot(0., 0., 2.3, ink.opacity(alpha));
    }
}

pub(super) fn radial(fraction: f32) -> Point<Pixels> {
    let angle = (fraction.clamp(0., 1.) - 0.5) * 270f32.to_radians();
    point(px(angle.sin()), px(-angle.cos()))
}

fn stroke(line_width: f32) -> PathBuilder {
    PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_cap: LineCap::Round,
        line_width,
        ..Default::default()
    }))
}

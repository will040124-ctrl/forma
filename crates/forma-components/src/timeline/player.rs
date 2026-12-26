//! Playback position and cursor use the same measured axis. The thumb retracts
//! with the dock, leaving just the elapsed and remaining portions of the line.
use super::ScrubInspector;
use crate::slider::PLAYER_GRIP as GRIP;
use forma_theme::ControlPalette;
use gpui::{Bounds, Pixels, Point, Window, fill, point, px, rgb, size};

pub(super) const INSET: f32 = 7.0;
const CLEARANCE: f32 = GRIP.0 * 0.5 + 2.5;

pub(super) fn axis(bounds: Bounds<Pixels>) -> (Point<Pixels>, f32) {
    let width = (f32::from(bounds.size.width) - 2. * INSET).max(0.);
    (point(bounds.left() + px(INSET), bounds.center().y), width)
}

pub(super) fn folded(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    ratio: Option<f32>,
    palette: ControlPalette,
) {
    let (start, width) = axis(bounds);
    if width <= 0. {
        return;
    }
    let line = |length| Bounds::new(start - point(px(0.), px(1.)), size(px(length), px(2.)));
    window.with_unsnapped_paint(|w| {
        w.paint_quad(fill(line(width), rgb(palette.text).opacity(0.30)).corner_radii(px(1.)));
        if let Some(ratio) = ratio.filter(|&r| r > 0.) {
            let length = width * ratio;
            w.paint_quad(
                fill(line(length), rgb(palette.accent)).corner_radii(px(1_f32.min(length * 0.5))),
            );
        }
    });
}

/// Etched inspection cursor. Keep it off the porcelain and off the time labels.
fn index(at: f32, progress: f32, width: f32) -> Option<f32> {
    let x = at.clamp(0., width);
    (x.is_finite() && (x - progress).abs() >= CLEARANCE).then_some(x)
}

pub(super) struct PlaybackRail<'a> {
    pub start: Point<Pixels>,
    pub width: f32,
    pub progress: f32,
    pub origin: f32,
    pub active: bool,
    pub inspector: Option<&'a ScrubInspector>,
    pub waveform: Option<&'a [f32]>,
}

impl PlaybackRail<'_> {
    pub fn paint(&self, window: &mut Window, palette: ControlPalette, hover: f32, press: f32) {
        let at = |x| self.start + point(px(x), px(0.));
        let shape = |x, w, h| Bounds::centered_at(at(x), size(px(w), px(h)));
        window.with_unsnapped_paint(|w| {
            // Reveal actual levels from the file only during a drag. Leave a
            // quiet span around the playhead so peaks never pierce its bevel.
            if press > 0.01
                && let Some(samples) = self.waveform.filter(|s| !s.is_empty())
            {
                let count = ((self.width / 3.15) as usize).clamp(1, samples.len());
                let pitch = self.width / count as f32;
                for i in 0..count {
                    let x = (i as f32 + 0.5) * pitch;
                    let exposure = ((x - self.progress).abs() - CLEARANCE + 1.) / 4.;
                    if exposure <= 0. {
                        continue;
                    }
                    let bins = &samples[i * samples.len() / count..(i + 1) * samples.len() / count];
                    let level = bins.iter().copied().fold(0_f32, f32::max).clamp(0., 1.);
                    if level < 0.02 {
                        continue;
                    }
                    let ink = if x <= self.progress {
                        rgb(palette.accent).opacity(0.82)
                    } else {
                        rgb(palette.text_muted).opacity(0.58)
                    };
                    let h = 3.6 + 15. * level * press * exposure.min(1.);
                    let stroke = (0.54 * pitch).min(2.);
                    w.paint_quad(
                        fill(shape(x, stroke, h), ink.opacity(press))
                            .corner_radii(px(0.5 * stroke)),
                    );
                }
            }

            let guide = if self.active {
                Some((self.origin, press))
            } else {
                self.inspector
                    .and_then(ScrubInspector::point)
                    .map(|point| (point.anchor_x - f32::from(self.start.x), hover))
            };
            if let Some((probe, strength)) = guide
                && let Some(x) = index(probe, self.progress, self.width)
                && strength > 0.01
            {
                let tick = shape(x, 1.35, 10.);
                let lip = Bounds::new(tick.origin + point(px(0.62), px(0.5)), tick.size);
                let reflection = if palette.is_dark() { 0.19 } else { 0.88 };
                w.paint_quad(
                    fill(lip, rgb(0xfffcf7).opacity(reflection * strength)).corner_radii(px(0.67)),
                );
                w.paint_quad(
                    fill(tick, rgb(palette.text).opacity(0.72 * strength)).corner_radii(px(0.67)),
                );
            }
        });
        crate::slider::paint_ceramic_thumb(
            window,
            shape(self.progress, GRIP.0, GRIP.1),
            palette,
            hover,
            press,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_endpoints_leave_room_for_the_bevel_at_every_player_width() {
        for w in [16., 185., 356., 1008., 1550.5] {
            let b = Bounds::new(point(px(52.5), px(10.)), size(px(w), px(30.)));
            let (at, travel) = axis(b);
            assert!(at.x - px(GRIP.0 / 2.) > b.left());
            assert!(at.x + px(travel + GRIP.0 / 2.) < b.right());
            assert_eq!(at.y, b.center().y);
        }
        assert_eq!(
            axis(Bounds::new(point(px(0.), px(0.)), size(px(5.), px(16.)))).1,
            0.
        );
    }

    #[test]
    fn cursor_never_looks_like_a_second_thumb() {
        assert_eq!(index(20., 15., 99.), None);
        assert_eq!(index(f32::NAN, 33., 99.), None);
        assert_eq!(index(-1., 15., 99.), Some(0.));
        assert_eq!(index(125., 15., 99.), Some(99.));
    }
}

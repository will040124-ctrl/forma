//! Film lettering is clipped in card coordinates after the pose transform.
//! The same foreground geometry clips the player's seek targets.
use super::super::{
    director::Frame,
    letter_motion::{Lilt, Pose},
    reels::Take,
};
use super::*;
use crate::lyric_backdrop::pigment::mix;

impl Canvas<'_> {
    pub(super) fn scene_letter(
        &mut self,
        g: &Letter,
        pose: &Pose,
        font: f32,
        frame: Frame,
        take: Take,
        alpha: f32,
        clip: ContentMask<Pixels>,
        _ready: bool,
    ) {
        let style = self.display.style;
        let [w, h] = [self.w, self.h];
        let [x, y] = pose.center;
        let em = font * pose.scale[1];
        let back = if style == LyricStyle::Coast {
            0x102249
        } else {
            0x281207
        };
        let roman = style == LyricStyle::Roma;
        let note = Lilt::at(g.start, g.end, self.clock);
        let gleam = if self.display.word_reveal {
            self.display.visual.amplitude(self.display.reduced) * note.power
        } else {
            0.
        };
        // Sunlight travels over the individual shaped glyph. The moving
        // slit is intersected with the occlusion mask; a carriage door or
        // column must hide the gold, exactly as it hides the type below.
        let illuminate = |this: &mut Self, mask: ContentMask<Pixels>, dark: bool| {
            if gleam < 0.015 || em < 11. {
                return;
            }
            let width = g.width * pose.scale[0];
            let travel = (note.u - 0.5) * width * 1.08;
            let warm = if roman {
                if dark { 0x99360e } else { 0xffc35b }
            } else if dark {
                0x135d78
            } else {
                0xffdfa5
            };
            let radius = (0.23 * em).max(3.);
            for (spread, ink, opacity) in [
                (2.24, warm, 0.67),
                (0.58, if dark { 0x54241c } else { 0xfff8df }, 0.94),
            ] {
                let r = radius * spread;
                let slit = Bounds::new(
                    this.p(x + travel - r, y - em),
                    size(px(2. * r), px(2. * em)),
                );
                if !mask.bounds.intersects(&slit) {
                    continue;
                }
                let bounds = mask.bounds.intersect(&slit);
                this.impression(
                    g,
                    font,
                    [x, y],
                    pose.angle,
                    pose.scale,
                    rgb(ink).into(),
                    alpha * gleam * opacity,
                    Some(ContentMask { bounds }),
                );
            }
        };
        let paint = |this: &mut Self, mask: ContentMask<Pixels>, dark: bool, whole: bool| {
            let print = |this: &mut Self, dx: f32, dy: f32, ink: u32, opacity: f32| {
                this.impression(
                    g,
                    font,
                    [x + dx, y + dy],
                    pose.angle,
                    pose.scale,
                    rgb(ink).into(),
                    alpha * opacity,
                    Some(mask),
                );
            };
            if !roman {
                let depth = (em * 0.019).clamp(0.65, 2.);
                print(this, 0., depth, if dark { 0xffe7ca } else { back }, 0.55);
                print(this, 0., 0., if dark { 0x162a48 } else { 0xfffdf3 }, 1.);
                illuminate(this, mask, dark);
                return;
            }
            let face = if dark { 0x391a10 } else { 0xffedc7 };
            let light = if dark { 0x762c10 } else { 0xffcc82 };
            if whole {
                this.inlay(
                    g.art.mark,
                    [x, y],
                    em,
                    pose.angle,
                    dark,
                    alpha,
                    pose.opacity,
                    frame,
                );
            }
            let incidence = if take.long_form && !this.display.reduced {
                let dx = (x - take.glint[0] * w) / em.max(1.);
                let dy = (y - take.glint[1] * h) / em.max(1.);
                (1. - (dx * dx + dy * dy) * 0.46).clamp(0., 1.)
            } else {
                0.
            };
            let raised = (em * (0.013 + 0.005 * incidence)).clamp(0.5, 1.85);
            let cast = if take.long_form {
                0.91 - 1.62 * take.song_phase
            } else {
                0.53
            };
            print(
                this,
                raised * cast,
                raised,
                if dark { 0xffd99b } else { back },
                0.60,
            );
            print(
                this,
                -raised * 0.34,
                -raised * 0.47,
                light,
                0.32 + incidence * 0.21,
            );
            let bronze = mix(
                face,
                light,
                ((-pose.age * 4.3).exp() * 0.85).max(incidence * 0.58),
            );
            print(this, 0., 0., bronze, 1.);
            illuminate(this, mask, dark);
        };
        #[cfg(feature = "cinema-preview")]
        if _ready && take.scene.is_some() {
            // Pad the ink bounds for side bearings, strokes and the cast shadow.
            let dx = (g.width * pose.scale[0] * 0.5).max(em * 0.24) + em * 0.14;
            let dy = em * 0.73;
            let left = (x - dx).max(0.);
            let top = (y - dy).max(frame.top);
            let area = Rect {
                x: left,
                y: top,
                w: (x + dx).min(w) - left,
                h: (y + dy).min(frame.bottom) - top,
            };
            if area.w <= 0. || area.h <= 0. {
                return;
            }
            super::super::reels::veil::visit(style, take, w, h, area, |r, dark| {
                let whole = r.w >= area.w - 0.01 && r.h >= area.h - 0.01;
                let mask = if whole {
                    clip
                } else {
                    ContentMask {
                        bounds: Bounds::new(self.p(r.x, r.y), size(px(r.w), px(r.h))),
                    }
                };
                paint(self, mask, dark, whole);
            });
            return;
        }
        let dark = if roman {
            take.sunlit()
        } else {
            take.inscription_light == Some(true)
        };
        paint(self, clip, dark, true);
    }
}

//! The film pass and its movable type share the same camera and clip.
use super::super::{
    director::Frame,
    reels::{Pigments, Take},
};
use super::*;
use crate::lyric_backdrop::pigment::mix;

fn colour(c: u32) -> Hsla {
    rgb(c).into()
}

impl Canvas<'_> {
    pub(super) fn film(&mut self, pieces: &[Piece], frame: Frame, take: Take) {
        let style = self.display.style;
        let inks = Pigments::from_cover(self.display.album);
        let ground = take.backdrop(style, inks);
        let bounds = Bounds::new(self.origin, size(px(self.w), px(self.h)));
        #[cfg(windows)]
        let ready = super::super::reels::native::paint(
            self.window,
            bounds,
            self.display,
            take,
            frame.shot.seed,
            inks,
        );
        #[cfg(not(windows))]
        let ready = false;
        if !ready {
            self.window.paint_quad(
                gpui::fill(bounds, rgb(ground)).corner_radii(px(self.display.corner_radius)),
            );
        }
        let vocal = frame.shot.vocal;
        if vocal <= 0.002 {
            return;
        }
        let clip = ContentMask {
            bounds: Bounds::new(
                self.p(0., frame.top),
                size(px(self.w), px(frame.bottom - frame.top)),
            ),
        };
        let moving = !self.display.reduced && self.display.word_reveal;
        let normal = inks.legible(ground);
        let inverse = if normal == inks.ink || normal == 0 {
            inks.paper
        } else {
            inks.ink
        };
        let contrast = |c| crate::visual::wcag_contrast_ratio(c, ground);
        let bold = if contrast(inks.spot) > 4.28 {
            inks.spot
        } else if contrast(inks.field) > 4.28 {
            inks.field
        } else {
            normal
        };
        let mut n = 0usize;
        for piece in pieces {
            let [x, y] = piece.place.area.center();
            let em = piece.place.font * frame.zoom;
            let tilt = piece.place.angle;
            let (sin, cos) = tilt.sin_cos();
            for g in piece.letters() {
                let which = n;
                n += 1;
                let a = if moving { g.enter(self.clock) } else { 1. };
                if a < 0.002 {
                    continue;
                }
                let alpha = vocal * a;
                let age = if moving {
                    (self.clock - g.start).max(0.) as f32
                } else {
                    8.
                };
                let delay = 1. - a;
                let [mut x, mut y] = frame.point(x + g.x * cos, y + g.x * sin);
                let font = piece.place.font;
                let z = frame.zoom;
                match style {
                    LyricStyle::Roma => {
                        let dark = matches!(take.kind, 1 | 3 | 5);
                        let face = if dark { 0x391a10 } else { 0xffedc7 };
                        let back = if dark { 0xffd99b } else { 0x281207 };
                        let light = if dark { 0x762c10 } else { 0xffcc82 };
                        y += em * 0.086 * delay;
                        x -= em * 0.044 * delay;
                        let raised = em * 0.022;
                        self.impression(
                            g,
                            font,
                            [x + raised * 0.53, y + raised],
                            0.,
                            [z; 2],
                            colour(back),
                            alpha * 0.79,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            font,
                            [x - raised * 0.34, y - raised * 0.47],
                            0.,
                            [z; 2],
                            colour(light),
                            alpha * 0.53,
                            Some(clip),
                        );
                        let bronze = mix(face, light, (-age * 4.3).exp() * 0.85);
                        self.impression(
                            g,
                            font,
                            [x, y],
                            0.,
                            [z; 2],
                            colour(bronze),
                            alpha,
                            Some(clip),
                        );
                    }
                    LyricStyle::Album => {
                        let sign = if which % 2 == 0 { -1. } else { 1. };
                        let bounce = (age * 20.).sin() * (-age * 8.).exp();
                        let k = z * (1. + 0.114 * bounce + 0.36 * delay);
                        let angle = tilt + sign * 0.20 * delay;
                        x += sign * em * delay * 0.29;
                        y += em * delay * 0.22;
                        let register = em * (0.023 + 0.105 * delay + 0.036 * bounce);
                        let key = if take.kind == 3 {
                            normal
                        } else if piece.hero && which > 0 {
                            bold
                        } else {
                            normal
                        };
                        let shadow = if key == inks.spot {
                            inks.field
                        } else {
                            inks.spot
                        };
                        self.impression(
                            g,
                            font,
                            [x - register, y + register * 0.3],
                            angle,
                            [k; 2],
                            colour(shadow),
                            alpha * 0.93,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            font,
                            [x + register * 0.52, y + register * 0.65],
                            angle,
                            [k; 2],
                            colour(inverse),
                            alpha * 0.73,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            font,
                            [x, y],
                            angle,
                            [k; 2],
                            colour(key),
                            alpha,
                            Some(clip),
                        );
                    }
                    LyricStyle::Mad => {
                        let side = if which % 2 == 1 { -1. } else { 1. };
                        let accent = if contrast(inks.field) > 3.2 {
                            inks.field
                        } else {
                            inks.spot
                        };
                        let elastic = (-age * 13.).exp() * (age * 27.).sin();
                        let hit = (-age * 12.).exp();
                        let quiet = take.kind == 4;
                        let intensity = if quiet { 0.13 } else { 1. };
                        let stretch = (delay + elastic * 0.29) * intensity;
                        let pivot = tilt + side * 0.27 * stretch;
                        let k = [z * (1. - 0.44 * stretch), z * (1. + 0.85 * stretch)];
                        x += side * em * 0.73 * stretch;
                        y -= em * 0.126 * stretch;
                        let key = if quiet || take.kind == 3 || take.kind == 2 {
                            normal
                        } else if piece.hero && take.kind == 1 {
                            bold
                        } else {
                            normal
                        };
                        // The accent is a second, offset printing, not an unreadable
                        // low-contrast foreground over a similarly coloured sleeve.
                        let offset = em * (0.032 + 0.135 * hit) * intensity;
                        self.impression(
                            g,
                            font,
                            [x - offset * 1.55, y + offset * 0.86],
                            pivot,
                            k,
                            colour(accent),
                            alpha * 0.91,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            font,
                            [x - offset * 0.61, y + offset * 0.45],
                            pivot,
                            k,
                            colour(inverse),
                            alpha * 0.94,
                            Some(clip),
                        );
                        if !quiet && age < 0.31 {
                            // Registration slip. Only the centre strip changes lane.
                            let shift = side * em * 0.41 * (1. - age / 0.31).powi(2);
                            let lo = frame.top.max(y - em * 0.113).min(frame.bottom);
                            let hi = frame.bottom.min(y + em * 0.058).max(frame.top);
                            for (top, bottom, dx) in
                                [(frame.top, lo, 0.), (lo, hi, shift), (hi, frame.bottom, 0.)]
                            {
                                if bottom - top <= 0. {
                                    continue;
                                }
                                let mask = ContentMask {
                                    bounds: Bounds::new(
                                        self.p(0., top),
                                        size(px(self.w), px(bottom - top)),
                                    ),
                                };
                                self.impression(
                                    g,
                                    font,
                                    [x + dx, y],
                                    pivot,
                                    k,
                                    colour(key),
                                    alpha,
                                    Some(mask),
                                );
                            }
                        } else {
                            self.impression(
                                g,
                                font,
                                [x, y],
                                pivot,
                                k,
                                colour(key),
                                alpha,
                                Some(clip),
                            );
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

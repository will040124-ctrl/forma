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
    // The inlay grows from its own syllable. Keep ornament and counterforms
    // inside the same safe area, even on a very narrow player card.
    fn inlay(
        &mut self,
        mark: timing::Engraving,
        mid: [f32; 2],
        em: f32,
        angle: f32,
        dark: bool,
        alpha: f32,
        enter: f32,
        frame: Frame,
    ) {
        use timing::Engraving::*;
        if mark == Plain || em < 16. {
            return;
        }
        let [x, y] = mid;
        let r = (em * (0.43 + 0.113 * enter))
            .min(y - frame.top)
            .min(frame.bottom - y)
            .min(x)
            .min(self.w - x);
        if r < em * 0.37 {
            return;
        }
        let gold = colour(if dark { 0x873120 } else { 0xffce82 });
        let edge = (em * 0.009).clamp(0.7, 1.9);
        match mark {
            Sun | Arc => {
                let full = mark == Sun;
                if full {
                    let clay = colour(if dark { 0xf8b357 } else { 0xa6401f });
                    self.disc(mid, r * 0.913, clay, alpha * 0.58);
                }
                let mut arc = PathBuilder::stroke(px(edge));
                let span = if full { 0.917 } else { 0.323 };
                for i in 0..=38 {
                    let theta = angle + TAU * (0.47 + span * enter * i as f32 / 38.);
                    let (s, c) = theta.sin_cos();
                    let pt = self.p(x + c * r, y + s * r);
                    if i == 0 {
                        arc.move_to(pt)
                    } else {
                        arc.line_to(pt)
                    }
                }
                self.path(arc, gold, alpha * 0.82);
                if full {
                    self.disc([x + r * 0.91, y - r * 0.4], edge * 1.66, gold, alpha);
                }
            }
            Chisel => {
                // A sliver of vermilion, parallel to the diagonal shadow of the stair.
                let (s, c) = angle.sin_cos();
                let at = |u: f32, v: f32| [x + r * (u * c - v * s), y + r * (u * s + v * c)];
                let mut wedge = PathBuilder::fill();
                let a = at(-0.93, 0.84);
                wedge.move_to(self.p(a[0], a[1]));
                for [u, v] in [
                    [-0.92 + 0.69 * enter, -0.96],
                    [-0.67 + 0.69 * enter, -0.96],
                    [-0.74, 0.84],
                ] {
                    let q = at(u, v);
                    wedge.line_to(self.p(q[0], q[1]));
                }
                wedge.close();
                self.path(wedge, colour(0xc83717), alpha * 0.74);
                self.rule(at(-0.99, 0.72), at(-0.35, -0.94), edge, gold, alpha * 0.93);
            }
            Plain => {}
        }
    }

    pub(super) fn film(&mut self, pieces: &[Piece], frame: Frame, mut take: Take) {
        let style = self.display.style;
        take.syllable =
            letter_motion::light_source(pieces, frame, self.display, self.clock, self.w, self.h);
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
        #[cfg(feature = "mad-studies")]
        if take.study.is_some() && take.shutter > 0. && take.destination == 1 {
            // Take the actual last sung silhouette through the camera, using
            // the retained text atlas; no per-frame font rasterisation.
            let close = take.shutter;
            if let Some((p, g)) = pieces
                .iter()
                .flat_map(|p| p.letters().iter().map(move |g| (p, g)))
                .filter(|(_, g)| g.start <= self.clock)
                .next_back()
            {
                let pose = letter_motion::Pose::at(p, g, frame, self.display, self.clock);
                let em = p.place.font * g.art.scale;
                let target = self.h / em.max(1.);
                let f = (close * 1.9).min(1.);
                let center = [
                    pose.center[0] * (1. - f) + self.w * 0.50 * f,
                    pose.center[1] * (1. - f) + self.h * 0.468 * f,
                ];
                let scale = pose.scale[1] + target * close * close * (1. + close * 6.2);
                let opacity = (close * 4.).min(1.) * (1. - close.powi(8));
                let dye = if matches!(take.study, Some(0..=5)) {
                    inks.field
                } else {
                    inks.spot
                };
                self.impression(
                    g,
                    em,
                    center,
                    pose.angle * (1. - f),
                    [scale; 2],
                    colour(dye),
                    opacity,
                    None,
                );
            }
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
            for g in piece.letters() {
                let which = n;
                n += 1;
                let pose = letter_motion::Pose::at(piece, g, frame, self.display, self.clock);
                let a = pose.opacity;
                if a < 0.002 {
                    continue;
                }
                let alpha = vocal * a;
                let age = pose.age;
                let delay = 1. - a;
                let [x, y] = pose.center;
                let tilt = pose.angle;
                let font = piece.place.font * g.art.scale;
                let z = frame.zoom;
                let em = font * z;
                let stamp = self.accent_plate(g, &pose, font, frame, take, inks, alpha);
                match style {
                    LyricStyle::Roma => {
                        let dark = take.sunlit();
                        let face = if dark { 0x391a10 } else { 0xffedc7 };
                        let back = if dark { 0xffd99b } else { 0x281207 };
                        let light = if dark { 0x762c10 } else { 0xffcc82 };
                        self.inlay(g.art.mark, [x, y], em, tilt, dark, alpha, a, frame);
                        // The moving shaft picks out the raised lip of a
                        // letter, then leaves an engraved face in its wake.
                        let incidence = if take.long_form && !self.display.reduced {
                            let dx = (x - take.glint[0] * self.w) / em.max(1.);
                            let dy = (y - take.glint[1] * self.h) / em.max(1.);
                            (1. - (dx * dx + dy * dy) * 0.46).clamp(0., 1.)
                        } else {
                            0.
                        };
                        let raised = em * (0.022 + 0.014 * incidence);
                        let cast = if take.long_form {
                            0.91 - 1.62 * take.song_phase
                        } else {
                            0.53
                        };
                        self.impression(
                            g,
                            font,
                            [x + raised * cast, y + raised],
                            tilt,
                            [z; 2],
                            colour(back),
                            alpha * 0.79,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            font,
                            [x - raised * 0.34, y - raised * 0.47],
                            tilt,
                            [z; 2],
                            colour(light),
                            alpha * (0.53 + incidence * 0.28),
                            Some(clip),
                        );
                        let bronze = mix(
                            face,
                            light,
                            ((-age * 4.3).exp() * 0.85).max(incidence * 0.58),
                        );
                        self.impression(
                            g,
                            font,
                            [x, y],
                            tilt,
                            [z; 2],
                            colour(bronze),
                            alpha,
                            Some(clip),
                        );
                    }
                    LyricStyle::Album => {
                        let bounce = (age * 20.).sin() * (-age * 8.).exp();
                        let k = pose.scale[0] * if stamp.is_some() { 0.91 } else { 1. };
                        let angle = tilt;
                        let register = em * (0.023 + 0.105 * delay + 0.036 * bounce);
                        let key = if take.kind == 3 {
                            normal
                        } else if piece.hero && which > 0 {
                            bold
                        } else {
                            normal
                        };
                        let key = stamp.unwrap_or(key);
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
                    LyricStyle::Coast => {
                        // White cel lettering with a fine blue key, never a colour split.
                        let depth = (em * 0.026).clamp(0.8, 3.);
                        self.impression(
                            g,
                            font,
                            [x, y + depth],
                            tilt,
                            [z; 2],
                            colour(0x102249),
                            alpha * 0.55,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            font,
                            [x, y],
                            tilt,
                            [z; 2],
                            colour(0xfffdf3),
                            alpha,
                            Some(clip),
                        );
                    }
                    LyricStyle::Mad => {
                        if matches!(take.kind, 6 | 8 | 9) {
                            // The first and final chorus use a single clean print.
                            self.impression(
                                g,
                                font,
                                [x, y],
                                tilt,
                                pose.scale,
                                colour(stamp.unwrap_or(normal)),
                                alpha,
                                Some(clip),
                            );
                            continue;
                        }
                        let side = if which % 2 == 1 { -1. } else { 1. };
                        let accent = if contrast(inks.field) > 3.2 {
                            inks.field
                        } else {
                            inks.spot
                        };
                        let hit = (-age * 12.).exp();
                        let quiet = take.kind == 4;
                        let intensity = if quiet {
                            0.13
                        } else if stamp.is_some() {
                            0.23
                        } else {
                            1.
                        };
                        let pivot = tilt;
                        let inset = if stamp.is_none() {
                            1.
                        } else if g.art.accent == timing::Accent::Halo {
                            0.84
                        } else {
                            0.919
                        };
                        let k = pose.scale.map(|v| v * inset);
                        let key = if quiet || take.kind == 3 || take.kind == 2 {
                            normal
                        } else if piece.hero && take.kind == 1 {
                            bold
                        } else {
                            normal
                        };
                        let key = stamp.unwrap_or(key);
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

//! Small press marks are painted in the letter's own coordinate system.
//! Full-screen echoes are handled by the reel shader, under the type.
use super::super::{
    letter_motion::Pose,
    reels::{Pigments, Take},
    timing::Accent,
};
use super::*;

fn ink(c: u32) -> Hsla {
    rgb(c).into()
}

impl Canvas<'_> {
    fn paper_cut(&mut self, points: &[[f32; 2]], dye: u32, alpha: f32) {
        let mut path = PathBuilder::fill();
        for (i, &[x, y]) in points.iter().enumerate() {
            if i == 0 {
                path.move_to(self.p(x, y));
            } else {
                path.line_to(self.p(x, y));
            }
        }
        path.close();
        self.path(path, ink(dye), alpha);
    }

    /// Return the foreground ink when a new field sits behind this letter.
    pub(super) fn accent_plate(
        &mut self,
        g: &Letter,
        pose: &Pose,
        font: f32,
        frame: super::super::director::Frame,
        take: Take,
        inks: Pigments,
        alpha: f32,
    ) -> Option<u32> {
        let mark = g.art.accent;
        if mark == Accent::None || alpha < 0.04 {
            return None;
        }
        let [x, y] = pose.center;
        let em = font * pose.scale[1];
        // Centre the ink inside the stock. CJK ink sits below the line box centre.
        let (s, c) = pose.angle.sin_cos();
        let (x, y) = (x - s * em * 0.043, y + c * em * 0.043);
        let room = (y - frame.top).min(frame.bottom - y).min(x).min(self.w - x);
        if em < 13. || room < em * 0.42 {
            return None;
        }
        let wide = g.width * pose.scale[0];
        let half = 0.5 * wide;
        let rise = if self.display.reduced {
            1.
        } else {
            pose.opacity
        };
        let impulse = (-pose.age * 7.).exp();
        let at = |dx: f32, dy: f32| [x + c * dx - s * dy, y + s * dx + c * dy];
        let stripe = |dx: f32, dy: f32| at(em * dx, em * dy);
        let style = self.display.style;
        let dark = !take.light_ground(style, inks);
        let accent = inks.spot;
        let contrast = if dark { inks.paper } else { inks.ink };
        let fine = (em * 0.013).clamp(1., 3.2);
        match style {
            LyricStyle::Mad => {
                if matches!(take.kind, 4 | 9) {
                    return None;
                }
                if take.kind == 6 {
                    // The first chorus is a thin score ruled against the horizon.
                    self.rule(
                        at(-half, em * 0.562),
                        at(-half + wide * rise, em * 0.562),
                        fine * 1.25,
                        ink(accent),
                        alpha,
                    );
                    self.disc(
                        at(-half + wide * rise, em * 0.562),
                        fine * 1.73,
                        ink(accent),
                        alpha,
                    );
                    return None;
                }
                if take.kind == 8 {
                    if mark == Accent::Halo && wide < 1.25 * em {
                        let r = 0.55 * em * (0.86 + 0.14 * rise);
                        self.disc([x, y], r, ink(inks.paper), alpha * 0.69);
                        self.orbit([x, y], r * 1.05, 1., pose.angle, ink(accent), alpha);
                    } else {
                        self.rule(
                            at(-half, 0.47 * em),
                            at(-half + wide * rise, 0.47 * em),
                            fine * 1.3,
                            ink(accent),
                            alpha * 0.93,
                        );
                    }
                    return None;
                }
                if mark == Accent::Weight && take.kind != 7 {
                    self.rule(
                        at(-half, em * 0.46),
                        at(-half + wide * rise, em * 0.46),
                        0.085 * em,
                        ink(accent),
                        alpha * 0.88,
                    );
                    return None;
                }
                if mark == Accent::Wake && wide < 1.3 * em {
                    let r = em * (0.66 + impulse * 0.21);
                    self.orbit([x, y], r, 0.308, pose.angle - 0.49, ink(accent), alpha);
                    self.ray(stripe(0.43, -0.405), 0.115 * em, ink(contrast), alpha);
                    return None;
                }
                // Steep red overprint on an impact. Round counterform on a held vowel.
                let field = if mark == Accent::Halo {
                    contrast
                } else {
                    accent
                };
                if mark == Accent::Halo && wide < 1.3 * em {
                    self.disc([x, y], em * (0.584 + 0.07 * impulse), ink(field), alpha);
                    self.orbit(
                        [x, y],
                        em * (0.627 + 0.13 * impulse),
                        1.,
                        pose.angle,
                        ink(accent),
                        alpha,
                    );
                    self.ray(stripe(0.424, -0.408), 0.145 * em, ink(accent), alpha);
                } else {
                    let h = 0.534 * em;
                    let w = half + 0.038 * em;
                    let cut = em * (0.111 + 0.072 * impulse);
                    self.paper_cut(
                        &[
                            at(-w + cut, -h),
                            at(w + cut * 0.3, -h),
                            at(w - cut * 0.5, h),
                            at(-w - cut * 0.41, h),
                        ],
                        field,
                        alpha,
                    );
                    self.rule(
                        at(-w - cut * 0.81, h),
                        at(-w + cut * 0.63, -h),
                        fine,
                        ink(contrast),
                        alpha,
                    );
                    self.rule(
                        at(-w - cut, h),
                        at(-w + cut * 0.09, -0.27 * em),
                        0.028 * em,
                        ink(field),
                        alpha,
                    );
                }
                return Some(inks.legible(field));
            }
            LyricStyle::Album => {
                let field = if dark { inks.paper } else { inks.field };
                let half = half + 0.022 * em;
                let h = em * 0.52;
                let bleed = (0.028 + 0.071 * impulse) * em;
                self.paper_cut(
                    &[
                        at(-half - bleed, -h + bleed),
                        at(half, -h + bleed),
                        at(half, h + bleed),
                        at(-half - bleed, h + bleed),
                    ],
                    accent,
                    alpha,
                );
                self.paper_cut(
                    &[
                        at(-half, -h),
                        at(half - 0.142 * em, -h),
                        at(half, -h + 0.142 * em),
                        at(half, h),
                        at(-half, h),
                    ],
                    field,
                    alpha,
                );
                let f = ink(inks.legible(field));
                self.rule(
                    at(half - 0.09 * em, -h + 0.092 * em),
                    at(half - 0.09 * em, -h + 0.17 * em),
                    fine,
                    f,
                    alpha * 0.84,
                );
                return Some(inks.legible(field));
            }
            LyricStyle::Coast => {
                let sun = ink(0xffde92);
                if take.carriage != 0. {
                    self.rule(
                        at(-half, 0.459 * em),
                        at(-half + wide * rise, 0.459 * em),
                        fine * 1.48,
                        sun,
                        alpha,
                    );
                } else {
                    let tip = at(half - 0.022 * em, -em * 0.46);
                    self.ray(tip, em * (0.084 + 0.106 * impulse), sun, alpha);
                    self.ray(
                        at(half + 0.045 * em, -0.32 * em),
                        em * 0.043,
                        ink(0xfffcfa),
                        alpha * 0.89,
                    );
                }
            }
            _ => {}
        }
        None
    }

    pub(super) fn wash(&mut self, g: &Letter, pose: &Pose, em: f32, pale: bool, alpha: f32) {
        if g.art.accent == Accent::None || em < 16. || alpha < 0.05 {
            return;
        }
        let [x, y] = pose.center;
        let wash = if pale { 0x263c55 } else { 0xffe9b5 };
        let flower = if g.art.accent == Accent::Wake {
            0x77c6be
        } else {
            0xe56138
        };
        let r = em * (0.455 + pose.opacity * 0.07);
        if x < r || x + r > self.w || y < r || y + r > self.h {
            return;
        }
        self.disc([x, y], r * 0.96, ink(wash), alpha * 0.23);
        let axis = if g.art.turn > 0. { 1. } else { -1. };
        let dx = x + em * 0.398 * axis;
        let dy = y - em * 0.389;
        let size = em * (0.058 + 0.022 * (-pose.age * 5.).exp());
        for j in 0..4 {
            let (s, c) = (j as f32 * 1.57 + pose.angle).sin_cos();
            self.disc(
                [dx + size * c * 0.83, dy + size * s * 0.69],
                size * (0.79 + 0.076 * j as f32),
                ink(flower),
                alpha * 0.79,
            );
        }
        self.disc([dx, dy], size * 0.58, ink(0xffd27a), alpha);
    }
}

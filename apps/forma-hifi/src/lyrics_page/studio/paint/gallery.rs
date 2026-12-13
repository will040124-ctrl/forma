//! The stage is projected in song space. Captions stay in screen space.
use super::super::director::{Frame, ShotSize};
use super::*;
mod edits;
mod performance;
use crate::lyric_backdrop::pigment::{dye, mix};
use gpui::{linear_color_stop as stop, linear_gradient as gradient};

fn color(c: u32) -> Hsla {
    rgb(c).into()
}
fn scatter(seed: u64, n: u32) -> f32 {
    let k = (seed as u32 ^ (seed >> 32) as u32).wrapping_add(n.wrapping_mul(0x9e3779b9));
    let h = (k ^ (k >> 16)).wrapping_mul(0x7feb352d);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

impl Inks {
    pub(in crate::lyrics_page::studio) fn album(
        mut self,
        style: LyricStyle,
        album: [u32; 6],
        song: u64,
    ) -> Self {
        let d = dye(album, song);
        self.accent = match style {
            LyricStyle::Roma => color(mix(0x7b2416, d[0], 0.24)),
            LyricStyle::Monet => color(mix(0x302347, d[1], 0.49)),
            LyricStyle::Album => color(mix(0xfffbec, d[4], 0.62)),
            _ => self.accent,
        };
        self
    }
}

impl Canvas<'_> {
    pub(in crate::lyrics_page::studio) fn gallery(&mut self, pieces: &[Piece], frame: Frame) {
        let style = self.display.style;
        if let Some(take) = frame.take {
            self.film(pieces, frame, take);
            return;
        }
        let moving = !self.display.reduced && self.display.word_reveal;
        let dyes = dye(self.display.album, self.display.song_id);
        let (mut active, mut heat) = (None, 0.);
        if moving && frame.shot.vocal > 0.001 {
            for piece in pieces {
                let [x, y] = piece.place.area.center();
                for letter in piece.letters() {
                    if self.clock >= letter.start {
                        let elapsed = (self.clock - letter.start) as f32;
                        active = Some(frame.point(x + letter.x, y));
                        heat = (-elapsed * 4.5).exp() * frame.shot.vocal;
                    }
                }
            }
        }
        match style {
            LyricStyle::Roma
                if frame.shot.size == ShotSize::Detail
                    || (frame.shot.size == ShotSize::Rest && frame.shot.variation % 2 == 1) =>
            {
                self.oculus(frame, heat)
            }
            LyricStyle::Roma => self.portico(frame, heat),
            #[cfg(windows)]
            LyricStyle::Monet if frame.garden.is_some() => {
                let bounds = Bounds::new(self.origin, size(px(self.w), px(self.h)));
                if !super::super::monet::paint(
                    self.window,
                    bounds,
                    self.display.corner_radius,
                    frame.garden.unwrap(),
                    self.display.reduced,
                ) {
                    self.garden(frame, dyes, active, heat);
                }
            }
            LyricStyle::Monet => self.garden(frame, dyes, active, heat),
            LyricStyle::Album
                if frame.shot.size == ShotSize::Detail
                    || (frame.shot.size == ShotSize::Rest && frame.shot.variation % 2 == 1)
                    || (frame.shot.size == ShotSize::Wide
                        && frame.shot.chorus
                        && frame.shot.variation % 3 == 1) =>
            {
                self.spectrum(frame, dyes, heat)
            }
            LyricStyle::Album => self.record(frame, dyes, heat),
            _ => unreachable!(),
        }
        if let Some(b) = frame.shot.bridge
            && (b.incoming || frame.shot.vocal <= 0.001)
        {
            self.join(b, dyes);
        }
        if frame.garden.is_none()
            && frame.shot.vocal > 0.001
            && (self.display.translation || self.display.romanization)
        {
            let y = (frame.bottom - self.h * 0.075).max(0.);
            let c = match style {
                LyricStyle::Monet => color(0xfff7df),
                LyricStyle::Roma => color(0xf5e9d2),
                _ => color(0x090513),
            };
            let bounds = Bounds::new(self.p(0., y), size(px(self.w), px(self.h - y)));
            self.window.paint_quad(gpui::fill(
                bounds,
                gradient(180., stop(c.opacity(0.), 0.), stop(c.opacity(0.86), 0.70)),
            ));
        }
        if frame.shot.vocal <= 0.001 {
            return;
        }
        let clip = ContentMask {
            bounds: Bounds::new(
                self.p(0., frame.top),
                size(px(self.w), px(frame.bottom - frame.top)),
            ),
        };
        let mut first = 0;
        for p in pieces {
            let [cx, cy] = p.place.area.center();
            let em = p.place.font * frame.zoom;
            let skip = frame.shot.focus.unwrap_or(0).saturating_sub(first);
            first += p.letters().len();
            for g in p.letters().iter().skip(skip) {
                let a = if moving { g.enter(self.clock) } else { 1. };
                if a < 0.002 {
                    continue;
                }
                let [x, y] = frame.point(cx + g.x, cy);
                let half = g.width * frame.zoom * 0.55;
                if x + half < 0. || x - half > self.w || y + em < frame.top || y - em > frame.bottom
                {
                    continue;
                }
                let wait = 1. - a;
                let life = if moving {
                    1. - ease((self.clock - g.end) / 0.29)
                } else {
                    0.
                };
                let weight = if p.hero {
                    0.85 + 0.15 * life
                } else {
                    life * 0.52
                };
                let mut ink = self.inks.foreground.blend(self.inks.accent.opacity(weight));
                let mut center = [x, y];
                let mut angle = 0.;
                let mut scale = [frame.zoom; 2];
                let alpha = frame.shot.vocal * a;
                match style {
                    LyricStyle::Roma => {
                        center[1] -= wait * em * 0.07;
                        let depth = (em * 0.02).clamp(0.9, 4.);
                        self.impression(
                            g,
                            p.place.font,
                            [x + depth, center[1] + depth],
                            0.,
                            scale,
                            color(0xfffdf5),
                            alpha * 0.95,
                            Some(clip),
                        );
                        self.impression(
                            g,
                            p.place.font,
                            [x - depth * 0.47, center[1] - depth * 0.47],
                            0.,
                            scale,
                            color(0x492412),
                            alpha * 0.37,
                            Some(clip),
                        );
                        if life > 0.01 && moving {
                            let t = (self.clock - g.start).max(0.) as f32;
                            for j in 0..6 {
                                let f = scatter(frame.shot.seed, j + g.start.to_bits() as u32);
                                let v = t * (1.3 + 0.92 * f);
                                if v < 1. {
                                    self.band(
                                        [x + em * (f - 0.5) * 0.82, y + em * (0.35 + 0.35 * v * v)],
                                        em * (0.014 + 0.022 * f),
                                        em * 0.012,
                                        f * 5. + v,
                                        self.inks.accent,
                                        alpha * (1. - v),
                                    );
                                }
                            }
                        }
                    }
                    LyricStyle::Monet if frame.garden.is_some() => {
                        let pale = frame.garden.unwrap().pale_ink;
                        let grain =
                            scatter(frame.shot.seed, g.start.to_bits().rotate_left(11) as u32)
                                - 0.5;
                        let progress = if moving { frame.shot.time } else { 0. };
                        let lean = (0.72 * progress + 0.006 * x).sin();
                        center[0] -= em * (0.105 * wait + 0.012 * lean);
                        center[1] += em * (0.057 * wait + 0.041 * grain);
                        let slope = p.place.angle;
                        center[0] += frame.zoom * g.x * (slope.cos() - 1.);
                        center[1] += frame.zoom * g.x * slope.sin();
                        angle = slope + 0.042 * grain - 0.055 * wait;
                        scale = [frame.zoom * (1. + 0.082 * grain - 0.053 * wait); 2];
                        let (base, fresh, relief) = if pale {
                            (0xfff6da, 0xffedd2, 0x172039)
                        } else {
                            (0x252942, 0x38344d, 0xfff2da)
                        };
                        ink = color(base).blend(color(fresh).opacity(life));
                        let depth = em * (0.016 + 0.043 * wait);
                        self.impression(
                            g,
                            p.place.font,
                            [center[0] - 0.3 * depth, center[1] + depth],
                            angle,
                            scale,
                            color(relief),
                            alpha * 0.63,
                            Some(clip),
                        );
                    }
                    LyricStyle::Monet => {
                        let sign = frame.shot.side;
                        center[0] += sign * wait * em * 0.24;
                        center[1] += em
                            * (0.078 * wait + 0.014 * (frame.shot.time * 1.65 + cx * 0.009).sin());
                        let mark =
                            scatter(frame.shot.seed, g.start.to_bits().rotate_left(16) as u32)
                                - 0.5;
                        angle = sign * wait * 0.075 + 0.050 * mark;
                        center[1] += mark * em * 0.043;
                        scale = [frame.zoom * (1. + 0.074 * mark); 2];
                        let bleed = em * (0.013 + 0.105 * wait);
                        for (dx, d, op) in [(-bleed, 0, 0.43), (bleed, 3, 0.53)] {
                            self.impression(
                                g,
                                p.place.font,
                                [center[0] + dx, center[1] + bleed * 0.36],
                                angle,
                                scale,
                                color(dyes[d]),
                                alpha * op,
                                Some(clip),
                            );
                        }
                        self.impression(
                            g,
                            p.place.font,
                            [center[0], center[1] + em * 0.017],
                            angle,
                            scale,
                            color(0xfffbd9),
                            alpha * 0.8,
                            Some(clip),
                        );
                    }
                    _ => {
                        center[1] += em * wait * 0.26;
                        scale[0] *= 1. - 0.28 * wait;
                        let split = em * (0.28 * wait + 0.019 * life);
                        if split > 0.7 {
                            for (dx, i) in [(-split, 0), (split, 3)] {
                                self.impression(
                                    g,
                                    p.place.font,
                                    [x + dx, center[1]],
                                    0.,
                                    scale,
                                    color(dyes[i]),
                                    alpha * 0.69,
                                    Some(clip),
                                );
                            }
                        }
                    }
                }
                self.impression(
                    g,
                    p.place.font,
                    center,
                    angle,
                    scale,
                    ink,
                    alpha,
                    Some(clip),
                );
            }
        }
        if let Some(b) = frame.shot.bridge
            && !b.incoming
        {
            self.join(b, dyes);
        }
    }

    fn portico(&mut self, f: Frame, heat: f32) {
        let (w, h) = (self.w, self.h);
        let shot = f.shot;
        let s = shot.side;
        let t = shot.time;
        let rest = shot.size == ShotSize::Rest;
        let unit = w.min(h * 1.72);
        let scale = if rest {
            1.23 + 0.058 * shot.local
        } else {
            0.93
        };
        let r = unit * scale * (0.118 + 0.022 * scatter(shot.seed, 8));
        let x = w
            * (0.50
                + s * (if rest {
                    0.135 - 0.038 * (shot.local - 2.)
                } else {
                    0.389
                })
                - 0.017 * s * (t * 0.38).sin());
        let y = h * (0.413 + (shot.variation % 4) as f32 * 0.016);
        let accent = self.inks.accent;
        let trim = color(0xab803c);
        let alabaster = color(0xfff9e5);
        let cast = color(0x4a261d);
        let opening = |scene: &Self, x: f32, y: f32, r: f32, bottom: f32| {
            let mut p = PathBuilder::fill();
            p.move_to(scene.p(x - r, bottom));
            for j in 0..=48 {
                let a = j as f32 * TAU / 96.;
                p.line_to(scene.p(x - r * a.cos(), y - r * a.sin()));
            }
            p.line_to(scene.p(x + r, bottom));
            p.close();
            p
        };
        // Opposing cast shadows and a changing wedge of light from the oculus.
        let sun = (0.41 * t + scatter(shot.seed, 54) * TAU).sin();
        let foot = (h * 0.807).min(f.bottom - h * 0.04).max(y + 0.115 * h);
        let shade_x = w * (0.50 - s * (0.48 + 0.06 * sun));
        self.band([shade_x, h * 0.43], w * 0.22, h * 2., s * 0.45, cast, 0.126);
        self.band(
            [shade_x + s * w * 0.148, h * 0.48],
            w * 0.02,
            h * 2.,
            s * 0.45,
            cast,
            0.115,
        );
        let n = if rest { 3 } else { 1 };
        for i in (0..n).rev() {
            let x = x - s * 2.48 * r * i as f32;
            let shadow = opening(self, x + s * r * 0.10, y + r * 0.068, r * 1.12, foot);
            self.path(shadow, cast, 0.17);
            let port = opening(self, x, y, r, foot);
            self.path(port, accent, 0.87);
            let port = opening(self, x + s * 0.057 * r, y + r * 0.083, r * 0.925, foot);
            self.path(port, cast, 0.41);
            // Successive arch intrados converge on a sunlit doorway. Keep
            // the vanishing point fixed as the foreground column moves.
            let depth = 0.92;
            for j in 0..5 {
                let u = j as f32 * 0.20;
                let k = 0.80 - u * 0.69;
                let px = x + s * r * (0.08 + 0.088 * u);
                let py = y + (foot - y) * (0.24 + 0.48 * u);
                let bottom = foot - r * (0.12 + 0.19 * u);
                let p = opening(self, px, py, k * r, bottom);
                self.path(p, if j % 2 == 0 { accent } else { cast }, depth * 0.89);
                let p = opening(self, px, py + r * 0.035, (k - 0.037) * r, bottom);
                self.path(
                    p,
                    if j == 4 { alabaster } else { trim },
                    depth * if j == 4 { 1. } else { 0.24 },
                );
                for sign in [-1., 1.] {
                    let xx = px + sign * k * r;
                    self.rule(
                        [xx, py],
                        [xx, bottom],
                        1. + r * 0.018,
                        if sign == s { trim } else { alabaster },
                        depth * 0.68,
                    );
                    self.rule(
                        [xx - sign * r * 0.064, py],
                        [xx + sign * r * 0.064, py],
                        1.,
                        alabaster,
                        depth * 0.68,
                    );
                }
            }
            let sun_x = x + s * r * 0.15;
            let sun_y = y + (foot - y) * 0.624;
            self.disc([sun_x, sun_y], r * 0.117, trim, depth);
            self.disc([sun_x, sun_y], r * 0.089, alabaster, depth);
            let mut floor = PathBuilder::fill();
            for (k, (dx, dy)) in [(-0.22, -0.26), (0.22, -0.26), (0.53, 0.), (-0.63, 0.)]
                .into_iter()
                .enumerate()
            {
                let p = self.p(x + s * r * (0.14 + dx), foot + dy * r);
                if k == 0 {
                    floor.move_to(p);
                } else {
                    floor.line_to(p);
                }
            }
            floor.close();
            self.path(floor, alabaster, depth * 0.65);
            for k in 0..3 {
                let rr = r * (1.01 + k as f32 * 0.067);
                let mut p = PathBuilder::stroke(px(if k == 1 { 2.1 } else { 0.9 }));
                for j in 0..=60 {
                    let a = j as f32 * TAU / 120.;
                    let pt = self.p(x - rr * a.cos(), y - rr * a.sin());
                    if j == 0 { p.move_to(pt) } else { p.line_to(pt) }
                }
                self.path(p, if k == 1 { alabaster } else { trim }, 0.85);
            }
            for j in 0..=24 {
                let (dy, dx) = (j as f32 * TAU / 48.).sin_cos();
                self.rule(
                    [x + r * dx, y - r * dy],
                    [x + r * dx * 1.14, y - r * dy * 1.14],
                    0.93,
                    cast,
                    0.43,
                );
            }
            for sign in [-1., 1.] {
                let x = x + sign * r * 1.096;
                let width = r * 0.172;
                self.band([x, (y + foot) * 0.5], width, foot - y, 0., alabaster, 0.79);
                for j in 0..8 {
                    let u = j as f32 / 7.;
                    let dx = x + width * (u - 0.5);
                    self.rule(
                        [dx, y],
                        [dx, foot],
                        (width * 0.062).max(0.55),
                        cast,
                        0.21 + 0.3 * u,
                    );
                }
                for (dy, k, thick) in [(0., 1.5, 0.034), (0.043, 1.27, 0.028), (0.079, 1., 0.012)] {
                    self.band([x, y + dy * r], width * k, r * thick, 0., alabaster, 1.);
                    self.rule(
                        [x - width * k * 0.5, y + (dy + thick) * r],
                        [x + width * k * 0.5, y + (dy + thick) * r],
                        1.,
                        cast,
                        0.54,
                    );
                }
            }
            for j in 0..4 {
                self.band(
                    [x, foot + r * (0.041 * j as f32)],
                    r * (2.48 + 0.11 * j as f32),
                    r * 0.037,
                    0.,
                    if j % 2 == 0 { cast } else { alabaster },
                    0.41,
                );
            }
        }
        let beam = w * (0.56 + s * (0.18 + 0.093 * sun));
        self.band(
            [beam, h * 0.5],
            w * (0.15 + 0.018 * heat + 0.058 * self.energy().0),
            h * 2.,
            s * 0.48,
            alabaster,
            0.28,
        );
        self.band(
            [beam - w * 0.11, h * 0.5],
            w * 0.012,
            h * 2.,
            s * 0.48,
            alabaster,
            0.47,
        );
        self.dust(f, beam);
        // Laurel branch on the stone. The spacing follows the curve tangent.
        let base = if s > 0. { 0.038 * w } else { 0.962 * w };
        let len = unit * (if rest { 0.51 } else { 0.245 });
        let at = |u: f32| {
            [
                base + s * len * (0.19 * u + 0.57 * u * u),
                h * 0.87 - len * (u - 0.35 * u * u),
            ]
        };
        for j in 0..14 {
            let u = j as f32 / 14.;
            let a = at(u);
            let b = at(u + 1. / 14.);
            self.rule(a, b, (1. - u) * 1.42 + 0.43, trim, 0.87);
            let dir = (b[1] - a[1]).atan2(b[0] - a[0]);
            for k in [-1., 1.] {
                let theta = dir + s * k * (0.73 - u * 0.3);
                let (sn, cs) = theta.sin_cos();
                let l = len * (0.133 - 0.049 * u);
                let mut p = PathBuilder::fill();
                let start = self.p(a[0], a[1]);
                let end = self.p(a[0] + l * cs, a[1] + l * sn);
                p.move_to(start);
                p.curve_to(
                    end,
                    self.p(
                        a[0] + l * (cs * 0.61 - sn * 0.24),
                        a[1] + l * (sn * 0.61 + cs * 0.24),
                    ),
                );
                p.curve_to(
                    start,
                    self.p(
                        a[0] + l * (cs * 0.5 + sn * 0.16),
                        a[1] + l * (sn * 0.5 - cs * 0.16),
                    ),
                );
                p.close();
                self.path(p, trim, 0.73);
            }
        }
    }

    fn garden(&mut self, f: Frame, dyes: [u32; 6], focus: Option<[f32; 2]>, heat: f32) {
        let (w, h) = (self.w, self.h);
        let seed = f.shot.seed;
        let t = f.shot.time;
        let breeze = (t * 0.68).sin();
        let wind = 0.51 + 0.64 * self.energy().0;
        self.sky(f, dyes);
        let close = f.shot.size == ShotSize::Detail;
        // One wide wash of light; soft edges avoid a box around the verse.
        let bounds = Bounds::new(self.origin, size(px(w), px(h)));
        self.window.paint_quad(gpui::fill(
            bounds,
            gradient(
                133. + 12. * breeze,
                stop(
                    color(0xfff5d5).opacity(if close { 0.49 } else { 0.12 }),
                    0.17,
                ),
                stop(color(dyes[4]).opacity(0.024), 0.73),
            ),
        ));
        if close || (f.shot.size == ShotSize::Rest && f.shot.variation % 2 == 1) {
            self.petals(f, dyes);
        }
        let cream = color(0xfff5c8);
        for j in 0..6 {
            let mut path = PathBuilder::stroke(px(h * (0.004 + j as f32 * 0.0012)));
            for i in 0..45 {
                let k = i + 45 * j;
                let a = scatter(seed, k + 391);
                let b = scatter(seed, k + 818);
                let x = w * (a + 0.012 * (0.81 * t + b * 16.).sin());
                let y = h * (0.69 + b * 0.32);
                let length = h * (0.012 + 0.028 * a);
                let dir = t * 1.15 + b * 9. + x * 0.011;
                path.move_to(self.p(x, y));
                path.line_to(self.p(x + length * (dir.sin() * wind + 0.66), y - length * 0.7));
            }
            self.path(
                path,
                [
                    cream,
                    color(0xf38b71),
                    color(dyes[3]),
                    color(0x476f60),
                    color(0xffeee4),
                    color(0xe45f46),
                ][j as usize],
                0.61,
            );
        }
        for i in 0..64 {
            let a = scatter(seed, i + 108);
            let b = scatter(seed, i + 222);
            let phase = TAU * b + t * (0.55 + a);
            let x = w * (a + 0.053 * phase.sin());
            let y = h * (b + 0.043 * phase.cos());
            if (0.22..0.72).contains(&b) && (0.19..0.82).contains(&a) {
                continue;
            }
            let r = h * (0.003 + 0.009 * a) * (if close { 1.64 } else { 1. });
            self.band(
                [x, y],
                r * 2.48,
                r,
                phase.sin(),
                if i % 2 == 0 { cream } else { color(0xffcbc4) },
                0.67,
            );
        }
        if let Some([x, y]) = focus
            && heat > 0.01
        {
            for j in 0..11 {
                let k = scatter(seed, j + 33);
                let v = 1. - heat;
                let a = k * TAU;
                let r = (0.039 + 0.146 * v) * h;
                self.band(
                    [
                        x + r * a.cos() + v * h * 0.047,
                        y + r * a.sin() - h * v * 0.047,
                    ],
                    h * 0.023,
                    h * 0.007,
                    a + v,
                    if j % 2 == 1 { cream } else { color(dyes[2]) },
                    heat * 0.93,
                );
            }
        }
    }

    fn record(&mut self, f: Frame, dyes: [u32; 6], heat: f32) {
        let (w, h) = (self.w, self.h);
        let s = f.shot.side;
        let t = f.shot.time;
        let rest = f.shot.size == ShotSize::Rest;
        let unit = w.min(1.9 * h);
        let (bass, voice) = self.energy();
        let x = w
            * (0.5
                + s * if rest {
                    0.084 * (f.shot.local * 0.65).sin()
                } else {
                    0.363
                });
        let y = h * (0.47 + 0.066 * (t * 0.56).sin());
        let radius = unit
            * (if rest {
                0.19 + 0.015 * f.shot.local
            } else {
                0.25
            } + 0.007 * heat
                + 0.016 * bass);
        let seed = f.shot.seed;
        let angle = t * 0.27 + scatter(seed, 310) * TAU;
        for i in (0..36).rev() {
            let v = i as f32 / 35.;
            let k = ((v * 5.).floor() as usize).min(4);
            let col = mix(dyes[k], dyes[k + 1], v * 5. - k as f32);
            let a = angle + v * 3.17;
            let r = radius * (0.28 + v * 0.73);
            self.disc(
                [x + r * 0.19 * a.cos(), y + r * 0.22 * a.sin()],
                r,
                color(col),
                0.22,
            );
        }
        for j in 0..24 {
            let a = j as f32 / 24.;
            self.orbit(
                [x, y],
                radius * (0.419 + a * 0.79),
                1.,
                0.,
                color(dyes[4]),
                0.26,
            );
        }
        self.disc([x, y], radius * 0.34, color(0x141120), 0.9);
        self.disc([x, y], radius * 0.057, color(dyes[2]), 0.95);
        let fg = color(0xfff7ea);
        // Colour bars are generated from all six actual album swatches.
        for i in 0..6 {
            let v = i as f32;
            let a = angle + v * TAU / 6.;
            let mut p = PathBuilder::stroke(px((h * 0.009).clamp(1.4, 8.)));
            for n in 0..=40 {
                let u = n as f32 / 40.;
                let theta = a + u * 0.83;
                let r = radius
                    * (0.77 + 0.08 * (2. * a + t * 0.36).sin() + heat * 0.037 + 0.038 * voice);
                let pt = self.p(x + r * theta.cos(), y + r * theta.sin());
                if n == 0 {
                    p.move_to(pt);
                } else {
                    p.line_to(pt);
                }
            }
            self.path(p, color(dyes[i]), 0.98);
            let bx = if s > 0. {
                0.075 * w
            } else {
                0.925 * w - 0.155 * unit
            };
            let by = h * 0.795;
            self.band(
                [bx + v * unit * 0.027, by],
                unit * 0.024,
                h * 0.018,
                0.,
                color(self.display.album[i]),
                1.,
            );
        }
        if !rest {
            let bounds = Bounds::new(self.origin, size(px(w), px(h)));
            self.window.paint_quad(gpui::fill(
                bounds,
                gradient(
                    if s > 0. { 90. } else { 270. },
                    stop(color(0x09061a).opacity(0.49), 0.48),
                    stop(color(0x09061a).opacity(0.), 0.82),
                ),
            ));
        }
        self.orbit([x, y], radius * 0.345, 1., 0., fg, 0.52);
        self.ray(
            [
                x + radius * 0.89 * angle.cos(),
                y + radius * 0.89 * angle.sin(),
            ],
            h * 0.037,
            fg,
            0.86,
        );
    }
}

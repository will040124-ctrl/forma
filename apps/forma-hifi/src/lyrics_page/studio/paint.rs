//! All positions are logical pixels relative to the lyric viewport. Only the
//! glyph sprite transform is in physical pixels. Masks stay in window space.
use super::*;
mod gallery;
mod accents;
mod lettering;
mod inscription;
#[cfg(all(windows, feature = "cinema-preview"))]
pub(super) mod typespace;
mod resonance;
mod tide;
use gpui::{
    Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point, Radians, TextAlign,
    TransformationMatrix, point, size,
};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Inks {
    pub(super) foreground: Hsla,
    accent: Hsla,
    paper: Hsla,
}
impl Inks {
    pub(super) fn new(style: LyricStyle, art: u32) -> Self {
        let mut tone = Hsla::from(rgb(art));
        let (base, ink, accent) = style.inks();
        // Limit how far a very light, dark or neutral cover can pull the ink.
        tone.l = if style == LyricStyle::Cut { 0.38 } else { 0.73 };
        tone.s = tone.s.max(0.59);
        let strength = if style == LyricStyle::Scatter {
            0.18
        } else {
            0.07
        };
        let accent = Hsla::from(rgb(accent)).blend(tone.opacity(strength));
        Self {
            foreground: rgb(ink).into(),
            accent,
            paper: rgb(base).into(),
        }
    }
}

pub(super) struct Canvas<'a> {
    origin: Point<Pixels>,
    w: f32,
    h: f32,
    window: &'a mut Window,
    cx: &'a mut App,
    inks: Inks,
    clock: f64,
    display: LyricDisplay,
}

impl<'a> Canvas<'a> {
    pub(super) fn new(
        origin: Point<Pixels>,
        w: f32,
        h: f32,
        window: &'a mut Window,
        cx: &'a mut App,
        inks: Inks,
        clock: f64,
        display: LyricDisplay,
    ) -> Self {
        Self {
            origin,
            w,
            h,
            window,
            cx,
            inks,
            clock,
            display,
        }
    }

    fn p(&self, x: f32, y: f32) -> Point<Pixels> {
        self.origin + point(px(x), px(y))
    }
    fn path(&mut self, path: PathBuilder, c: Hsla, alpha: f32) {
        if alpha > 0.002
            && let Ok(p) = path.build()
        {
            self.window.paint_path(p, c.opacity(alpha.min(1.)));
        }
    }
    fn rule(&mut self, from: [f32; 2], to: [f32; 2], weight: f32, c: Hsla, alpha: f32) {
        if (from[0] - to[0]).abs() + (from[1] - to[1]).abs() < 0.25 {
            return;
        }
        let mut p = PathBuilder::stroke(px(weight));
        p.move_to(self.p(from[0], from[1]));
        p.line_to(self.p(to[0], to[1]));
        self.path(p, c, alpha);
    }

    fn disc(&mut self, mid: [f32; 2], r: f32, ink: Hsla, alpha: f32) {
        let bounds = Bounds::new(self.p(mid[0] - r, mid[1] - r), size(px(r * 2.), px(r * 2.)));
        self.window
            .paint_quad(gpui::fill(bounds, ink.opacity(alpha)).corner_radii(px(r)));
    }

    fn ray(&mut self, center: [f32; 2], r: f32, c: Hsla, alpha: f32) {
        let [x, y] = center;
        let mut p = PathBuilder::fill();
        for i in 0..8 {
            let a = i as f32 * TAU / 8.;
            let d = r * if i % 2 == 0 { 1. } else { 0.22 };
            let pt = self.p(x + d * a.cos() * 0.71, y + d * a.sin());
            if i == 0 {
                p.move_to(pt);
            } else {
                p.line_to(pt);
            }
        }
        p.close();
        self.path(p, c, alpha);
    }

    fn orbit(
        &mut self,
        center: [f32; 2],
        radius: f32,
        scale_y: f32,
        angle: f32,
        c: Hsla,
        alpha: f32,
    ) {
        let [x, y] = center;
        let (s, k) = angle.sin_cos();
        let mut p = PathBuilder::stroke(px(0.8));
        for i in 0..=56 {
            let (a, b) = (i as f32 * TAU / 56.).sin_cos();
            let point = self.p(
                x + radius * (k * b - s * a * scale_y),
                y + radius * (s * b + k * a * scale_y),
            );
            if i == 0 {
                p.move_to(point);
            } else {
                p.line_to(point);
            }
        }
        p.close();
        self.path(p, c, alpha);
    }

    fn band(&mut self, mid: [f32; 2], w: f32, h: f32, angle: f32, c: Hsla, alpha: f32) {
        if w <= 0.2 {
            return;
        }
        let (s, k) = angle.sin_cos();
        let mut p = PathBuilder::fill();
        for (i, (dx, dy)) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
            .into_iter()
            .enumerate()
        {
            let pt = self.p(
                mid[0] + k * w * dx - s * h * dy,
                mid[1] + s * w * dx + k * h * dy,
            );
            if i == 0 {
                p.move_to(pt);
            } else {
                p.line_to(pt);
            }
        }
        p.close();
        self.path(p, c, alpha);
    }

    // Positions have already been fitted and shaped. Draw one cluster at
    // a time: a later character must not leak through a rotated mask or
    // appear in a reflection before its sound.
    fn impression(
        &mut self,
        letter: &Letter,
        em: f32,
        mid: [f32; 2],
        angle: f32,
        scale: [f32; 2],
        ink: Hsla,
        alpha: f32,
        clip: Option<ContentMask<Pixels>>,
    ) {
        if alpha < 0.002 {
            return;
        }
        let center = self.p(mid[0], mid[1]);
        let raster = f32::from(letter.shape.unwrapped_layout.font_size);
        let ratio = (raster / em).max(1.);
        let height = em * ratio * 1.2;
        let start = center - point(px(letter.width * ratio * 0.5), px(height * 0.5));
        let dpi = self.window.scale_factor();
        let transform = TransformationMatrix::unit()
            .translate(center.scale(dpi))
            .rotate(Radians(angle))
            .scale(size(scale[0] / ratio, scale[1] / ratio))
            .translate(point(-center.x, -center.y).scale(dpi));
        self.window.with_content_mask(clip, |win| {
            win.with_sprite_transform(transform, |win| {
                let _ = letter.shape.paint_colored(
                    start,
                    px(height),
                    TextAlign::Left,
                    None,
                    ink.opacity(alpha.min(1.)),
                    win,
                    self.cx,
                );
            })
        });
    }

    fn light(&mut self, mid: [f32; 2], radius: f32, ink: Hsla, alpha: f32) {
        let [x, y] = mid;
        let room = x.min(self.w - x).min(y).min(self.h - y);
        let r = (room * 0.34).min(radius);
        if r < 0.8 || alpha < 0.004 {
            return;
        }
        self.window.paint_drop_shadows(
            Bounds::new(self.p(x - r, y - r), size(px(r * 2.), px(r * 2.))),
            px(r).into(),
            &[gpui::BoxShadow {
                color: ink.opacity(alpha),
                offset: point(px(0.), px(0.)),
                blur_radius: px(r * 0.98),
                spread_radius: px(r * 0.11),
                inset: false,
            }],
        );
    }

    // A fold, with a single vermilion sun printed across it. Reserve its
    // location for the whole shot so a syllable can never kick it elsewhere.
    fn print(&mut self, page: &Page, alpha: f32, phase: f32) {
        let (w, h) = (self.w, self.h);
        let side = if page.motif % 2 == 0 { 0.85 } else { 0.15 };
        let spots = [
            [side, 0.228],
            [1. - side, 0.77],
            [side, 0.78],
            [1. - side, 0.22],
        ];
        let available = |mid: [f32; 2]| {
            let mut r = (h * 0.116).min(w * 0.071);
            for item in &page.pieces {
                let q = item.place.area;
                let dx = mid[0] - mid[0].clamp(q.x, q.x + q.w);
                let dy = mid[1] - mid[1].clamp(q.y, q.y + q.h);
                r = r.min(dx.hypot(dy) - 0.036 * h);
            }
            r
        };
        let mut best = (0., [0., 0.]);
        for [u, v] in spots {
            let center = [u * w, v * h];
            let r = available(center);
            if r > best.0 {
                best = (r, center);
            }
        }
        let (r, [x, y]) = best;
        if r < 6. {
            return;
        }
        let y = y + (0.5 - phase) * r * 0.31;
        let sign = if x > w * 0.5 { -1. } else { 1. };
        let cinnabar = self.inks.accent;
        let mut disc = PathBuilder::fill();
        // Cut along the fold. The two parts come into register at the close.
        let a = 0.19 + 0.10 * (1. - phase);
        for i in 0..=72 {
            let t = a + (std::f32::consts::PI - 2. * a) * i as f32 / 72.;
            let p = self.p(x + r * t.cos(), y - r * t.sin());
            if i == 0 {
                disc.move_to(p)
            } else {
                disc.line_to(p)
            }
        }
        disc.close();
        self.path(disc, cinnabar, alpha * 0.90);
        let mut lower = PathBuilder::stroke(px((r / 26.).clamp(0.65, 1.65)));
        for i in 0..20 {
            let t = (i as f32 + 0.42) / 20.;
            let dy = t * (1. + a.sin()) - a.sin();
            let dx = (1. - dy * dy).sqrt();
            let cx = x + sign * r * (0.025 + 0.126 * (1. - phase) + t * t * 0.072);
            let sy = y + r * dy + 1.;
            lower.move_to(self.p(cx - r * dx, sy));
            lower.line_to(self.p(cx + r * dx, sy));
        }
        self.path(lower, cinnabar, alpha * 0.71);
    }

    fn constellation(&mut self, page: &Page, alpha: f32) {
        let ink = self.inks.accent;
        let still = self.display.reduced || !self.display.word_reveal;
        // Trace a stellar arc in the lane outside the type. Do not connect
        // letters on a shared baseline with marks that look like punctuation.
        for line in page.lines.clone() {
            let first = page.pieces.partition_point(|p| p.line < line);
            let end = page.pieces.partition_point(|p| p.line <= line);
            let row = &page.pieces[first..end];
            if row.len() < 2
                || row
                    .windows(2)
                    .any(|p| p[0].place.area.center()[0] >= p[1].place.area.center()[0])
            {
                continue;
            }
            let left = row[0].place.area.center()[0];
            let right = row[row.len() - 1].place.area.center()[0];
            let mut top = self.h;
            let mut bottom = 0f32;
            let mut above = 0.;
            let mut below = self.h;
            for p in &page.pieces {
                let r = p.place.area;
                if p.line == line {
                    top = top.min(r.y);
                    bottom = bottom.max(r.y + r.h);
                } else if r.x + r.w > left && r.x < right {
                    if p.line < line {
                        above = f32::max(above, r.y + r.h)
                    } else {
                        below = below.min(r.y)
                    }
                }
            }
            let (edge, sign, room) = if below - bottom > (top - above) * 0.78 {
                (bottom, 1., below - bottom)
            } else {
                (top, -1., top - above)
            };
            if room < self.h * 0.073 || right - left < self.w * 0.09 {
                continue;
            }
            let span = (room * 0.72).min(self.h * 0.24);
            let point_at = |x: f32| {
                let t = (x - left) / (right - left);
                let bow = (std::f32::consts::PI * t).sin();
                let offset = if page.motif % 2 == 0 {
                    0.22 + 0.6 * bow
                } else {
                    0.9 - 0.66 * bow
                };
                [
                    x,
                    edge + sign
                        * (span * (offset + 0.04 * (t * TAU + page.motif as f32).sin()) + 2.),
                ]
            };
            let mut path = PathBuilder::stroke(px(0.84));
            let mut last = left;
            for (i, piece) in row.iter().enumerate() {
                let x = piece.place.area.center()[0];
                let reach = if still {
                    1.
                } else {
                    ease((self.clock - piece.start + 0.195) / 0.295)
                };
                if reach < 0.001 {
                    break;
                }
                let stop = last + (x - last) * reach;
                let q = point_at(stop);
                if i == 0 {
                    path.move_to(self.p(q[0], q[1]));
                } else {
                    for k in 1..=18 {
                        let [px, py] = point_at(last + (stop - last) * k as f32 / 18.);
                        path.line_to(self.p(px, py));
                    }
                }
                let lit = if still {
                    0.
                } else {
                    1. - ease((self.clock - piece.end) / 0.32)
                };
                let r = if piece.hero { 2.55 } else { 1.5 };
                self.light(q, 3.9 + lit * 5., ink, alpha * (0.09 + 0.58 * lit));
                self.disc(q, r, ink, alpha * reach);
                if lit > 0.001 || piece.hero {
                    self.ray(q, r * (2. + 2. * lit), ink, alpha * (0.67 + 0.33 * lit));
                }
                last = x;
            }
            if last > left {
                self.path(path, ink, alpha * 0.67)
            }
        }
        let t = if self.display.reduced {
            0.
        } else {
            self.clock as f32
        };
        let mut stars = PathBuilder::stroke(px(0.85));
        for i in 1..63 {
            let f = i as f32;
            let x = self.w
                * (0.025 + 0.948 * (f * 0.618034 + 0.014 * (f + t * 0.34).cos()).rem_euclid(1.));
            let y = self.h
                * (0.036
                    + 0.918 * (f * 0.754877 + 0.008 * (3. * f + t * 0.23).sin()).rem_euclid(1.));
            if i % 13 == 0 {
                let flare = (0.5 + 0.5 * (f * 4.91 + t * 1.33).sin()).powi(3);
                self.ray([x, y], 2. + 5. * flare, ink, alpha * (0.39 + 0.59 * flare));
            } else {
                stars.move_to(self.p(x, y));
                stars.line_to(self.p(x + 0.6 + 0.6 * (f * 12.57).cos().abs(), y));
            }
        }
        self.path(stars, self.inks.foreground, alpha * 0.50);
    }
    fn details(&mut self, page: &Page, alpha: f32, phase: f32) {
        match self.display.style {
            LyricStyle::Cut => self.print(page, alpha, phase),
            LyricStyle::Scatter => self.constellation(page, alpha),
            LyricStyle::Strings => self.strings(page, alpha),
            _ => {}
        }
    }

    pub(super) fn transition(&mut self, old: &Page, new: &Page, progress: f32) {
        let p = ease(progress as f64);
        // The bridge is continuous. Never crossfade
        // two sets of geometry or two pluck points over the same background.
        let physical = self.display.style == LyricStyle::Strings;
        let next_surface = if physical {
            if self.clock >= new.start { 1. } else { 0. }
        } else {
            p
        };
        let outgoing = 1. - ease((progress as f64 - 0.18) / 0.76);
        let incoming = ease((progress as f64 - 0.32) / 0.45);
        self.page_layer(old, old.lines.end - 1, outgoing, true, 1. - next_surface);
        self.page_layer(new, new.lines.start, incoming, false, next_surface);
    }

    pub(super) fn page(&mut self, page: &Page, active: usize, alpha: f32, outgoing: bool) {
        self.page_layer(page, active, alpha, outgoing, alpha);
    }

    fn page_layer(
        &mut self,
        page: &Page,
        active: usize,
        alpha: f32,
        outgoing: bool,
        detail_alpha: f32,
    ) {
        let reduced = self.display.reduced;
        let moving = !reduced && self.display.word_reveal;
        let now = self.clock;
        let phase = if reduced {
            0.5
        } else {
            ((now - page.start) / (page.end - page.start).max(0.01)).clamp(0., 1.) as f32
        };
        if detail_alpha > 0.002 {
            self.details(page, detail_alpha, phase)
        }
        if alpha < 0.002 {
            return;
        }
        let fg = self.inks.foreground;
        let accent = self.inks.accent;
        let shift = if reduced {
            0.
        } else {
            (1. - alpha) * if outgoing { -1. } else { 1. }
        };
        let pulse = if reduced {
            0.
        } else {
            self.display.audio_energy.1.clamp(0., 1.)
        };
        let style = self.display.style;
        let clock = if reduced { 0. } else { now as f32 };
        for item in &page.pieces {
            let past = item.line < active;
            let future = item.line > active;
            let opacity = alpha
                * if past {
                    if reduced {
                        0.42
                    } else {
                        1. - 0.57 * ease((now - item.line_end) / 0.46)
                    }
                } else if future && !moving {
                    0.26
                } else {
                    1.
                };
            let em = item.place.font;
            let [cx, cy] = item.place.area.center();
            let angle = item.place.angle;
            let seed = (page.motif * 13 + item.ordinal * 7 + item.line) as f32;
            let (sin, cos) = angle.sin_cos();
            let direction = if page.motif % 2 == 0 { 1. } else { -1. };
            let sign = if item.vertical { -1. } else { 1. };
            let hero = item.hero;
            let front = if moving { item.front(now) } else { 1. };
            let printed = if moving {
                item.letters()
                    .iter()
                    .take_while(|g| g.enter(now) > 0.)
                    .last()
                    .map_or(0., |g| g.x + 0.5 * (item.width() + g.width))
            } else {
                item.width()
            };
            if printed <= 0. {
                continue;
            }
            let move_x = match style {
                LyricStyle::Cut => em * (shift * 0.14 * sign + (phase - 0.5) * 0.041),
                LyricStyle::Inversion => em * shift * 0.30 * direction,
                _ => 0.,
            };
            let move_y = match style {
                LyricStyle::Scatter => {
                    if reduced {
                        0.
                    } else {
                        em * (shift * 0.24 + 0.027 * (clock * 0.72 + seed).sin())
                    }
                }
                LyricStyle::Strings => em * shift * 0.25,
                _ => 0.,
            };
            let x = cx + move_x;
            let y = cy + move_y;
            // A single negative of the stressed word develops on a sheet
            // of film. No backing rectangles on the neighbouring words.
            let negative = if style != LyricStyle::Inversion || !hero || future {
                0.
            } else if past {
                if reduced {
                    0.
                } else {
                    1. - ease((now - item.line_end) / 0.28)
                }
            } else {
                1.
            };
            if negative > 0.001 {
                let enter = if moving {
                    item.letters()[0].enter(now)
                } else {
                    1.
                };
                let a = opacity * enter.sqrt() * negative;
                let edge = printed.max(item.width() * front);
                let d = 0.5 * (edge - item.width());
                let w = edge + em * 0.34;
                let h = 1.206 * em;
                let origin = [x + cos * d, y + sin * d + em * 0.052];
                self.band(origin, w, h, angle, accent, a);
                // The lighter emulsion stays attached to the leading edge.
                let lead = (1. - front) * em * 0.056;
                if lead > 0.4 {
                    self.band(
                        [
                            origin[0] + (w * 0.5 + lead) * cos,
                            origin[1] + (w * 0.5 + lead) * sin,
                        ],
                        lead,
                        h,
                        angle,
                        fg,
                        a * 0.82,
                    );
                }
            }
            for letter in item.letters() {
                let entry = if moving { letter.enter(now) } else { 1. };
                if entry <= 0.001 {
                    continue;
                }
                let wait = 1. - entry;
                let age = (now - letter.start).max(0.) as f32;
                let strength = if moving && !past && !future {
                    entry * (1. - ease((now - letter.end + 0.018) / 0.20))
                } else {
                    0.
                };
                let mut mid = [x + letter.x * cos, y + letter.x * sin];
                let mut rotation = angle;
                let mut scale = [1., 1.];
                let ink;
                let a = opacity * entry;
                match style {
                    LyricStyle::Cut => {
                        // The character opens along the same axis as the type.
                        if item.vertical {
                            mid[0] += em * 0.058 * wait;
                            scale[1] = 1. - 0.14 * wait;
                        } else {
                            mid[1] += em * 0.115 * wait;
                            scale[0] = 1. - 0.105 * wait;
                        }
                        ink = if hero { accent } else { fg };
                        if hero && strength > 0.02 {
                            let l = letter.width.min(em) * 0.41;
                            let t = em * 0.57;
                            let [u, v] = mid;
                            let (from, to) = if item.vertical {
                                ([u + t, v - l], [u + t, v + l])
                            } else {
                                ([u - l, v + t], [u + l, v + t])
                            };
                            self.rule(
                                from,
                                to,
                                (em * 0.011).clamp(0.86, 2.2),
                                ink,
                                0.81 * a * strength,
                            );
                        }
                    }
                    LyricStyle::Scatter => {
                        mid[1] += em * (0.117 * wait - strength * 0.027);
                        rotation += wait * 0.043 * direction;
                        let k = 1. - 0.09 * wait + strength * 0.02;
                        scale = [k, k];
                        ink = fg.blend(accent.opacity(if hero {
                            0.84 + strength * 0.16
                        } else {
                            strength * 0.89
                        }));
                        if strength > 0.01 {
                            let star = [mid[0] + letter.width * 0.43, mid[1] - 0.48 * em];
                            self.light(
                                mid,
                                em * 0.51,
                                accent,
                                a * strength * (0.30 + 0.08 * pulse),
                            );
                            self.ray(
                                star,
                                em * (0.056 + 0.078 * (-age * 5.).exp()),
                                accent,
                                a * strength,
                            );
                        }
                    }
                    LyricStyle::Inversion => {
                        mid[0] -= wait * em * 0.12 * direction;
                        mid[1] += wait * em * 0.045;
                        scale[0] = 1. + 0.15 * wait;
                        ink = fg.blend(self.inks.paper.opacity(negative));
                        if !hero && wait > 0.01 {
                            self.impression(
                                letter,
                                em,
                                [mid[0] + em * (0.02 + wait * 0.10), mid[1]],
                                angle,
                                scale,
                                accent,
                                a * wait,
                                None,
                            );
                        }
                    }
                    LyricStyle::Mirror => unreachable!("water has its own camera"),
                    _ => {
                        let pluck = (age * 17.).sin() * (-age * 4.4).exp() * strength;
                        mid[1] +=
                            em * (0.14 * wait - (0.084 + pulse * 0.029) * pluck - 0.019 * strength);
                        scale[1] = 1. - 0.08 * wait + 0.032 * pluck;
                        ink = fg.blend(accent.opacity(if hero {
                            0.75 + 0.25 * strength
                        } else {
                            strength
                        }));
                        if strength > 0.03 {
                            self.light(mid, em * 0.34, accent, a * strength * 0.26);
                        }
                    }
                }
                self.impression(letter, em, mid, rotation, scale, ink, a, None);
            }
        }
    }
}

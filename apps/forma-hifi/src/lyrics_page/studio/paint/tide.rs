//! 月落潮生. One horizon, one projection and one displacement function for the
//! silhouette, reflected moon, type and highlights. All dimensions are logical.
use super::super::director::{Frame, ShotSize};
use super::*;
use gpui::{linear_color_stop as stop, linear_gradient as gradient};

fn color(c: u32) -> Hsla {
    rgb(c).into()
}
fn noise(i: u32) -> f32 {
    let x = i.wrapping_mul(0x9e3779b9);
    let y = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    ((y ^ (y >> 15)) & 65535) as f32 / 65535.
}

// The most recent impacts are anchored to the type, even after a lens change.
#[derive(Default)]
struct Lake {
    waves: [(f32, f32); 4],
    count: usize,
    time: f32,
    unit: f32,
}
impl Lake {
    fn at(page: &Page, cam: Frame, reveal: bool, now: f64) -> Self {
        let mut lake = Self {
            time: cam.shot.time,
            unit: cam.bottom - cam.top,
            ..Self::default()
        };
        if reveal && cam.shot.vocal > 0. {
            for p in page.pieces.iter().rev() {
                for g in p.letters().iter().rev() {
                    let age = (now - g.start) as f32;
                    if !(0.0..1.68).contains(&age) {
                        continue;
                    }
                    lake.waves[lake.count] =
                        (cam.point(p.place.area.center()[0] + g.x, 0.)[0], age);
                    lake.count += 1;
                    if lake.count == lake.waves.len() {
                        return lake;
                    }
                }
            }
        }
        lake
    }

    fn displacement(&self, x: f32, depth: f32) -> f32 {
        let d = depth / self.unit;
        let phase = 136. * d + 0.018 * x;
        let mut wave = (phase - self.time * 1.61).sin() * 0.58
            + (phase * 1.63 + self.time * 1.23).sin() * 0.38;
        for &(cx, t) in &self.waves[..self.count] {
            let distance = ((x - cx).hypot(depth * 3.1) / self.unit - t * 0.27) * 26.;
            wave += distance.sin() * (1. - t / 1.68) * 2.6 / (1. + distance * distance * 0.19);
        }
        self.unit * (0.002 + d.min(0.6) * 0.051) * wave
    }
}

impl Canvas<'_> {
    pub(in crate::lyrics_page::studio) fn tide(&mut self, page: &Page, cam: Frame) {
        let moving = !self.display.reduced && self.display.word_reveal;
        let lake = Lake::at(page, cam, moving, self.clock);
        self.moonlight(cam);
        self.ridges(cam);
        self.lake(cam, &lake);
        self.flight(cam);
        if cam.shot.vocal <= 0.001 {
            return;
        }
        let clip = ContentMask {
            bounds: Bounds::new(
                self.p(0., cam.top),
                size(px(self.w), px(cam.bottom - cam.top)),
            ),
        };
        for p in &page.pieces {
            let em = p.place.font * cam.zoom;
            let [cx, cy] = p.place.area.center();
            for g in p.letters() {
                let enter = if moving { g.enter(self.clock) } else { 1. };
                if enter < 0.002 {
                    continue;
                }
                let [x, y] = cam.point(cx + g.x, cy);
                let width = g.width * cam.zoom;
                if x + width * 0.6 < 0. || x - width * 0.6 > self.w {
                    continue;
                }
                let strength = if moving {
                    1. - ease((self.clock - g.end + 0.015) / 0.34)
                } else {
                    0.
                };
                let rise = 1. - enter;
                let lift = em * 0.21 * rise + lake.displacement(x, 0.) * 0.45;
                let center = [x, y + lift];
                let fade = cam.shot.vocal * enter;
                let intensity = if p.hero {
                    0.64 + 0.36 * strength
                } else {
                    0.69 * strength
                };
                let ink = self
                    .inks
                    .foreground
                    .blend(self.inks.accent.opacity(intensity));
                self.ripple_type(g, p.place.font, center, ink, fade, cam, &lake);
                // A pen stroke rising out of the water. The shadow is offset
                // by less than a hairline at wide scale.
                let scale = [cam.zoom * (1. - rise * 0.07), cam.zoom * (1. - rise * 0.25)];
                let angle = rise * 0.032 * cam.shot.side;
                let near_moon = (x - cam.moon[0]).hypot(y - cam.moon[1]) < cam.radius + 0.49 * em;
                let shadow = (em * 0.019).clamp(0.9, 3.4);
                self.impression(
                    g,
                    p.place.font,
                    [x + shadow, center[1] + shadow],
                    angle,
                    scale,
                    color(0x031122),
                    fade * 0.67,
                    Some(clip),
                );
                let ink = if near_moon
                    && (x - cam.moon[0]).hypot(y - cam.moon[1]) < cam.radius - 0.28 * em
                {
                    color(0x0c2835)
                } else {
                    ink
                };
                self.impression(g, p.place.font, center, angle, scale, ink, fade, Some(clip));
            }
        }
    }

    fn moonlight(&mut self, cam: Frame) {
        let [x, y] = cam.moon;
        let r = cam.radius;
        let t = cam.shot.time;
        let warm = color(0xffd799);
        let pearl = color(0xfff5d5);
        let sparkle = if self.display.reduced {
            0.
        } else {
            self.display.audio_energy.0.clamp(0., 1.)
        };
        let height = cam.water;
        let bounds = Bounds::new(self.origin, size(px(self.w), px(height)));
        let flare = if cam.shot.chorus { 0.34 } else { 0.18 };
        self.window.paint_quad(gpui::fill(
            bounds,
            gradient(
                180.,
                stop(color(0x0f7391).opacity(0.), 0.12),
                stop(color(0x3fd7cc).opacity(flare + 0.04 * sparkle), 1.),
            ),
        ));
        for i in 0..72 {
            let f = noise(77 + i * 2);
            let cx = self.w * noise(7 + i * 3);
            let cy = height * (noise(i * 9 + 17) * 0.88 + (f * 18. + t * 0.15).sin() * 0.007);
            let a = (0.26 + 0.19 * (t * 1.06 + f * 13.).cos()) * (0.3 + f);
            if i % 19 == 2 {
                self.ray([cx, cy], 1.8 + 2.8 * f, pearl, a);
            } else {
                self.disc([cx, cy], 0.42 + f * 0.77, pearl, a);
            }
        }
        let bounds = Bounds::new(self.p(x - r, y - r), size(px(2. * r), px(2. * r)));
        let shadows = [(0.43, 0.19), (1.75, 0.21)].map(|(size, alpha)| gpui::BoxShadow {
            color: warm.opacity(alpha),
            offset: point(px(0.), px(0.)),
            blur_radius: px(r * size),
            spread_radius: px(r * 0.08),
            inset: false,
        });
        self.window
            .paint_drop_shadows(bounds, px(r).into(), &shadows);
        self.window.paint_quad(
            gpui::fill(
                bounds,
                gradient(153., stop(pearl, 0.16), stop(color(0xffad68), 1.)),
            )
            .corner_radii(px(r)),
        );
        // Fine engraved hatching, fixed to the lunar disc. The farther arcs
        // recede into the paper, leaving a single fine gold rim.
        let mut etched = PathBuilder::stroke(px((r * 0.006).clamp(0.55, 1.2)));
        for i in 1..86 {
            let v = noise(491 + i) * 1.94 - 0.97;
            let half = (1. - v * v).sqrt() * r;
            let u = noise(211 + i);
            let left = x - half + half * u * 1.8;
            let right = (left + r * (0.025 + 0.40 * noise(i))).min(x + half);
            let sy = y + r * v;
            etched.move_to(self.p(left, sy));
            etched.line_to(self.p(right, sy));
        }
        self.path(etched, color(0xcf804e), 0.30);
        self.orbit([x, y], r * 1.08, 1., 0., warm, 0.47);
        self.orbit([x, y], r * 1.32, 1., 0., warm, 0.15);
        // Cloud breaks thread in and out of the disc.
        for j in 0..3 {
            let k = j as f32;
            let s = if j == 1 { -1. } else { 1. };
            let u = x + s * r * (0.66 + 0.28 * (t * 0.15 + k).sin());
            let v = y + r * (0.49 + k * 0.19);
            for n in 0..5 {
                let f = n as f32;
                let l = r * (1.36 + 0.59 * (f * 2. + k).sin());
                let cy = v + f * r * 0.021;
                self.rule(
                    [u - l * 0.5, cy],
                    [u + l * 0.5, cy],
                    (r * 0.024).max(0.65),
                    color(0x23516a),
                    0.29 + 0.10 * f,
                );
            }
        }
    }

    fn ridges(&mut self, cam: Frame) {
        let (w, h) = (self.w, cam.bottom - cam.top);
        let y = cam.water;
        let shot = cam.shot;
        let push = if shot.size == ShotSize::Detail {
            1.52
        } else {
            1.
        };
        // Three independent silhouettes, mirrored across the valley when
        // the camera moves to the opposite shore.
        for (layer, (base, ink, alpha)) in [
            (0.21, 0x478a96, 0.53),
            (0.145, 0x19566c, 0.94),
            (0.097, 0x092439, 0.98),
        ]
        .into_iter()
        .enumerate()
        {
            let f = layer as f32;
            let mut ridge = PathBuilder::fill();
            let mut rim = PathBuilder::stroke(px(0.83));
            let mut veins = PathBuilder::stroke(px(0.8));
            let mut last = 0.;
            let steps = (w / 4.).clamp(90., 420.) as u32;
            for j in 0..=steps {
                let u = j as f32 / steps as f32;
                let x = u * w;
                let v = (u - 0.5) * shot.side / push
                    + 0.5
                    + (shot.local * 0.28).sin() * (0.003 + 0.006 * f);
                let q = v * 7.8 + f * 2.6 + shot.variation as f32 * 0.97;
                let small = 0.041 * (q * 10.19).sin()
                    + 0.027 * (q * 23.1).cos()
                    + 0.014 * (q * 47.22).sin();
                let a = (0.59
                    + 0.26 * q.sin()
                    + 0.18 * (q * 2.37).cos()
                    + 0.08 * (q * 5.09).cos()
                    + small)
                    .abs();
                let valley = ((v - 0.66).abs() * 2.8).min(1.);
                let high = base * push * h * (0.22 + 0.78 * valley) * (a + valley * 0.36);
                let py = y - high;
                let pt = self.p(x, py);
                if j == 0 {
                    ridge.move_to(pt);
                    rim.move_to(pt)
                } else {
                    ridge.line_to(pt);
                    rim.line_to(pt);
                }
                if layer < 2 && py < last && j % 2 == 0 {
                    veins.move_to(pt);
                    veins.line_to(self.p(x - high * 0.63 * shot.side, py + high * 0.73));
                }
                last = py;
            }
            ridge.line_to(self.p(w, y + 0.6));
            ridge.line_to(self.p(0., y + 0.6));
            ridge.close();
            self.path(ridge, color(ink), alpha);
            if layer < 2 {
                self.path(veins, color(0xa0f6df), 0.086);
            }
            self.path(rim, color(0x8bdecd), 0.24);
        }
    }

    fn lake(&mut self, cam: Frame, lake: &Lake) {
        let (w, y) = (self.w, cam.water);
        let h = (self.h - y).max(1.);
        let [mx, _] = cam.moon;
        let r = cam.radius;
        let t = lake.time;
        let gold = color(0xffdf9b);
        let jade = color(0x82ded9);
        let bounds = Bounds::new(self.p(0., y), size(px(w), px(h)));
        self.window.paint_quad(gpui::fill(
            bounds,
            gradient(
                180.,
                stop(color(0x106078).opacity(0.73), 0.),
                stop(color(0x020c22).opacity(0.93), 0.88),
            ),
        ));
        self.rule([0., y], [w, y], 1., jade, 0.41);
        for j in 0..4 {
            let mut path = PathBuilder::stroke(px(0.68 + 0.41 * j as f32));
            for i in 0..73 {
                let k = j * 73 + i;
                let v = noise(k + 274);
                let depth = h * (0.01 + v * v * 0.96);
                let x = noise(k + 72) * w
                    + lake.displacement(w * noise(k + 72), depth)
                    + 0.009 * w * (t * 0.85 + k as f32).sin();
                let len = w * (0.004 + noise(k + 12) * 0.095) * (0.47 + v);
                path.move_to(self.p(x, depth + y));
                path.line_to(self.p(x + len, depth + y));
            }
            self.path(
                path,
                if j % 2 == 0 { jade } else { color(0x001028) },
                if j % 2 == 0 { 0.19 } else { 0.44 },
            );
        }
        // Broken pillar of light. Wider facets toward the viewer.
        for j in 0..4 {
            let mut streak =
                PathBuilder::stroke(px((0.8 + 0.57 * j as f32) * (h / 220.).clamp(0.74, 1.6)));
            for i in 0..34 {
                let k = i + 34 * j;
                let v = noise(k + 42);
                let sy = y + h * (0.004 + 0.88 * v * v);
                let a = (0.43 * t + k as f32 * 1.2).sin();
                let x = mx
                    + lake.displacement(mx, sy - y)
                    + r * ((noise(k + 433) - 0.5) * (0.88 + 0.34 * v) + 0.097 * a);
                let span = (r * 0.68).min(0.132 * w)
                    * (1. - 0.84 * v)
                    * (0.41 + noise(k + 5) * 0.62 + 0.24 * a);
                streak.move_to(self.p(x - span * 0.5, sy));
                streak.line_to(self.p(x + span * 0.5, sy));
            }
            self.path(streak, gold, 0.81 - 0.206 * j as f32);
        }
        for &(cx, t) in &lake.waves[..lake.count] {
            let a = 1. - ease(t as f64 / 1.68);
            let radius = lake.unit * (0.012 + 0.34 * (1. - (-1.78 * t).exp()));
            let origin = [cx, y + lake.unit * 0.039];
            self.orbit(origin, radius, 0.093, 0., jade, a * 0.82);
            self.orbit(origin, radius * 0.71, 0.087, 0., gold, a * 0.78);
            if t < 0.47 {
                let u = t / 0.47;
                self.ray(
                    [cx, y - lake.unit * (0.062 * 4. * u * (1. - u))],
                    lake.unit * 0.016 * (1. - u),
                    gold,
                    a,
                );
            }
        }
    }

    fn flight(&mut self, cam: Frame) {
        let s = cam.shot;
        let t = s.time;
        let rest = s.size == ShotSize::Rest;
        let side = s.side;
        let h = cam.bottom - cam.top;
        let cx = if rest {
            self.w * (0.5 + side * (s.local * 0.145 - 0.39))
        } else {
            cam.moon[0] - side * (cam.radius * 1.07 + 0.061 * self.w * (0.48 * t).cos())
        };
        let cy = if rest {
            cam.top + h * (0.30 - 0.088 * (s.local * 0.92).sin())
        } else {
            cam.top + h * 0.112
        };
        for i in 0..5 {
            let size = h * (if rest { 0.035 } else { 0.017 }) * (1.2 - 0.12 * i as f32);
            let x = cx - side * h * (i as f32 * 0.066);
            let y =
                cy + h * (0.036 * (i as f32 * 3.87).sin() + 0.021 * (0.71 * t + i as f32).cos());
            let flap = (4.1 * t + 1.73 * i as f32).sin() * 0.42;
            let mut bird = PathBuilder::fill();
            bird.move_to(self.p(x - size, y - size * (0.40 + flap)));
            bird.curve_to(self.p(x, y), self.p(x - size * 0.43, y - size * 0.66));
            bird.curve_to(
                self.p(x + size, y - size * (0.46 + flap)),
                self.p(x + size * 0.57, y - size * 0.79),
            );
            bird.curve_to(
                self.p(x, y + size * 0.32),
                self.p(x + size * 0.37, y - size * 0.28),
            );
            bird.curve_to(
                self.p(x - size, y - size * (0.40 + flap)),
                self.p(x - size * 0.33, y - size * 0.21),
            );
            bird.close();
            let lit = (x - cam.moon[0]).hypot(y - cam.moon[1]) < cam.radius;
            self.path(bird, color(if lit { 0x102338 } else { 0xffe4b7 }), 0.88);
        }
    }

    fn ripple_type(
        &mut self,
        g: &Letter,
        em: f32,
        center: [f32; 2],
        ink: Hsla,
        alpha: f32,
        frame: Frame,
        lake: &Lake,
    ) {
        let y = frame.water;
        let k = 0.74;
        let cy = y + (y - center[1]) * k;
        let half = em * frame.zoom * k * 0.61;
        let start = (cy - half).max(y + 1.);
        let end = (cy + half).min(frame.bottom);
        if end <= start {
            return;
        }
        let edges = ((end - start) / 4.1).round().clamp(3., 19.) as u32;
        for i in 0..edges {
            let step = (end - start) / edges as f32;
            let sy = start + step * i as f32;
            let d = sy - y;
            let dx = lake.displacement(center[0], d);
            let fade =
                (1. - d / (frame.bottom - y)).max(0.) * (1. - i as f32 / edges as f32 * 0.71);
            let clip = ContentMask {
                bounds: Bounds::new(self.p(0., sy), size(px(self.w), px(step))),
            };
            self.impression(
                g,
                em,
                [center[0] + dx, cy],
                0.,
                [frame.zoom, -k * frame.zoom],
                ink,
                alpha * 0.58 * fade,
                Some(clip),
            );
        }
    }
}

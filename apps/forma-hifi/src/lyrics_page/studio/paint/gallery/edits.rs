//! Foreground objects carry the cut. Both halves use the same geometry,
//! including brush spacing, at the boundary. No history buffer is sampled.
use super::*;
use crate::lyrics_page::studio::director::Bridge;

impl Canvas<'_> {
    pub(super) fn join(&mut self, b: Bridge, dyes: [u32; 6]) {
        let (w, h) = (self.w, self.h);
        let coverage = b.coverage();
        if coverage < 0.002 {
            return;
        }
        // Drive the painted edge fastest at the cut, not at the edges of
        // the stage. The two halves share one continuous velocity profile.
        let travel = (1. - coverage).sqrt();
        let sweep = if b.incoming { travel } else { -travel };
        match self.display.style {
            LyricStyle::Roma => {
                // Pass very close to the fluted shaft, keeping the chiselled
                // highlight attached to its leading edge.
                let width = w * 1.10;
                let x = w * (0.50 + sweep * b.side * 1.11);
                self.band([x, h * 0.5], width, h * 1.1, 0., color(0xe1ccaa), 1.);
                // Project a round shaft. The grooves compress approaching
                // the silhouette, with a bright lip on the sunlit side.
                for n in 0..11 {
                    let edge = |i: f32| x - width * 0.5 * (i * TAU / 22.).cos();
                    let left = edge(n as f32);
                    let pitch = edge(n as f32 + 1.) - left;
                    let u = n as f32 / 10.;
                    let mid = left + pitch * 0.5;
                    let shade = color(0x562916);
                    let lit = color(0xfff8d8);
                    let groove = Bounds::new(
                        self.p(left + pitch * 0.04, 0.),
                        size(px(pitch * 0.92), px(h)),
                    );
                    self.window.paint_quad(gpui::fill(
                        groove,
                        gradient(
                            90.,
                            stop(shade.opacity(0.18 + u * 0.41), 0.),
                            stop(lit.opacity(0.69 - u * 0.43), 1.),
                        ),
                    ));
                    self.band(
                        [mid - pitch * 0.394, h * 0.5],
                        pitch * 0.073,
                        h,
                        0.,
                        shade,
                        0.13,
                    );
                    self.band(
                        [mid + pitch * 0.4, h * 0.5],
                        pitch * 0.042,
                        h,
                        0.,
                        lit,
                        0.75,
                    );
                }
                self.band(
                    [x - width * 0.50 * b.side, h * 0.5],
                    width * 0.033,
                    h * 1.1,
                    0.,
                    color(0x482b24),
                    0.36,
                );
                self.band(
                    [x + width * 0.49 * b.side, h * 0.5],
                    width * 0.015,
                    h * 1.1,
                    0.,
                    color(0xfff4cd),
                    1.,
                );
            }
            LyricStyle::Monet => {
                // A loaded, curved filbert brush. Each pass overlaps
                // the last, leaving a short, torn fringe of lighter paint.
                let palette = [0x8caacb, 0xb7bedb, 0xf3b3aa, 0xffdf9f, 0x8caa91, 0x668688];
                let rows = 16;
                let pitch = h / rows as f32;
                let x = w * (0.5 + b.side * 1.63 * sweep);
                for k in 0..rows + 8 {
                    let n = scatter(b.seed, k);
                    let u = (k as f32 - 3.5) / rows as f32;
                    let y = h * u;
                    let reach = w * (0.70 + 0.085 * n);
                    let offset = w * (0.084 * ((u - 0.5) * 4.).sin() + 0.089 * (n - 0.5));
                    let j = ((u * 5.0 + 0.56 * n).clamp(0., 4.99)) as usize;
                    let paint = mix(palette[j], palette[j + 1], n);
                    let paint = mix(paint, dyes[4], 0.16);
                    let origin = self.origin;
                    let stroke = |dy: f32, dx: f32, length: f32, thickness: f32| {
                        let point = |v: f32| {
                            origin
                                + gpui::point(
                                    px(x + offset + b.side * (v + dx)),
                                    px(y + dy - h * (0.237 * v / w - 0.111 * (v / w).powi(2))),
                                )
                        };
                        let mut p = PathBuilder::stroke(px(thickness.max(0.5)));
                        p.move_to(point(-length));
                        for i in 1..=14 {
                            p.line_to(point(length * (i as f32 / 7. - 1.)));
                        }
                        p
                    };
                    let pass = stroke(0., 0., reach, pitch * 1.5);
                    self.path(pass, color(paint), 1.);
                    for i in 0..9 {
                        let fray = scatter(b.seed, 200 + k * 19 + i);
                        let dx = scatter(b.seed, 210 + k * 19 + i) - 0.5;
                        let tint = if i % 3 == 0 { 0x603c76 } else { 0xffffdf };
                        let tint = mix(paint, tint, 0.22 + 0.39 * fray);
                        let mark = stroke(
                            pitch * (i as f32 / 7. - 0.68),
                            dx * w * 0.13,
                            reach * (0.94 + 0.14 * fray),
                            pitch * (0.037 + 0.174 * fray),
                        );
                        self.path(mark, color(tint), 0.71);
                    }
                }
            }
            LyricStyle::Album => {
                // The record travels up to the lens. Its label covers the
                // cut, then recedes onto the opposite side of the new shot.
                let r = 0.59 * w.hypot(h) * coverage;
                let x = w * (0.5 + 0.44 * sweep * b.side);
                let y = h * (0.5 + 0.075 * sweep);
                let base = color(mix(dyes[0], 0x040610, 0.69));
                self.disc([x, y], r, base, 1.);
                for i in 0..22 {
                    let v = i as f32 / 22.;
                    self.orbit(
                        [x, y],
                        r * (0.31 + 0.68 * v),
                        1.,
                        0.,
                        color(dyes[i % 6]),
                        0.24 + 0.21 * v,
                    );
                }
                self.disc([x, y], r * 0.286, color(dyes[2]), 1.);
                self.disc([x, y], r * 0.064, base, 1.);
                let theta = sweep * TAU * 0.5;
                self.ray(
                    [x + r * 0.68 * theta.cos(), y + r * 0.68 * theta.sin()],
                    r * 0.06,
                    color(0xffffec),
                    1.,
                );
            }
            _ => {}
        }
    }

    /// Looking up through the ring of coffers, rather than at the arcade.
    pub(super) fn oculus(&mut self, f: Frame, heat: f32) {
        let (w, h) = (self.w, self.h);
        let s = f.shot.side;
        let phase = f.shot.time;
        let x = w
            * (0.5
                + s * if f.shot.size == ShotSize::Rest {
                    0.06
                } else {
                    0.382
                });
        let y = h * (0.36 + 0.035 * (phase * 0.82).sin());
        let radius = h.min(w * 0.84)
            * (0.155 + 0.007 * heat + 0.012 * self.energy().0 + 0.021 * (phase * 0.58).sin());
        let stone = color(0xe2c9a5);
        let gold = color(0xb28752);
        let sun = color(0xfffbea);
        self.disc([x, y], radius * 1.20, gold, 0.38);
        self.disc([x, y], radius, sun, 0.99);
        self.orbit([x, y], radius * 1.12, 1., 0., gold, 1.);
        let steps = 28;
        let unit = TAU / steps as f32;
        let turn = 0.086 * phase + scatter(f.shot.seed, 85);
        for ring in 0..5 {
            let r0 = radius * 1.23 * 1.36f32.powi(ring);
            let r1 = r0 * 1.32;
            self.orbit([x, y], r1 * 1.014, 1., 0., gold, 0.27);
            let mut panels = PathBuilder::fill();
            let mut shadow = PathBuilder::fill();
            for k in 0..steps {
                let a = turn + k as f32 * unit;
                let at = |d: f32, r: f32| {
                    self.p(x + r * (a + d * unit).cos(), y + r * (a + d * unit).sin())
                };
                panels.move_to(at(0.04, r0));
                panels.line_to(at(0.96, r0));
                panels.line_to(at(0.96, r1));
                panels.line_to(at(0.04, r1));
                panels.close();
                shadow.move_to(at(0.04, r0));
                shadow.line_to(at(0.96, r0));
                shadow.line_to(at(0.87, r0 * 1.055));
                shadow.line_to(at(0.16, r0 * 1.055));
                shadow.line_to(at(0.16, r1 * 0.945));
                shadow.line_to(at(0.04, r1));
                shadow.close();
            }
            self.path(panels, stone, 0.60);
            self.path(shadow, color(0x87512b), 0.23);
        }
        let tilt = s * h * (0.51 + 0.32 * (phase * 0.56).sin());
        let mut beam = PathBuilder::fill();
        beam.move_to(self.p(x - radius * 0.93, y));
        beam.line_to(self.p(x + radius * 0.93, y));
        beam.line_to(self.p(x + radius * 2. - tilt, h));
        beam.line_to(self.p(x - radius * 2. - tilt, h));
        beam.close();
        self.path(beam, sun, 0.58);
        for k in 1..48 {
            let u = scatter(f.shot.seed, k);
            let v = (scatter(f.shot.seed, 158 + k) + 0.028 * f.shot.time).fract();
            let a = x - v * tilt + (u - 0.5) * radius * 2.6;
            self.disc([a, y + (h - y) * v], 0.7 + 1.41 * u, gold, 0.63);
        }
    }

    pub(super) fn petals(&mut self, f: Frame, dyes: [u32; 6]) {
        let (w, h) = (self.w, self.h);
        let t = f.shot.time;
        let s = f.shot.side;
        let group = if f.shot.size == ShotSize::Rest { 4 } else { 2 };
        let palette = [0xe15c56, 0xf5ae94, 0xa375ac, 0xf3c284];
        for k in 0..group {
            let shift = scatter(f.shot.seed, 135 + k);
            let side = if k % 2 == 0 { s } else { -s };
            let x = w
                * (0.5
                    + side
                        * (if group == 2 {
                            0.48
                        } else {
                            0.31 - 0.068 * k as f32
                        })
                    + 0.028 * (t * 0.63 + shift * TAU).sin());
            let y = h * (0.32 + 0.19 * k as f32);
            let r = (if k == 0 { 0.35 } else { 0.17 }) * w.min(h) * (1. + 0.08 * (t + shift).sin());
            let base = mix(palette[(shift * 3.99) as usize], dyes[3], 0.28);
            for i in 0..7 {
                let angle = i as f32 * TAU / 7. + 0.11 * (t * 0.84).sin() + shift;
                let mut marks = PathBuilder::stroke(px((0.051 * r).max(1.)));
                for j in 0..22 {
                    let f = j as f32 / 22. - 0.5;
                    let a = angle + 0.74 * f;
                    let u = (1. - f * f * 1.71)
                        * (0.79 + 0.21 * scatter(f32::to_bits(shift) as u64, i * 22 + j));
                    marks.move_to(self.p(x + 0.12 * r * a.cos(), y + 0.12 * r * a.sin()));
                    marks.line_to(self.p(x + r * u * a.cos(), y + r * u * a.sin()));
                }
                self.path(
                    marks,
                    color(mix(base, 0xfff5db, 0.31 * (i % 3) as f32)),
                    0.73,
                );
            }
            self.disc([x, y], r * 0.125, color(0x673752), 0.82);
            for i in 0..26 {
                let a = i as f32 * 2.4;
                let len = r * (0.07 + scatter(f.shot.seed, 100 + i) * 0.14);
                self.disc(
                    [x + len * a.cos(), y + len * a.sin()],
                    r * 0.023,
                    color(0xffde8b),
                    0.87,
                );
            }
        }
    }
}

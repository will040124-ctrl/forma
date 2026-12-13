//! Continuous motion in song time. Only the camera restarts at an edit.
//! The live envelopes modulate light and displacement, never the edit point.
use super::*;

impl Canvas<'_> {
    pub(super) fn energy(&self) -> (f32, f32) {
        let (bass, voice) = self.display.audio_energy;
        if self.display.reduced {
            (0., 0.)
        } else {
            (bass.clamp(0., 1.), voice.clamp(0., 1.))
        }
    }

    // Unroll a groove into a slowly twisting sheet. Its six colour stops
    // are the same ones used by the record sleeves in the previous shot.
    pub(super) fn spectrum(&mut self, f: Frame, dyes: [u32; 6], heat: f32) {
        let (w, h) = (self.w, self.h);
        let (bass, voice) = self.energy();
        let shot = f.shot;
        let rest = shot.size == ShotSize::Rest;
        let t = shot.time;
        let phase = scatter(shot.seed, 334) * TAU;
        let twist = 4.4 + 2.6 * scatter(shot.seed, 486);
        let sweep = t * 0.68 + phase;
        let rise = if rest { 0.5 } else { 0.68 };
        let amplitude = (if rest { 0.27 } else { 0.18 }) + 0.066 * bass;
        let depth = 0.16 + 0.032 * voice + 0.02 * heat;
        let at = |u: f32, v: f32| {
            let a = twist * u - sweep + 0.62 * v;
            let fold = v * 2.1 + a * 1.39 + t * 0.49;
            let x = u + depth * 0.38 * v * fold.sin();
            let y = rise
                + amplitude * a.sin()
                + depth * v * fold.cos()
                + 0.052 * (a * 2.5 + v * 1.14 + sweep).sin();
            [w * (0.5 + shot.side * (x - 0.5)), h * y]
        };
        let count = if w < 700. { 32 } else { 56 };
        let thin = (h / 620.).clamp(0.75, 2.0);
        for i in 0..=count {
            let q = i as f32 / count as f32;
            let j = ((5. * q) as usize).min(4);
            let ink = mix(dyes[j], dyes[j + 1], q * 5. - j as f32);
            let v = q * 2. - 1.;
            let rim = i == count || i == 0 || i == count * 3 / 5;
            let mut curve = PathBuilder::stroke(px(thin * if rim { 2.35 } else { 1.14 }));
            for k in 0..=96 {
                let u = 1.20 * k as f32 / 96. - 0.10;
                let [x, y] = at(u, v);
                if k == 0 {
                    curve.move_to(self.p(x, y))
                } else {
                    curve.line_to(self.p(x, y))
                }
            }
            let ink = if rim { mix(ink, 0xfff8ef, 0.51) } else { ink };
            self.path(
                curve,
                color(ink),
                if rest {
                    0.87
                } else if rim {
                    0.57
                } else {
                    0.46
                },
            );
        }
        for i in 0..64 {
            let depth = scatter(shot.seed, 640 + i);
            let u = (scatter(shot.seed, 1160 + i) + (0.042 + 0.10 * depth) * t).fract();
            let [x, y] = at(u, depth * 2. - 1.);
            let falloff = (u * (1. - u) * 12.).min(1.);
            let radius = thin * (0.65 + depth * 1.36 + voice * 0.62);
            let ink = color(mix(dyes[i as usize % 6], 0xfffcf2, 0.57));
            self.disc([x, y], radius, ink, falloff * 0.93);
            if i % 13 == 0 {
                self.ray([x, y], radius * (3.1 + 2.8 * bass), ink, falloff * 0.84);
            }
        }
    }

    // Wind carries bands of broken colour at different depths. Keep the
    // light, the cloud streaks and the flock in phase across camera cuts.
    pub(super) fn sky(&mut self, f: Frame, dyes: [u32; 6]) {
        let (w, h) = (self.w, self.h);
        let (bass, voice) = self.energy();
        let seed = f.shot.seed;
        let t = f.shot.time;
        let phase = scatter(seed, 23) * TAU;
        let sun = t * 0.26 + phase;
        let dusk = (1. + sun.cos()) * 0.5;
        let rest = f.shot.size == ShotSize::Rest;
        let x = w * (0.5 + 0.274 * (sun * 0.53).cos());
        let y = h * (0.184 + 0.276 * dusk);
        let r = w.min(h) * (if rest { 0.091 } else { 0.054 }) * (1. + 0.063 * bass);
        let light = color(mix(0xfff9ce, 0xff995d, dusk));
        let veil = color(mix(dyes[5], 0x675283, 0.8));
        self.window.paint_quad(gpui::fill(
            Bounds::new(self.origin, size(px(w), px(h))),
            gradient(
                180.,
                stop(veil.opacity(0.03 + 0.37 * dusk), 0.),
                stop(light.opacity(0.08 + 0.23 * dusk), 0.66),
            ),
        ));
        for i in (1..=11).rev() {
            self.disc(
                [x, y],
                r * (1. + i as f32 * 0.235),
                light,
                0.065 + 0.013 * voice,
            );
        }
        // A broken, knife-painted edge to the sun.
        for j in 0..4 {
            let mut marks = PathBuilder::stroke(px((r * 0.085).max(1.)));
            for k in 0..22 {
                let i = j + 4 * k;
                let v = (i as f32 + 0.5) / 44. - 1.;
                let len = (1. - v * v).sqrt() * r;
                let dx = r * (scatter(seed, 823 + i) - 0.5) * 0.21;
                let yy = y + v * r;
                marks.move_to(self.p(x - len + dx, yy));
                marks.line_to(self.p(x + len + dx, yy - 0.035 * r));
            }
            self.path(marks, if j == 1 { light } else { color(0xfff8cd) }, 0.88);
        }
        for k in 0..6 {
            let mut clouds = PathBuilder::stroke(px(h * (0.0026 + 0.0012 * k as f32)));
            let speed = 0.013 + 0.005 * k as f32;
            for i in 0..48 {
                let id = 640 + k * 48 + i;
                let u = (scatter(seed, id) + t * speed).fract();
                let cx = (1.24 * u - 0.12) * w;
                let cy = h
                    * (0.078
                        + 0.071 * k as f32
                        + 0.057 * (u * 9. + phase).sin()
                        + 0.056 * scatter(seed, id + 790));
                let len = w * (0.007 + 0.05 * scatter(seed, id + 1680));
                clouds.move_to(self.p(cx - len, cy));
                clouds.line_to(self.p(cx + len, cy - len * 0.081));
            }
            let pigment = [0xfff2cf, 0xeec0b8, 0xe6d8f9, 0xffffdc, 0xf5b482, 0xfbf1ed][k as usize];
            self.path(clouds, color(pigment), 0.19 + 0.16 * dusk);
        }
        let heading = if scatter(seed, 673) > 0.5 { 1. } else { -1. };
        let pos = (t * 0.085 + scatter(seed, 776)).fract();
        for k in 0..8 {
            let v = scatter(seed, 260 + k);
            let u = pos * 1.58 - 0.17 - k as f32 * 0.031;
            let x = w * (0.5 + (u - 0.5) * heading);
            let y = h * (0.19 + 0.093 * (u * 5. + phase).sin() + v * 0.10);
            let span = (0.009 + 0.016 * v) * w.min(h);
            let flap = (t * 6.2 + v * 12.6).sin() * 0.43 + 0.27;
            let mut wings = PathBuilder::fill();
            for dir in [-1., 1.] {
                let tip = self.p(x + dir * span, y - flap * span);
                wings.move_to(self.p(x, y + 0.14 * span));
                wings.curve_to(tip, self.p(x + dir * span * 0.34, y - span * (0.39 + flap)));
                wings.curve_to(
                    self.p(x, y + 0.14 * span),
                    self.p(x + dir * span * 0.41, y - span * (0.06 + flap)),
                );
                wings.close();
            }
            self.path(wings, color(0x34354e), if rest { 0.83 } else { 0.61 });
        }
    }

    pub(super) fn dust(&mut self, f: Frame, beam: f32) {
        let (w, h) = (self.w, self.h);
        let t = f.shot.time;
        let (bass, voice) = self.energy();
        let s = f.shot.side;
        for k in 0..72 {
            let d = scatter(f.shot.seed, 220 + k);
            let z = scatter(f.shot.seed, 116 + k);
            let v = (scatter(f.shot.seed, 310 + k) + t * (0.021 + 0.051 * d)).fract();
            let x = beam - s * h * (v - 0.5) * 0.52
                + w * ((z - 0.5) * 0.18 + 0.019 * (1.32 * t + z * 23.).sin());
            let opacity = (v * (1. - v) * 9.).min(1.) * (0.39 + 0.41 * voice);
            let r = 0.64 + h * 0.003 * d * d * (1. + bass);
            self.disc(
                [x, v * h],
                r,
                color(if k % 3 == 0 { 0x996431 } else { 0xfffcec }),
                opacity,
            );
        }
    }
}

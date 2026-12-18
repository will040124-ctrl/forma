//! Single source for painted positions, click regions and the shader's light source.
use super::{Letter, LyricDisplay, LyricStyle, Piece, Rect, director::Frame, timing::Accent};

pub(super) struct Pose {
    pub center: [f32; 2],
    pub angle: f32,
    pub scale: [f32; 2],
    pub opacity: f32,
    pub age: f32,
}

impl Pose {
    pub fn at(piece: &Piece, g: &Letter, frame: Frame, display: LyricDisplay, time: f64) -> Self {
        let animated = display.word_reveal && !display.visual.reduced(display.reduced);
        let opacity = if animated { g.enter(time) } else { 1. };
        let age = if animated {
            (time - g.start).max(0.) as f32
        } else {
            8.
        };
        let amplitude = display.visual.amplitude(display.reduced);
        let wait = (1. - opacity) * amplitude;
        let base = piece.place.font;
        let em = base * frame.zoom * g.art.scale;
        let tilt = piece.place.angle;
        let (s, c) = tilt.sin_cos();
        let [cx, cy] = piece.place.area.center();
        let y = base * g.art.rise;
        let [mut x, mut y] = frame.point(cx + g.x * c - y * s, cy + g.x * s + y * c);
        let mut angle = tilt + g.art.turn;
        let mut scale = [frame.zoom; 2];
        let side = if g.art.rise < 0. || (g.art.rise == 0. && piece.ordinal % 2 == 0) {
            -1.
        } else {
            1.
        };
        let kind = frame.take.map_or(0, |t| t.kind);
        #[cfg(feature = "cinema-preview")]
        let entry = frame.take.and_then(|take| take.entry);
        match display.style {
            #[cfg(feature = "cinema-preview")]
            _ if entry.is_some() => {
                let entry = entry.unwrap();
                let [dx, dy] = if piece.ordinal == 0 {
                    let shift = if animated {
                        entry.recede * amplitude
                    } else {
                        entry.recede
                    };
                    let k = 1. - 0.20 * shift;
                    x -= g.x * frame.zoom * (1. - k);
                    y -= em * 0.084 * shift;
                    scale = [frame.zoom * k; 2];
                    entry.first
                } else {
                    entry.second
                };
                x += em * dx * wait;
                y += em * dy * wait;
            }
            LyricStyle::Roma => {
                x -= em * 0.044 * wait;
                y += em * 0.086 * wait;
            }
            LyricStyle::Mad => {
                let lead = g.art.accent != Accent::None;
                match kind {
                    9 => {
                        y += em * 0.234 * wait;
                        scale = [frame.zoom * (1. - 0.14 * wait); 2];
                    }
                    4 | 6 => {
                        y += em * (0.12 * wait);
                        x -= em * 0.045 * wait;
                    }
                    8 => {
                        let settle = 1. + 0.16 * wait;
                        scale = [frame.zoom * settle; 2];
                        y += em * 0.26 * wait;
                    }
                    _ => {
                        // A quick lateral snap gives way to a damped rebound.
                        // Use only track time, so dragging into a hit reproduces it.
                        let recoil = (age * 23.).sin() * (-age * 11.).exp() * amplitude;
                        let force = if kind == 7 { 1. } else { 0.7 };
                        let slip = (wait + recoil * 0.18) * force;
                        let stretch = if lead {
                            0.52 * wait + 0.116 * recoil
                        } else {
                            0.05 * recoil
                        };
                        angle += side * 0.154 * slip;
                        scale = [
                            frame.zoom * (1. + stretch - 0.25 * slip),
                            frame.zoom * (1. + stretch + 0.156 * slip),
                        ];
                        x += side * em * 0.46 * slip;
                        y -= em * 0.158 * slip;
                    }
                }
            }
            LyricStyle::Coast if frame.take.is_some_and(|t| t.carriage == 0.) => {
                x -= em * wait * 0.075;
                y += em * wait * 0.115;
            }
            LyricStyle::Album => {
                let bounce = (age * 20.).sin() * (-age * 8.).exp() * amplitude;
                let k = frame.zoom * (1. + 0.114 * bounce + 0.247 * wait);
                scale = [k; 2];
                angle += side * 0.20 * wait;
                x += side * em * wait * 0.22;
                y += em * wait * 0.17;
            }
            LyricStyle::Monet => {
                let phase = if animated {
                    frame.shot.time * 0.72 + 0.006 * x
                } else {
                    0.
                };
                x -= em * (0.105 * wait + 0.014 * phase.sin() * amplitude);
                y += em * 0.057 * wait;
                angle -= 0.055 * wait;
                scale = [frame.zoom * (1. - 0.053 * wait); 2];
            }
            _ => {}
        }
        // Keep the written phrase at rest. The current note catches
        // a single swell of water or the rising edge of a vaulted arch.
        // Hit targets go through this exact same transform.
        if animated && matches!(display.style, LyricStyle::Coast | LyricStyle::Roma) {
            let light = Lilt::at(g.start, g.end, time);
            let lift = light.arch * amplitude * opacity;
            let wide = (g.width / base.max(1.)).max(1.);
            let vertical = piece.place.angle.sin().abs() > 0.5;
            let water = display.style == LyricStyle::Coast;
            let delta = em * lift * if water { 0.059 } else { 0.044 };
            x += delta * s;
            y -= delta * c;
            if !vertical && water {
                angle += 0.027 * lift * (light.u * 2. - 1.) / wide;
            }
            let swell = 1. + lift * (if water { 0.019 } else { 0.033 }) / wide;
            scale = [scale[0] * swell, scale[1] * swell];
        }
        Self {
            center: [x, y],
            angle,
            scale,
            opacity,
            age,
        }
    }

    pub fn target(&self, piece: &Piece, g: &Letter, frame: Frame, w: f32) -> Option<Rect> {
        let [x, y] = self.center;
        let (s, c) = self.angle.sin_cos();
        let em = piece.place.font * g.art.scale;
        let width = (g.width * c.abs()).max(em * 0.38) * self.scale[0];
        let height = (em + (g.width - em).max(0.) * s.abs()) * self.scale[1];
        let left = (x - width * 0.5).max(0.);
        let top = (y - height * 0.5).max(frame.top);
        let right = (x + width * 0.5).min(w);
        let bottom = (y + height * 0.5).min(frame.bottom);
        (right > left && bottom > top && self.opacity > 0.10).then_some(Rect {
            x: left,
            y: top,
            w: right - left,
            h: bottom - top,
        })
    }
}

/// Decode a word from song time. A held note must stay illuminated until
/// its actual end. A small overlap joins successive letters optically.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Lilt {
    pub u: f32,
    pub arch: f32,
    pub power: f32,
}

impl Lilt {
    pub fn at(start: f64, end: f64, now: f64) -> Self {
        let smooth = |u: f32| {
            let u = u.clamp(0., 1.);
            u * u * (3. - 2. * u)
        };
        let span = ((end - start) as f32).max(0.09);
        let elapsed = (now - start) as f32;
        let u = (elapsed / span).clamp(0., 1.);
        let envelope = smooth((elapsed + 0.036) / (span * 0.29).clamp(0.07, 0.17))
            * (1. - smooth((elapsed - span) / (span * 0.33).clamp(0.12, 0.31)));
        let arch = (std::f32::consts::PI * u).sin().max(0.);
        Self {
            u: 0.50 * (smooth(u) + u),
            arch: arch * arch * smooth(span / 0.26),
            power: envelope * (0.78 + 0.22 * arch),
        }
    }
}

// Blend positions on the *same* baseline, over a narrow musical overlap.
// Never sweep across the whole screen between unrelated lines or singers.
fn film_light(
    pieces: &[Piece],
    frame: Frame,
    display: LyricDisplay,
    time: f64,
    w: f32,
    h: f32,
) -> [f32; 4] {
    let mut best = [0.; 4];
    for piece in pieces {
        let (mut sum, mut peak, mut point) = (0., 0.0_f32, [0.; 3]);
        for g in piece.letters() {
            if time < g.start - 0.036 || time > (g.start + 0.09).max(g.end) + 0.31 {
                continue;
            }
            let lilt = Lilt::at(g.start, g.end, time);
            let pose = Pose::at(piece, g, frame, display, time);
            let gain = if g.art.accent == Accent::None {
                0.84
            } else {
                1.0
            };
            let power = lilt.power * pose.opacity * gain;
            let advance = g.width * pose.scale[0] * (lilt.u - 0.5) * 0.84;
            let (s, c) = pose.angle.sin_cos();
            let em = piece.place.font * g.art.scale * pose.scale[1];
            let k = power * power;
            point[0] += (pose.center[0] + advance * c) * k;
            point[1] += (pose.center[1] + advance * s) * k;
            point[2] += em * k;
            sum += k;
            peak = peak.max(power);
        }
        if sum > 0.00001 && peak > best[3] {
            let x = point[0] / (sum * w);
            let x = if frame.take.is_some_and(|t| t.flip) {
                1. - x
            } else {
                x
            };
            best = [
                x,
                point[1] / (sum * h),
                (point[2] / (sum * h)).min(0.63),
                peak,
            ];
        }
    }
    best[3] *= frame.shot.vocal * display.visual.amplitude(display.reduced);
    best
}

/// Centre, size in viewport heights and emphasis. Print-based scenes
/// retain the leading note and counterform sign as a discrete stamp.
pub(super) fn light_source(
    pieces: &[Piece],
    frame: Frame,
    display: LyricDisplay,
    time: f64,
    w: f32,
    h: f32,
) -> [f32; 4] {
    if display.visual.reduced(display.reduced)
        || !display.word_reveal
        || frame.shot.vocal < 0.01
        || w < 1.
        || h < 1.
    {
        return [0.; 4];
    }
    if matches!(display.style, LyricStyle::Coast | LyricStyle::Roma) {
        return film_light(pieces, frame, display, time, w, h);
    }
    let Some((p, g)) = pieces
        .iter()
        .flat_map(|p| p.letters().iter().map(move |g| (p, g)))
        .filter(|(_, g)| g.start <= time)
        .max_by(|a, b| a.1.start.total_cmp(&b.1.start))
    else {
        return [0.; 4];
    };
    let pose = Pose::at(p, g, frame, display, time);
    let length = (g.end - g.start).clamp(0.2, 1.6) as f32;
    let tail = (1. - (pose.age - length * 0.44).max(0.) / (0.33 + length * 0.22)).clamp(0., 1.);
    let punch = if g.art.accent == Accent::None {
        0.49
    } else {
        1.
    };
    let x = pose.center[0] / w;
    let x = if frame.take.is_some_and(|t| t.flip) {
        1. - x
    } else {
        x
    };
    // The sign encodes a circular counterform only for the MAD print.
    let em = (p.place.font * g.art.scale * frame.zoom / h).min(0.63);
    let ring = display.style == LyricStyle::Mad && g.art.accent == Accent::Halo;
    [
        x,
        pose.center[1] / h,
        if ring { -em } else { em },
        punch * pose.opacity * tail * frame.shot.vocal,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_light_traverses_the_real_duration_and_can_be_scrubbed() {
        for end in [4.0, 4.015, 4.31, 7.65, 13.2] {
            let at = |t| Lilt::at(4., end, t);
            let held = at((4. + end) * 0.5);
            assert!(at(3.9).power == 0. && at(end + 0.44).power == 0.);
            let mut last = 0.;
            for step in 0..500 {
                let frame = at(3.8 + step as f64 * 0.026);
                assert!(frame.u >= last && frame.u <= 1.);
                assert!((0.0..=1.0).contains(&frame.power));
                last = frame.u;
            }
            assert_eq!(at((4. + end) * 0.5), held);
            if end > 5. {
                assert!(at(end - 0.05).power > 0.75);
                assert!((held.u - 0.5).abs() < 0.001);
            }
        }
    }
}

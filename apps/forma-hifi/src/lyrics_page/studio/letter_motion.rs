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
        let animated = display.word_reveal && !display.reduced;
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
        match display.style {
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

/// Centre, size in viewport heights and emphasis. Only the most recent note
/// excites the scenery. Fade the tail and leave instrumental negative space.
pub(super) fn light_source(
    pieces: &[Piece],
    frame: Frame,
    display: LyricDisplay,
    time: f64,
    w: f32,
    h: f32,
) -> [f32; 4] {
    if display.reduced || !display.word_reveal || frame.shot.vocal < 0.01 {
        return [0.; 4];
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

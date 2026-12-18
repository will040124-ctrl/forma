//! Intersect one projected cluster with the foreground in morningLocal / romanFilm.
//! Coordinates are in the same viewport as the shader, independent of device scale.
use super::{LyricStyle, Rect, Take};

const AR: f32 = 1672. / 941.;

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ease(t: f32) -> f32 {
    let u = t.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

#[derive(Clone, Copy)]
struct Pool {
    x: f32,
    y: f32,
    rx: f32,
    ry: f32,
    tunnel: bool,
}
impl Pool {
    fn contains(self, x: f32, y: f32) -> bool {
        let dx = (x - self.x) / self.rx;
        let dy = (y - self.y) / self.ry;
        (!self.tunnel || dy < 0.5) && dx * dx + dy * dy < 1.
    }
}

// Compute the projected rim once per glyph. For the stair rack both lenses
// see one pool of sunlight, even if their source seconds do not coincide.
fn pool(roma: bool, id: u8, phase: f32, t: f32, aspect: f32, rack: f32, next: f32) -> Option<Pool> {
    let (x, y, rx, ry) = match (roma, id) {
        (false, 2) => {
            let d = (97.1 - (t - 14.72) * 9.45).max(0.5);
            let r = 3.66 / d;
            let shake = 0.0019 * (9.7 * t).sin() + 0.0006 * (32. * t).sin();
            (
                0.635 - 0.07 * phase,
                0.494 - 0.017 * phase - shake,
                r / aspect,
                r,
            )
        }
        (true, 4) => {
            let height = mix(0.536, 0.066, 1. - (1. - phase).max(0.).powf(2.32));
            let d = 0.095_f32;
            let r = d / (1. - height * (1. + d * d).sqrt()) / (AR / aspect).min(1.);
            (0.5, 0.47, r / aspect, r)
        }
        (true, 2 | 3) if t >= 13.15 => {
            let a = ease(phase);
            let close = if id == 3 { a } else { ease(next) };
            let pull = if id == 3 { 1. } else { rack };
            let wide = mix(0.885, 0.657, a);
            let narrow = mix(0.374, 0.274, close);
            let gx = (aspect / AR).min(1.);
            let gy = (AR / aspect).min(1.);
            let span = mix(wide, narrow, pull);
            let u = ease((phase - 0.04) / 0.903);
            let x = mix(0.462, 0.518, a).clamp(wide * gx * 0.5, 1. - wide * gx * 0.5);
            let y = mix(0.49, 0.641, a).clamp(wide * gy * 0.47, 1. - wide * gy * 0.53);
            let dx = mix(
                mix(0.761, 0.587, u) - x,
                0.051 * narrow * gx * (1. - close),
                pull,
            );
            let dy = mix(
                mix(0.475, 0.747, u) - y,
                -0.024 * narrow * gy * (1. - close),
                pull,
            );
            let oval = mix(1.44 - 0.207 * a, mix(1.18, 1., close), pull);
            let r = mix(0.081 - 0.027 * a, 0.054, pull);
            (
                0.5 + dx / (span * gx),
                0.47 + dy / (span * gy),
                r / (span * gx * AR),
                r / (span * gy * oval),
            )
        }
        _ => return None,
    };
    Some(Pool {
        x,
        y,
        rx,
        ry,
        tunnel: !roma,
    })
}

// None is a solid foreground surface; false and true mean light and dark ink.
fn sampler(style: LyricStyle, take: Take, w: f32, h: f32) -> impl Fn(f32, f32) -> Option<bool> {
    let roma = style == LyricStyle::Roma;
    let scene = take.scene;
    let [id, p, next, q] = scene.map_or([0.; 4], |s| s.shots);
    let [join, t, _, u] = scene.map_or([0.; 4], |s| s.lens);
    let (id, next) = (id as u8, next as u8);
    let aspect = w / h;
    let k = ease(join);
    let rack = roma && id == 2 && next == 3;
    let old_dark = take
        .inscription_light
        .unwrap_or_else(|| scene.map_or_else(|| roma && take.sunlit(), |s| s.dark_ink));
    let new_dark = if roma {
        matches!(next, 1 | 3)
    } else {
        next >= 4
    };
    let old = pool(
        roma,
        id,
        p,
        if rack { mix(t, u, k) } else { t },
        aspect,
        if rack { k } else { 0. },
        q,
    );
    let incoming = if join > 0. && !rack {
        pool(roma, next, q, u, aspect, 0., 0.)
    } else {
        None
    };
    move |x, y| {
        let (x, y) = (x / w, y / h);
        let after = if join <= 0. {
            false
        } else {
            let px = (x - 0.5) * aspect;
            let py = y - 0.5;
            match (roma, id) {
                (false, 0 | 1) => {
                    let d = x - 0.013 * y - 1.245 + 1.49 * k;
                    if d.abs() <= 0.075 {
                        return None;
                    }
                    d > 0.
                }
                (false, 2) => {
                    1.9 * k - (px - 0.065 * aspect).hypot(py + 0.02) * (1.79 / aspect).min(1.)
                        >= 0.38
                }
                (false, 3) => 1.5 * k + x - 0.19 * y - 1.104 >= 0.055,
                (false, 4) if next == 5 => k >= 0.535,
                (false, _) => {
                    mix(-0.26, 0.93, k) >= 0.51 * y + 0.13 * x + 0.028 * (9. * x + 3. * t).sin()
                }
                (true, 0) => {
                    let d = px - (0.5 * aspect + 0.228) * (1. - 2. * join);
                    if d.abs() <= 0.205 * (1. + 0.085 * py) - (1.8 / h).max(0.0025) {
                        return None;
                    }
                    d > 0.
                }
                (true, 1) => {
                    let bow =
                        0.146 * (4.8 * px - 2.4 * t).sin() + 0.043 * (9. * px - 2.5 * t).sin();
                    let fold = py - 0.139 * px - bow + mix(-1.241, 1.241, join);
                    if fold.abs() <= 0.242 {
                        return None;
                    }
                    fold > 0.
                }
                (true, 2) if rack => join >= 0.5,
                (true, 2) => mix(-0.3, 1.74, k) >= y + 0.44 * x,
                (true, 3) => join - 0.18 * px.hypot(py + 0.03) * (AR / aspect).min(1.) >= 0.4225,
                (true, _) => mix(-0.28, 1.34, k) >= px.hypot(py + 0.03) * (AR / aspect).min(1.),
            }
        };
        let dark = if after { new_dark } else { old_dark };
        let light = if after && !rack { incoming } else { old };
        Some(dark || light.is_some_and(|p| p.contains(x, y)))
    }
}

// Common case: the whole cluster needs just one stamp. At a boundary keep
// two small bitmaps on the stack, one per ink, shared by paint and hit tests.
const N: usize = 16;
type Rows = [u16; N];
fn mask(style: LyricStyle, take: Take, w: f32, h: f32, r: Rect) -> [Rows; 2] {
    let mut rows = [[0; N]; 2];
    if w <= 0. || h <= 0. || r.w <= 0. || r.h <= 0. {
        return rows;
    }
    let sample = sampler(style, take, w, h);
    let at = |x: f32, y: f32| sample(r.x + r.w * x, r.y + r.h * y);
    let mid = at(0.5, 0.5);
    let small = r.w < 0.18 * w.min(h) && r.h < 0.18 * h;
    let flat = take.scene.is_none_or(|s| {
        s.lens[0] <= 0.
            && if style == LyricStyle::Roma {
                s.shots[0] < 2.
            } else {
                s.shots[0] != 2.
            }
    });
    if flat
        || (small
            && [0., 0.5, 1.]
                .iter()
                .all(|&x| [0., 0.5, 1.].iter().all(|&y| at(x, y) == mid)))
    {
        if let Some(ink) = mid {
            rows[ink as usize] = [u16::MAX; N];
        }
        return rows;
    }
    let solid = take
        .scene
        .is_some_and(|s| s.lens[0] > 0. && s.shots[0] < 2.);
    for y in 0..N {
        for x in 0..N {
            if let Some(ink) = at((x as f32 + 0.5) / N as f32, (y as f32 + 0.5) / N as f32) {
                // Exclude boundary cells that straddle a physical occluder.
                // A colour change alone must never punch a hole in a target.
                if solid
                    && [x, x + 1].iter().any(|&i| {
                        [y, y + 1]
                            .iter()
                            .any(|&j| at(i as f32 / N as f32, j as f32 / N as f32).is_none())
                    })
                {
                    continue;
                }
                rows[ink as usize][y] |= 1 << x;
            }
        }
    }
    rows
}

fn band(r: Rect, x: usize, y: usize, end: usize, bottom: usize) -> Rect {
    let dx = r.w / N as f32;
    let dy = r.h / N as f32;
    Rect {
        x: r.x + dx * x as f32,
        y: r.y + dy * y as f32,
        w: dx * (end - x) as f32,
        h: dy * (bottom - y) as f32,
    }
}

pub(in crate::lyrics_page::studio) fn visit(
    style: LyricStyle,
    take: Take,
    w: f32,
    h: f32,
    rect: Rect,
    mut paint: impl FnMut(Rect, bool),
) {
    for (ink, mut bits) in mask(style, take, w, h, rect).into_iter().enumerate() {
        for y in 0..N {
            while bits[y] != 0 {
                let x = bits[y].trailing_zeros() as usize;
                let end = x + (bits[y] >> x).trailing_ones() as usize;
                let run = ((1u32 << end) - (1u32 << x)) as u16;
                let mut bottom = y;
                while bottom < N && bits[bottom] & run == run {
                    bits[bottom] &= !run;
                    bottom += 1;
                }
                paint(band(rect, x, y, end, bottom), ink != 0);
            }
        }
    }
}

pub(in crate::lyrics_page::studio) fn target(
    style: LyricStyle,
    take: Take,
    w: f32,
    h: f32,
    rect: Rect,
) -> Option<Rect> {
    let [a, b] = mask(style, take, w, h, rect);
    if (0..N).all(|i| a[i] | b[i] == u16::MAX) {
        return Some(rect);
    }
    let mut best = None;
    let mut area = N * N / 8;
    for y in 0..N {
        let mut visible = u16::MAX;
        for row in y..N {
            visible &= a[row] | b[row];
            if visible == 0 {
                break;
            }
            let mut bits = visible;
            while bits != 0 {
                let x = bits.trailing_zeros() as usize;
                let len = (bits >> x).trailing_ones() as usize;
                let cells = len * (row + 1 - y);
                if cells > area && len >= 3 && row + 1 - y >= 3 {
                    best = Some(band(rect, x, y, x + len, row + 1));
                    area = cells;
                }
                bits &= !(((1u32 << (x + len)) - (1u32 << x)) as u16);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::super::cinema::Sample;
    use super::*;
    use LyricStyle::{Coast, Roma};

    fn scene(id: u8, next: u8, join: f32, t: f32, u: f32) -> Take {
        Take {
            scene: Some(Sample {
                shots: [id as f32, 0.5, next as f32, 0.5],
                lens: [join, t, 0., u],
                title: [0.; 4],
                dark_ink: false,
            }),
            ..Default::default()
        }
    }
    fn rect(x: f32, y: f32, size: f32) -> Rect {
        Rect {
            x: x - size / 2.,
            y: y - size / 2.,
            w: size,
            h: size,
        }
    }

    #[test]
    fn closed_shutters_never_steal_playback_clicks() {
        for (style, id) in [(Coast, 0), (Coast, 1), (Roma, 0), (Roma, 1)] {
            let take = scene(id, 4, 0.5, 0., 0.);
            let r = rect(800., 450., 64.);
            visit(style, take, 1600., 900., r, |_, _| panic!("fully occluded"));
            assert!(target(style, take, 1600., 900., r).is_none());
        }
    }

    #[test]
    fn crossing_a_column_keeps_only_the_main_visible_fragment() {
        let take = scene(0, 1, 0.5, 0., 0.);
        let r = rect(1000., 450., 128.);
        let mut painted = Vec::new();
        visit(Roma, take, 1600., 900., r, |piece, dark| {
            assert!(dark && piece.x >= 980.);
            assert!(painted.iter().all(|&prev| !piece.overlaps(prev)));
            painted.push(piece);
        });
        let hit = target(Roma, take, 1600., 900., r).unwrap();
        assert!(hit.x >= 980. && hit.w >= 64. && hit.h == 128.);
        assert!(target(Roma, take, 1600., 900., rect(926., 450., 128.)).is_none());
    }

    #[test]
    fn dome_portal_and_steps_invert_only_the_illuminated_part() {
        for (style, id, t, x, y) in [
            (Roma, 4, 24., 0.5, 0.47),
            (Roma, 2, 15., 0.7, 0.555),
            (Coast, 2, 18., 0.6, 0.4855),
        ] {
            let at = sampler(style, scene(id, 0, 0., t, 0.), 1600., 900.);
            assert_eq!(at(x * 1600., y * 900.), Some(true), "{id} at {t}");
            assert_eq!(at(160., 90.), Some(false));
        }
        let r = rect(800., 423., 320.);
        let take = scene(4, 0, 0., 24., 0.);
        let mut areas = [0.; 2];
        visit(Roma, take, 1600., 900., r, |p, dark| {
            areas[dark as usize] += p.w * p.h
        });
        assert!(areas[0] > 0. && areas[1] > 0.);
        assert_eq!(areas[0] + areas[1], r.w * r.h);
        assert_eq!(target(Roma, take, 1600., 900., r).unwrap().w, r.w);
    }

    #[test]
    fn arbitrary_edits_reach_the_incoming_source_clock() {
        for (style, n) in [(Coast, 6), (Roma, 5)] {
            for current in 0..n {
                for next in 0..n {
                    let dark = if style == Roma {
                        matches!(next, 1 | 3)
                    } else {
                        next >= 4
                    };
                    let end = sampler(style, scene(current, next, 1., 1., 21.), 1600., 900.);
                    let mut start = scene(next, 0, 0., 21., 0.);
                    start.inscription_light = Some(dark);
                    let first = sampler(style, start, 1600., 900.);
                    for (x, y) in [(0., 0.), (1., 1.), (0.5, 0.47), (0.60, 0.485)] {
                        let (x, y) = (x * 1600., y * 900.);
                        assert_eq!(end(x, y), first(x, y), "{style:?} {current}->{next}");
                    }
                }
            }
        }
    }
}

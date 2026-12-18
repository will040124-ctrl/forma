//! Follow the contours of the actual shaped glyphs. Keep letters of a
//! ligature in their original run and defer unmatched faces to the platform.
use super::*;
use std::{cell::RefCell, collections::HashMap};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

#[derive(Default)]
struct Tracing {
    paths: Vec<Vec<Pt>>,
    length: f32,
    scale: f32,
}

fn dist(a: Pt, b: Pt) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
impl Tracing {
    fn point(&self, x: f32, y: f32) -> Pt {
        [x * self.scale, -y * self.scale]
    }
    fn push(&mut self, p: Pt) {
        let last = self.paths.last_mut().unwrap();
        let len = dist(*last.last().unwrap(), p);
        if len > 0.00002 {
            self.length += len;
            last.push(p);
        }
    }
    fn end(&self) -> Pt {
        *self.paths.last().unwrap().last().unwrap()
    }
}
impl OutlineBuilder for Tracing {
    fn move_to(&mut self, x: f32, y: f32) {
        self.paths.push(vec![self.point(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(self.point(x, y));
    }
    fn quad_to(&mut self, x: f32, y: f32, u: f32, v: f32) {
        let (a, c, b) = (self.end(), self.point(x, y), self.point(u, v));
        let n = ((dist(c, between(a, b, 0.5)) * 110.).sqrt().ceil() as usize).clamp(2, 14);
        for j in 1..=n {
            let t = j as f32 / n as f32;
            self.push(between(between(a, c, t), between(c, b, t), t));
        }
    }
    fn curve_to(&mut self, x: f32, y: f32, u: f32, v: f32, bx: f32, by: f32) {
        let (a, c, d, b) = (
            self.end(),
            self.point(x, y),
            self.point(u, v),
            self.point(bx, by),
        );
        for j in 1..=12 {
            let t = j as f32 / 12.;
            let mid = between(c, d, t);
            self.push(between(
                between(between(a, c, t), mid, t),
                between(mid, between(d, b, t), t),
                t,
            ));
        }
    }
    fn close(&mut self) {
        self.push(self.paths.last().unwrap()[0]);
    }
}

type Traces = HashMap<(char, u16), Option<Rc<Tracing>>>;
thread_local! {static TRACES: RefCell<Traces> = RefCell::new(HashMap::new());}
fn faces() -> &'static [Face<'static>] {
    static FACES: OnceLock<Vec<Face<'static>>> = OnceLock::new();
    FACES.get_or_init(|| {
        fonts::BUNDLED
            .iter()
            .rev()
            .filter_map(|b| Face::parse(b, 0).ok())
            .collect()
    })
}
fn glyph(c: char, id: GlyphId) -> Option<Rc<Tracing>> {
    TRACES.with(|data| {
        let mut cache = data.borrow_mut();
        if cache.len() >= 1536 {
            cache.clear();
        }
        cache
            .entry((c, id.0))
            .or_insert_with(|| {
                let face = faces()
                    .iter()
                    .find(|face| face.glyph_index(c) == Some(id))?;
                let mut path = Tracing {
                    scale: 1. / face.units_per_em() as f32,
                    ..Default::default()
                };
                face.outline_glyph(id, &mut path)?;
                (path.length > 0.).then(|| Rc::new(path))
            })
            .clone()
    })
}

fn contours(g: &Letter) -> Option<Vec<(Pt, Rc<Tracing>)>> {
    let layout = &g.shape.unwrapped_layout;
    let raster = f32::from(layout.font_size);
    let ox = -0.5 * f32::from(layout.width);
    let oy = 0.5 * (f32::from(layout.ascent) - f32::from(layout.descent));
    let mut result = Vec::new();
    for run in &layout.runs {
        for item in &run.glyphs {
            let c = g.shape.text.get(item.index..)?.chars().next()?;
            if c.is_whitespace() {
                continue;
            }
            if item.is_emoji {
                return None;
            }
            let origin = [
                (ox + f32::from(item.position.x)) / raster,
                (oy + f32::from(item.position.y)) / raster,
            ];
            result.push((origin, glyph(c, GlyphId(item.id.0.try_into().ok()?))?));
        }
    }
    (!result.is_empty()).then_some(result)
}

// Intersect diagonal strokes with every contour in one pass per hatch,
// alternating between ink and paper at each crossing. Counters remain open.
fn hatch(trace: &Tracing, pitch: f32, slope: f32, mut segment: impl FnMut(Pt, Pt)) {
    let mut cuts = Vec::new();
    let mut axis = -1.66;
    while axis < 1.66 {
        cuts.clear();
        for path in &trace.paths {
            for pair in path.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let u = a[1] + a[0] * slope;
                let v = b[1] + b[0] * slope;
                if (u > axis) != (v > axis) {
                    cuts.push(between(a, b, (axis - u) / (v - u)));
                }
            }
        }
        cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for pair in cuts.chunks_exact(2) {
            segment(pair[0], pair[1]);
        }
        axis += pitch;
    }
}

impl Canvas<'_> {
    pub(super) fn plot(
        &mut self,
        g: &Letter,
        p: &Printed,
        color: Hsla,
        accent: Hsla,
        detail: f32,
        subject: u8,
    ) -> bool {
        let Some(paths) = contours(g) else {
            return false;
        };
        let em = p.em;
        // A split nib deposits more pigment on a downstroke than a
        // hairline. Keep weights in device-independent pixels, with a
        // narrow, stable second pass along the dark side of the stroke.
        let alpha = detail * p.alpha;
        let width = (em * if p.mark.stamp { 0.0186 } else { 0.0172 }).clamp(1.12, 2.94);
        let mut down = PathBuilder::stroke(px((width * 0.68).max(0.67)));
        let shade = if p.mark.stamp {
            ramp((em - 46.) / 35.)
        } else {
            p.heat * ramp((em - 50.) / 48.) * 0.68
        };
        let mut deposited = false;
        let mut hatched = false;
        let mut draft = PathBuilder::stroke(px((width * 0.81).max(0.97)));
        let mut ink = PathBuilder::stroke(px(width));
        let mut ruling = PathBuilder::stroke(px((width * 0.47).max(0.64)));
        let mut left = paths.iter().map(|(_, t)| t.length).sum::<f32>() * p.late;
        for (origin, trace) in paths {
            let point = |a: Pt| {
                let [x, y] = add(p.center, rot(mul(add(a, origin), em), p.angle));
                self.p(x, y)
            };
            let fraction = (left / trace.length).clamp(0., 1.);
            for path in &trace.paths {
                if path.len() < 2 {
                    continue;
                }
                if p.late < 1. {
                    draft.move_to(point(path[0]));
                    for &pt in &path[1..] {
                        draft.line_to(point(pt));
                    }
                }
                if left <= 0. {
                    continue;
                }
                ink.move_to(point(path[0]));
                for ab in path.windows(2) {
                    let step = dist(ab[0], ab[1]);
                    let b = between(ab[0], ab[1], (left / step).min(1.));
                    ink.line_to(point(b));
                    // Only one contour of a stem picks up the dry edge.
                    // Never shift endpoints in response to the clock.
                    let dy = ab[1][1] - ab[0][1];
                    let dx = ab[1][0] - ab[0][0];
                    if (dy + 0.48 * dx) > 0.57 * step && step > 0.004 {
                        let off = [width * 0.65 / em, width * 0.12 / em];
                        down.move_to(point(add(ab[0], off)));
                        down.line_to(point(add(b, off)));
                        deposited = true;
                    }
                    left -= step;
                    if left <= 0. {
                        break;
                    }
                }
            }
            if shade > 0. && fraction > 0. {
                // Station windows pick up a lower-right section. On the
                // viaduct the hatch opens in the opposite direction. The
                // pitch is attached to the glyph, so zooms never swim.
                let slope = if subject == 4 { -0.62 } else { 0.92 };
                hatch(&trace, 0.032, slope, |a, b| {
                    let intact = dist(a, b) > 0.024;
                    let along = if subject == 4 { 1. - a[0] } else { a[0] };
                    let lower = (a[1] + b[1]) * 0.5 + 0.44 * along;
                    let reveal = ramp((fraction * 1.21 - along) * 4.);
                    if intact && lower > -0.043 && reveal > 0.001 {
                        ruling.move_to(point(between(a, b, 0.085)));
                        ruling.line_to(point(between(a, b, 0.085 + 0.83 * reveal)));
                        hatched = true;
                    }
                });
            }
        }
        if p.late < 1. {
            self.path(
                draft,
                color,
                0.79 * alpha * (1. - ramp((p.late - 0.92) / 0.08)),
            );
        }
        if hatched {
            self.path(ruling, accent, 0.79 * alpha * shade);
        }
        if p.late > 0. {
            self.path(ink, color, alpha);
        }
        if deposited {
            self.path(down, color, alpha * (0.46 + 0.36 * p.heat));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outlines_preserve_holes_in_multiple_scripts() {
        for c in ['站', 'あ', '달', 'A', 'ж'] {
            let id = faces().iter().find_map(|face| face.glyph_index(c)).unwrap();
            let t = glyph(c, id).unwrap();
            assert!(t.length > 0.3);
            assert!(
                t.paths
                    .iter()
                    .all(|path| dist(path[0], *path.last().unwrap()) < 0.001)
            );
            let mut ink = 0.;
            hatch(&t, 0.035, 0.92, |a, b| ink += dist(a, b));
            assert!(ink > 0.);
        }
        assert!(glyph('站', GlyphId(0)).is_none());
    }

    #[test]
    fn engraving_leaves_the_counter_clear_in_both_directions() {
        let square = |a: f32, b: f32| vec![[a, a], [a, b], [b, b], [b, a], [a, a]];
        let trace = Tracing {
            paths: vec![square(0., 1.), square(0.19, 0.81)],
            ..Tracing::default()
        };
        for slope in [-0.62, 0.92] {
            let mut marks = 0;
            hatch(&trace, 0.032, slope, |a, b| {
                for i in 1..10 {
                    let [x, y] = between(a, b, i as f32 / 10.);
                    assert!(!(0.191 < x && x < 0.809 && 0.191 < y && y < 0.809));
                }
                marks += 1;
            });
            assert!(marks > 20);
        }
    }
}

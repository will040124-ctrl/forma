//! Two-pass printing, using the same moving edge as the D3D star chart.
//! Paper slips are attached to measured baselines, not screen rectangles.
use super::*;
use crate::lyric_backdrop::pigment::mix;
use crate::visual::wcag_contrast_ratio;

/// Give the two inks a common density range so both the ground and the
/// emissive stars can use them. Neutral sleeves get a restrained split tone.
pub(super) fn palette(cover: [u32; 6]) -> Pigments {
    let paints = Pigments::from_cover(cover);
    let dye = |h: f32, s: f32, l: f32| {
        let v: gpui::Rgba = gpui::hsla(h.rem_euclid(1.), s, l, 1.).into();
        ((v.r * 255.) as u32) << 16 | ((v.g * 255.) as u32) << 8 | (v.b * 255.) as u32
    };
    let mut root = Hsla::from(rgb(paints.field));
    let other = Hsla::from(rgb(paints.spot));
    let chroma = |p: Hsla| p.s * (1. - (2. * p.l - 1.).abs());
    let neutral = |p: Hsla| chroma(p) < 0.045;
    // A muted sepia jacket still has a hue. Search past a neutral border
    // before assigning the night palette of a monochrome cover.
    if neutral(root) {
        for color in cover {
            let q = Hsla::from(rgb(color));
            if chroma(q) > chroma(root) {
                root = q;
            }
        }
    }
    let mono = neutral(root);
    let hue = if mono { 0.605 - root.l * 0.058 } else { root.h };
    let sat = if mono { 0.38 } else { root.s.clamp(0.56, 0.83) };
    let field = dye(hue, sat, 0.51);
    let separation = (hue - other.h).abs();
    let spot = if !neutral(other) && separation.min(1. - separation) >= 0.17 {
        dye(other.h, other.s.clamp(0.60, 0.91), 0.54)
    } else {
        dye(hue + 0.485, if mono { 0.61 } else { 0.86 }, 0.56)
    };
    Pigments {
        ink: mix(0x040610, field, 0.119),
        paper: mix(0xfffcf2, field, 0.148),
        field,
        spot,
    }
}

/// Reserve contrast for the local halo under the current syllable. Compute
/// one pair of inks per pass, never a colour solve per glyph.
struct Print {
    day: [u32; 2],
    night: [u32; 2],
}

impl Print {
    fn new(p: Pigments) -> Self {
        let tint = |color, ground, edge, target| {
            let mut c = color;
            for _ in 0..12 {
                if wcag_contrast_ratio(c, ground) >= target {
                    break;
                }
                c = mix(c, edge, 0.16);
            }
            c
        };
        let hues = [p.field, p.spot];
        Self {
            day: hues.map(|c| tint(c, p.paper, p.ink, 5.8)),
            night: hues.map(|c| tint(c, p.ink, p.paper, 10.)),
        }
    }
}

fn clip_y(vertices: &[Pt], y: f32, above: bool) -> Vec<Pt> {
    let mut result = Vec::with_capacity(vertices.len() + 2);
    let Some(mut a) = vertices.last().copied() else {
        return result;
    };
    for &b in vertices {
        let inside = |p: Pt| if above { p[1] <= y } else { p[1] >= y };
        if inside(a) != inside(b) {
            result.push(between(a, b, (y - a[1]) / (b[1] - a[1])));
        }
        if inside(b) {
            result.push(b);
        }
        a = b;
    }
    result
}

impl Canvas<'_> {
    fn paper_strip(&mut self, run: &Line, top: f32, bottom: f32, p: Pigments, print: &Print) {
        let half = run.band;
        let d = add(run.b, mul(run.a, -1.));
        let unit = mul(d, 1. / d[0].hypot(d[1]).max(0.1));
        let n = [-unit[1], unit[0]];
        let start = add(run.a, mul(unit, -half * 0.18));
        let end = add(run.b, mul(unit, half * 0.19));
        let corner =
            |base: Pt, x: f32, y: f32| add(base, add(mul(unit, x * half), mul(n, y * half)));
        // A folded corner and an offset, thinner second impression.
        let mut fill = |pts: &[Pt], ink: u32, alpha: f32| {
            let poly = clip_y(&clip_y(pts, top, false), bottom, true);
            if poly.len() < 3 {
                return;
            }
            let mut path = PathBuilder::fill();
            path.move_to(self.p(poly[0][0], poly[0][1]));
            for p in &poly[1..] {
                path.line_to(self.p(p[0], p[1]));
            }
            path.close();
            self.path(path, rgb(ink).into(), alpha * run.alpha);
        };
        fill(
            &[
                corner(start, 0.10, 1.20),
                corner(start, 0.02, -0.70),
                corner(end, 0.11, -0.60),
                corner(end, 0.16, 1.12),
            ],
            p.ink,
            0.19,
        );
        let ink = if run.day {
            print.day[1]
        } else {
            print.night[1]
        };
        let fold = mix(ink, if run.day { p.paper } else { p.ink }, 0.41);
        fill(
            &[
                corner(start, -0.04, -1.),
                corner(end, 0., -1.),
                corner(end, 0.02, 0.58),
                corner(end, -0.42, 1.),
                corner(start, 0., 1.),
            ],
            ink,
            0.995,
        );
        fill(
            &[
                corner(end, -0.42, 1.),
                corner(end, -0.39, 0.55),
                corner(end, 0.02, 0.58),
            ],
            fold,
            0.92,
        );
        let pin = between(start, end, run.progress);
        fill(
            &[
                corner(start, 0., 1.02),
                corner(pin, 0., 1.02),
                corner(pin, 0., 1.08),
                corner(start, 0., 1.08),
            ],
            fold,
            0.88,
        );
    }

    pub(super) fn engrave(&mut self, view: &View) {
        let bounds = Bounds::new(self.origin, size(px(self.w), px(self.h)));
        let palette = palette(self.display.album);
        let print = Print::new(palette);
        let projected = reels::native::paint(
            self.window,
            bounds,
            self.display,
            view.take,
            self.display.song_id,
            palette,
        );
        if !projected {
            self.window.paint_quad(gpui::fill(bounds, rgb(palette.ink)));
        }
        let [w, _, top, body] = view.area;
        // Both inks meet on the exact same vertical edge as the shader.
        // A missing projector keeps the night palette legible on solid navy.
        let split = if projected {
            view.take.words[0] * w
        } else {
            0.
        };
        let inks = if split > w * 0.5 {
            print.day
        } else {
            print.night
        };
        let [line, accent] = inks.map(|c| Hsla::from(rgb(c)));
        let line_width = (self.h / 980.).clamp(0.65, 1.4);
        // Oversized offset impression on a chorus downbeat. Only a narrow
        // margin receives ink; the live lyric keeps the centre of the page.
        if split > 0. && !self.display.reduced {
            for p in view
                .words
                .iter()
                .filter(|p| p.mark.stamp && p.stamp_opacity > 0.001)
            {
                let (g, base) = view.letter(p);
                let k = body * 0.92 / base;
                let width = split.min(w * 0.31);
                let clip = ContentMask {
                    bounds: Bounds::new(self.p(0., top), size(px(width), px(body))),
                };
                self.impression(
                    g,
                    base,
                    [
                        0.03 * w + 0.048 * p.center[0],
                        top + body * 0.46 + p.center[1] * 0.075,
                    ],
                    p.angle - 0.21,
                    [k; 2],
                    rgb(print.day[1]).into(),
                    0.076 * p.stamp_opacity,
                    Some(clip),
                );
            }
        }
        for r in &view.rules {
            if r.band > 0. {
                self.paper_strip(r, top, top + body, palette, &print);
                continue;
            }
            let edge = if r.main { accent } else { line };
            let d = add(r.b, mul(r.a, -1.));
            let normal = mul([-d[1], d[0]], 0.009);
            let pin = between(r.a, r.b, r.progress);
            if [r.a, r.b].iter().any(|p| p[1] < top || p[1] > top + body) {
                continue;
            }
            self.rule(r.a, r.b, line_width, line, r.alpha * 0.19);
            self.rule(r.a, pin, line_width, edge, r.alpha * 0.69);
            for p in [r.a, r.b] {
                self.rule(
                    add(p, normal),
                    add(p, mul(normal, -1.)),
                    line_width,
                    edge,
                    r.alpha * 0.57,
                );
            }
            if r.progress > 0. && r.progress < 1. {
                self.disc(pin, line_width * 2.5, edge, r.alpha);
                self.disc(pin, line_width * 6., edge, r.alpha * 0.13);
            }
        }
        for p in &view.words {
            let (g, base) = view.letter(p);
            let k = p.em / base;
            let [x, y] = p.center;
            let reach = p.em * (p.mark.advance * 0.62 + 0.36);
            for (left, right, day) in [(0., split, true), (split, w, false)] {
                if left >= right || x + reach <= left || x - reach >= right {
                    continue;
                }
                let clip = ContentMask {
                    bounds: Bounds::new(self.p(left, top), size(px(right - left), px(body))),
                };
                let (neutral, warm) = if p.mark.backed {
                    if p.day {
                        (palette.paper, 0xffffff)
                    } else {
                        (palette.ink, mix(palette.ink, print.day[0], 0.36))
                    }
                } else {
                    match (day, p.mark.main) {
                        (true, true) => (palette.ink, print.day[1]),
                        (true, false) => (mix(palette.ink, print.day[0], 0.64), print.day[0]),
                        (false, true) => (palette.paper, print.night[1]),
                        (false, false) => {
                            (mix(palette.paper, print.night[0], 0.52), print.night[0])
                        }
                    }
                };
                let paper = Hsla::from(rgb(mix(neutral, warm, p.heat)));
                let glow = Hsla::from(rgb(warm));
                if p.heat > 0.01 {
                    self.impression(
                        g,
                        base,
                        [x + p.em * 0.027, y + p.em * 0.038],
                        p.angle,
                        [k * 1.021; 2],
                        glow,
                        p.heat * p.alpha * 0.19,
                        Some(clip),
                    );
                }
                if p.late > 0.04 && p.alpha > 0.08 {
                    for shift in [-1., 1.] {
                        self.impression(
                            g,
                            base,
                            [x + shift * p.em * 0.056 * p.late, y],
                            p.angle,
                            [k; 2],
                            glow,
                            p.alpha * p.late * 0.28,
                            Some(clip),
                        );
                    }
                }
                self.impression(
                    g,
                    base,
                    p.center,
                    p.angle,
                    [k; 2],
                    paper,
                    p.alpha * (1. - 0.14 * p.late),
                    Some(clip),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeve_hues_reach_the_ground_and_the_second_ink() {
        let warm = palette([0xff3527; 6]);
        let cool = palette([0x244cff; 6]);
        assert_ne!(warm.ink, cool.ink);
        assert_ne!(warm.paper, cool.paper);
        assert_ne!(warm.spot, cool.spot);
        let umber = palette([0x484236; 6]);
        assert!(umber.field >> 16 > (umber.field & 255));
        let faded = palette([0x999999, 0x696357, 0xaaaaaa, 0x888888, 0x777777, 0x777777]);
        assert!(faded.field >> 16 > (faded.field & 255));
        let duo = palette([0x244cff, 0xdf3255, 0xffffff, 0, 0, 0]);
        assert_eq!(cool.field, duo.field);
        assert!(duo.spot >> 16 > (duo.spot & 255));
    }

    #[test]
    fn printed_type_stays_legible_on_saturated_and_neutral_sleeves() {
        for color in [
            0, 0x808080, 0xffffff, 0xffff00, 0xff0000, 0xff00ff, 0x00ff00, 0x0000ff,
        ] {
            let p = palette([color; 6]);
            let print = Print::new(p);
            assert_ne!(p.field, p.spot);
            for i in 0..2 {
                assert!(wcag_contrast_ratio(p.paper, print.day[i]) >= 5.);
                assert!(wcag_contrast_ratio(p.ink, print.night[i]) >= 8.);
            }
            assert!(wcag_contrast_ratio(mix(p.ink, print.day[0], 0.36), print.night[1]) >= 4.5);
        }
    }
}

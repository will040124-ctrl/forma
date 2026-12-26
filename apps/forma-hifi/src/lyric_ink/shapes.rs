//! True glyph silhouettes for clusters without a recorded pen trajectory.
//! Shape once when the song is prepared. Sample the mask with the local brush
//! transform; the mask is never presented as a screen-space label.
use rustybuzz::{Face, UnicodeBuffer};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};
use tiny_skia::{FillRule, Mask, PathBuilder, Transform};
use ttf_parser::{GlyphId, OutlineBuilder};

const GRID: usize = 144;
pub(crate) struct Silhouette(Vec<u8>);

#[derive(Default)]
pub(crate) struct Shapes(HashMap<String, Option<Arc<Silhouette>>>);

fn faces() -> &'static [Face<'static>] {
    static FACES: OnceLock<Vec<Face<'static>>> = OnceLock::new();
    FACES.get_or_init(|| {
        let data: [&[u8]; 5] = [
            include_bytes!("../../resources/fonts/NanumBrushScript-Regular.ttf"),
            include_bytes!("../../resources/fonts/CaveatBrush-Regular.ttf"),
            include_bytes!("../../resources/fonts/LXGWMarkerGothic-Regular.ttf"),
            include_bytes!("../../resources/fonts/GowunDodum-Regular.ttf"),
            include_bytes!("../../resources/fonts/LXGWWenKaiLite-Regular.ttf"),
        ];
        data.into_iter()
            .map(|bytes| Face::from_slice(bytes, 0).expect("packaged lyric font"))
            .collect()
    })
}

struct Path {
    pen: PathBuilder,
    x: f32,
    y: f32,
}
impl OutlineBuilder for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pen.move_to(self.x + x, self.y - y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pen.line_to(self.x + x, self.y - y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.pen
            .quad_to(self.x + a, self.y - b, self.x + x, self.y - y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.pen.cubic_to(
            self.x + a,
            self.y - b,
            self.x + c,
            self.y - d,
            self.x + x,
            self.y - y,
        )
    }
    fn close(&mut self) {
        self.pen.close()
    }
}

fn normalized_path(face: &Face<'_>, text: &str) -> Option<tiny_skia::Path> {
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let shaped = rustybuzz::shape(face, &[], buffer);
    let mut outline = Path {
        pen: PathBuilder::new(),
        x: 0.,
        y: 0.,
    };
    let mut x = 0.;
    for (glyph, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        if glyph.glyph_id == 0 {
            return None;
        }
        outline.x = x + pos.x_offset as f32;
        outline.y = -(pos.y_offset as f32);
        face.outline_glyph(GlyphId(glyph.glyph_id as u16), &mut outline)?;
        x += pos.x_advance as f32;
    }
    let path = outline.pen.finish()?;
    let bounds = path.bounds();
    let grid = 1.0;
    let size = bounds
        .width()
        .max(bounds.height())
        .max(0.78 * face.units_per_em() as f32);
    let scale = grid * 0.87 / size.max(1.);
    let dx = (grid - (bounds.left() + bounds.right()) * scale) * 0.5;
    let dy = (grid - (bounds.top() + bounds.bottom()) * scale) * 0.5;
    path.transform(Transform::from_row(scale, 0., 0., scale, dx, dy))
}

fn cluster(text: &str) -> Option<tiny_skia::Path> {
    let ch = text.chars().next()?;
    let order = if super::is_hangul(ch) {
        [0, 3, 2, 4, 1]
    } else if super::is_latin(ch) {
        [1, 2, 4, 3, 0]
    } else {
        [2, 4, 3, 1, 0]
    };
    order
        .into_iter()
        .find_map(|i| normalized_path(&faces()[i], text))
}

fn stamp(text: &str) -> Option<Silhouette> {
    let path = cluster(text)?;
    let mut mask = Mask::new(GRID as u32, GRID as u32)?;
    mask.fill_path(
        &path,
        FillRule::Winding,
        true,
        Transform::from_scale(GRID as f32, GRID as f32),
    );
    Some(Silhouette(mask.data().to_vec()))
}

impl Shapes {
    pub(crate) fn get(&mut self, text: &str) -> Option<Arc<Silhouette>> {
        if let Some(hit) = self.0.get(text) {
            return hit.clone();
        }
        let ink = stamp(text).map(Arc::new);
        self.0.insert(text.into(), ink.clone());
        ink
    }
}

impl Silhouette {
    pub(crate) fn paint(
        &self,
        mask: &mut [u8],
        dims: [u32; 2],
        center: [f32; 2],
        size: f32,
        rotation: f32,
        progress: f32,
        clarity: f32,
    ) {
        if clarity < 0.008 || progress <= 0. || size < 1. {
            return;
        }
        let [cx, cy] = center;
        let [w, h] = dims;
        let r = size * 0.72;
        let (sin, cos) = rotation.sin_cos();
        let scale = GRID as f32 / size;
        let half = GRID as f32 * 0.5;
        // A soft oblique reveal retains counters in real type. No made-up
        // order is assigned to contours, holes or combining marks.
        for y in (cy - r).max(0.) as u32..(cy + r).ceil().min(h as f32) as u32 {
            for x in (cx - r).max(0.) as u32..(cx + r).ceil().min(w as f32) as u32 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let u = half - 0.5 + (dx * cos + dy * sin) * scale;
                let v = half - 0.5 + (dy * cos - dx * sin) * scale;
                if u < 0. || v < 0. || u >= (GRID - 1) as f32 || v >= (GRID - 1) as f32 {
                    continue;
                }
                let front = if progress >= 1. {
                    1.
                } else {
                    let q = (0.32 * u + 0.68 * v) / GRID as f32;
                    ((progress * 1.12 - q) * 8.).clamp(0., 1.)
                };
                let (ix, iy) = (u as usize, v as usize);
                let (a, b) = (u - ix as f32, v - iy as f32);
                let pos = iy * GRID + ix;
                let row = |p: usize| self.0[p] as f32 * (1. - a) + self.0[p + 1] as f32 * a;
                let pixel = (row(pos) * (1. - b) + row(pos + GRID) * b) * clarity * front;
                let out = &mut mask[(y * w + x) as usize];
                *out = (*out).max(pixel.round() as u8);
            }
        }
    }
}

#[cfg(windows)]
#[repr(C)]
pub(crate) struct Curve {
    pub verb: u32,
    pub xy: [f32; 6],
}
// Preserve quadratic and cubic curves through the native interface. Direct2D
// tessellates the original outline at the wall's actual display resolution.
#[cfg(windows)]
pub(crate) fn outline(text: &str) -> Option<Vec<Curve>> {
    use tiny_skia::PathSegment::*;
    let path = cluster(text)?;
    Some(
        path.segments()
            .map(|segment| match segment {
                MoveTo(a) => Curve {
                    verb: 0,
                    xy: [a.x, a.y, 0., 0., 0., 0.],
                },
                LineTo(a) => Curve {
                    verb: 1,
                    xy: [a.x, a.y, 0., 0., 0., 0.],
                },
                QuadTo(a, b) => Curve {
                    verb: 2,
                    xy: [a.x, a.y, b.x, b.y, 0., 0.],
                },
                CubicTo(a, b, c) => Curve {
                    verb: 3,
                    xy: [a.x, a.y, b.x, b.y, c.x, c.y],
                },
                Close => Curve {
                    verb: 4,
                    xy: [0.; 6],
                },
            })
            .collect(),
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn pen_wall_accepts_real_handwritten_contours_and_combining_marks() {
        assert_eq!(std::mem::size_of::<Curve>(), 28);
        for text in ["안", "녕", "차", "龘", "e\u{301}"] {
            let path = outline(text).unwrap_or_else(|| panic!("missing outline for {text}"));
            assert!(path.iter().any(|op| op.verb == 2 || op.verb == 3));
            let open = path.iter().filter(|op| op.verb == 0).count();
            assert!(open > 0);
            assert_eq!(open, path.iter().filter(|op| op.verb == 4).count());
            for op in path {
                assert!(
                    op.xy
                        .iter()
                        .all(|p| p.is_finite() && (-0.15..=1.15).contains(p))
                );
            }
        }
        assert!(outline("\u{10fffd}").is_none());
    }
}

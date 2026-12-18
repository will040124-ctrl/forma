//! Feather the ink around individual shaped glyphs, in their own tilted
//! coordinates. The occlusion solver has already discarded hidden intervals.
use super::*;

pub(super) struct Clearance {
    center: Pt,
    u: Pt,
    v: Pt,
    radius: f32,
}

impl Clearance {
    pub(super) fn around(p: &Printed) -> Self {
        let (s, c) = p.angle.sin_cos();
        let fade = ramp(p.alpha * 1.65).sqrt();
        let em = (p.em * fade).max(0.001);
        let w = (p.mark.advance * 0.51 + 0.33) * em;
        let h = 0.786 * em;
        Self {
            center: p.center,
            u: [c / w, s / w],
            v: [-s / h, c / h],
            radius: w.max(h) * 1.32,
        }
    }
    fn local(&self, p: Pt) -> Pt {
        let d = [p[0] - self.center[0], p[1] - self.center[1]];
        let project = |axis: Pt| d[0] * axis[0] + d[1] * axis[1];
        [project(self.u), project(self.v)]
    }
}

// Locate the precise entry and exit of three concentric ellipses. Combining
// intervals before stroking avoids hard corners and seams between letters.
pub(super) fn feather(a: Pt, b: Pt, masks: &[Clearance], mut emit: impl FnMut(usize, Pt, Pt)) {
    let mut cuts = smallvec::SmallVec::<[(f32, i8); 24]>::new();
    for mask in masks {
        if (0..2).any(|i| {
            mask.center[i] + mask.radius < a[i].min(b[i])
                || mask.center[i] - mask.radius > a[i].max(b[i])
        }) {
            continue;
        }
        let p = mask.local(a);
        let q = mask.local(b);
        let v = [q[0] - p[0], q[1] - p[1]];
        let span = (v[0] * v[0] + v[1] * v[1]).max(1e-12);
        let mid = -(p[0] * v[0] + p[1] * v[1]) / span;
        let gap = (p[0] * v[1] - p[1] * v[0]).powi(2) / span;
        for (i, r2) in [1.32 * 1.32, 1.0, 0.74 * 0.74].into_iter().enumerate() {
            if gap >= r2 {
                break;
            }
            let half = ((r2 - gap) / span).sqrt();
            let lo = (mid - half).max(0.);
            let hi = (mid + half).min(1.);
            if lo >= hi {
                break;
            }
            cuts.push((lo, (i + 1) as i8));
            cuts.push((hi, -((i + 1) as i8)));
        }
    }
    if cuts.is_empty() {
        emit(0, a, b);
        return;
    }
    cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut overlap = [0i32; 4];
    let mut start = a;
    let mut level = 0;
    for (t, flag) in cuts {
        overlap[flag.unsigned_abs() as usize] += flag.signum() as i32;
        let next = (1..=3).rev().find(|i| overlap[*i] > 0).unwrap_or(0);
        if next != level {
            let end = between(a, b, t);
            if end != start {
                emit(level, start, end);
            }
            start = end;
            level = next;
        }
    }
    if b != start {
        emit(level, start, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_letters_leave_no_dark_line_between_them() {
        let glyph = |x| Clearance {
            center: [x, 0.],
            u: [1., 0.],
            v: [0., 1.],
            radius: 1.32,
        };
        let mut parts = Vec::new();
        let masks = [glyph(0.), glyph(1.)];
        feather([-2., 0.], [3., 0.], &masks, |i, _, _| parts.push(i));
        assert_eq!(parts, [0, 1, 2, 3, 2, 1, 0]);
        parts.clear();
        feather([-2., 1.2], [3., 1.2], &masks, |i, _, _| parts.push(i));
        assert_eq!(parts, [0, 1, 0]);
    }
}

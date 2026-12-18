//! The lyric is a measured span. Its witness ticks, moving pen and leader
//! share the glyphs' projected positions with the structure.
use super::*;

// Closest point on the leader in the word's own optical ellipse. Using
// squared distance makes a grazing pen fade gently as the camera moves.
pub(super) fn leader_clearance(center: Pt, em: f32, width: f32, angle: f32, a: Pt, b: Pt) -> f32 {
    let local = |pt: Pt| {
        let [x, y] = rot([pt[0] - center[0], pt[1] - center[1]], -angle);
        [
            x / (em * (0.56 * width + 0.10)).max(1.),
            y / (em * 0.71).max(1.),
        ]
    };
    let (a, b) = (local(a), local(b));
    let d = [b[0] - a[0], b[1] - a[1]];
    let dot = |u: Pt, v: Pt| u[0] * v[0] + u[1] * v[1];
    let t = (-dot(a, d) / dot(d, d).max(0.0001)).clamp(0., 1.);
    let p = between(a, b, t);
    ramp((dot(p, p) - 1.) / 0.74)
}

impl Canvas<'_> {
    pub(super) fn pen(
        &mut self,
        pts: impl IntoIterator<Item = Pt>,
        weight: f32,
        color: Hsla,
        opacity: f32,
        clip: Pt,
    ) {
        let mut stroke = PathBuilder::stroke(px(weight.max(0.62)));
        let mut prev = None;
        let mut connected = false;
        for b in pts {
            if let Some(a) = prev {
                let a: Pt = a;
                if a[0].max(b[0]) >= clip[0] && a[0].min(b[0]) <= clip[1] {
                    let dx = b[0] - a[0];
                    let crop = |p: Pt| {
                        if dx.abs() < 0.001 {
                            p
                        } else {
                            between(a, b, (p[0].clamp(clip[0], clip[1]) - a[0]) / dx)
                        }
                    };
                    let [x, y] = crop(a);
                    if !connected {
                        stroke.move_to(self.p(x, y));
                    }
                    let [x, y] = crop(b);
                    stroke.line_to(self.p(x, y));
                    connected = b[0] == x;
                } else {
                    connected = false;
                }
            }
            prev = Some(b);
        }
        self.path(stroke, color, opacity);
    }

    fn dimension(&mut self, row: &[Printed], view: &View, frame: &Frame, joint: Pt, slot: Slot) {
        // At most one witness per phrase. The stepped columns, held count
        // and the sloping bridge lyric already follow a clear structural edge.
        let Some(lead) = row.iter().find(|p| p.mark.stamp) else {
            return;
        };
        if slot.dial() || slot.stock == Stock::Detail || slot.script != Script::Lines {
            return;
        }
        let em = lead.em;
        let show = lead.alpha * ramp((em - 25.) / 21.) * ramp(lead.late * 1.55);
        if show < 0.002 {
            return;
        }
        let first = &row[0];
        let last = &row[row.len() - 1];
        let clip = lead.clip;
        let angle = if row.len() == 1 {
            lead.angle
        } else {
            (last.center[1] - first.center[1]).atan2(last.center[0] - first.center[0])
        };
        let nib = (em * 0.008).clamp(0.64, 1.63);
        let guide = Hsla::from(rgb(frame.draft.guide));
        let graphite = Hsla::from(rgb(frame.draft.paints.ink));
        let accent = Hsla::from(rgb(frame.draft.focus));
        let offset = |point: Pt, x: f32, y: f32| add(point, rot([x * em, y * em], angle));
        let grow = ramp(lead.stamp_opacity);
        // A short dimension spans just the word at the lintel, like a
        // measured opening. Keep broad vowels clear of a continuous rule.
        if matches!(slot.subject, 1 | 3) && lead.mark.advance < 2.4 {
            let half = 0.5 * lead.mark.advance + 0.044;
            let a = offset(lead.center, -half, 0.56);
            let b = offset(lead.center, half, 0.56);
            self.pen(
                [offset(a, -0.145, 0.), offset(b, 0.148, 0.)],
                nib,
                graphite,
                show * 0.47,
                clip,
            );
            self.pen(
                [a, between(a, b, grow)],
                nib * 1.26,
                accent,
                show * 0.88,
                clip,
            );
            for pt in [a, b] {
                self.pen(
                    [offset(pt, 0., -0.12), offset(pt, 0., 0.079)],
                    nib * 0.74,
                    graphite,
                    show * 0.37,
                    clip,
                );
                self.pen(
                    [offset(pt, -0.037, 0.052), offset(pt, 0.038, -0.05)],
                    nib * 1.59,
                    graphite,
                    show * 0.86,
                    clip,
                );
            }
        }
        // Depart on the actual side of the building, away from the last
        // glyph. Fade the leader if it would return across another lyric.
        let side = slot.side;
        let edge = if side > 0. { last } else { first };
        let start = offset(
            edge.center,
            side * (0.5 * edge.mark.advance * edge.em / em + 0.09),
            0.08,
        );
        let span = rot([joint[0] - start[0], joint[1] - start[1]], -angle);
        let reach = side * span[0] / em;
        let mut fade = show * ramp((reach - 0.28) / 0.51) * (1. - ramp((reach - 3.35) / 1.2));
        if fade < 0.002 {
            return;
        }
        let elbow = offset(start, side * (reach * 0.36).clamp(0.16, 0.46), 0.);
        for word in &view.words {
            if word.page == lead.page && word.mark.run == lead.mark.run {
                continue;
            }
            let clear = leader_clearance(
                word.center,
                word.em,
                word.mark.advance,
                word.angle,
                elbow,
                joint,
            );
            fade *= 1. - (1. - clear) * ramp(word.alpha * 2.);
            if fade < 0.002 {
                return;
            }
        }
        self.pen(
            [start, elbow, between(elbow, joint, grow)],
            nib,
            guide,
            fade * 0.78,
            clip,
        );
        let r = (em * 0.033).clamp(2.3, 6.2);
        let arrived = ramp((grow - 0.8) * 5.);
        if slot.subject == 5 {
            self.pen(
                (0..=24).map(|i| {
                    let theta = TAU * i as f32 / 24.;
                    add(joint, [r * theta.cos(), r * theta.sin()])
                }),
                nib,
                accent,
                fade * arrived,
                clip,
            );
        } else {
            self.disc(joint, r * 0.60, accent, fade * arrived);
        }
    }

    pub(in super::super) fn journal(&mut self, view: &View, frame: &Frame) {
        let [w, h, top, body] = view.area;
        let bounds = Bounds::new(self.origin, size(px(w), px(h)));
        if !reels::native::paint(
            self.window,
            bounds,
            self.display,
            view.take,
            self.display.song_id,
            frame.draft.paints,
        ) {
            self.window
                .paint_quad(gpui::fill(bounds, rgb(frame.draft.paints.paper)));
        }
        let masks: Vec<_> = view
            .words
            .iter()
            .filter(|p| p.alpha > 0.01)
            .map(nib::Clearance::around)
            .collect();
        let joints = self.drawing(frame, view, &masks);
        for row in view
            .words
            .chunk_by(|a, b| a.page == b.page && a.mark.run == b.mark.run)
        {
            let incoming = frame.first + row[0].page == frame.pass.to;
            let slot = if incoming { frame.new } else { frame.old };
            let joint = joints[usize::from(incoming)];
            self.compass(row, frame, view, joint, slot, &masks);
            self.dimension(row, view, frame, joint, slot);
        }
        let (top, body) = if matches!(
            frame.pass.kind,
            Move::Down | Move::Rise | Move::Left | Move::Right
        ) {
            (
                0.,
                if self.display.translation || self.display.romanization {
                    top + body
                } else {
                    h
                },
            )
        } else {
            (top, body)
        };
        for p in &view.words {
            let (g, base) = view.letter(p);
            let k = p.em / base;
            let ink = Hsla::from(rgb(if p.mark.stamp {
                frame.draft.focus
            } else {
                frame.draft.paints.ink
            }));
            if p.center[1] + p.em < top || p.center[1] - p.em > top + body {
                continue;
            }
            let slot = if frame.first + p.page == frame.pass.to {
                frame.new
            } else {
                frame.old
            };
            let detail = ramp((p.em - 25.) / 20.);
            let mask = Some(ContentMask {
                bounds: Bounds::new(
                    self.p(p.clip[0], top),
                    size(px(p.clip[1] - p.clip[0]), px(body)),
                ),
            });
            // Once the contour gap is subpixel, the font's original thin
            // stem is a better single-pen stroke. Blend during camera zoom.
            if detail < 1. {
                self.impression(
                    g,
                    base,
                    p.center,
                    p.angle,
                    [k; 2],
                    ink,
                    p.alpha * (0.60 + 0.40 * p.late) * (1. - detail),
                    mask,
                );
            }
            if detail <= 0.
                || self.plot(
                    g,
                    p,
                    ink,
                    rgb(frame.draft.guide).into(),
                    detail,
                    slot.subject,
                )
            {
                continue;
            }
            // A system face can contain contextual forms absent from the
            // bundled outlines. Retain the platform's shaped joins and draw
            // a hollow edge from the native masks, including full ligatures.
            let clip = mask;
            let opacity = p.alpha * detail * (0.28 + 0.52 * p.late);
            if !g
                .shape
                .unwrapped_layout
                .runs
                .iter()
                .any(|run| run.glyphs.iter().any(|g| g.is_emoji))
            {
                let d = (p.em * 0.015).clamp(0.87, 3.0);
                for dir in [[d, 0.], [-d, 0.], [0., d], [0., -d]] {
                    self.impression(
                        g,
                        base,
                        add(p.center, dir),
                        p.angle,
                        [k; 2],
                        ink,
                        opacity,
                        clip,
                    );
                }
            }
            self.impression(
                g,
                base,
                p.center,
                p.angle,
                [k; 2],
                rgb(frame.draft.paints.paper).into(),
                p.alpha * detail,
                clip,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_leader_cannot_cross_a_rotated_connected_word() {
        let test = |a, b| leader_clearance([30., 40.], 18., 3., TAU * 0.25, a, b);
        assert_eq!(test([0., 64.], [70., 64.]), 0.);
        assert_eq!(test([0., 96.], [70., 96.]), 1.);
        assert_eq!(test([0., 40.], [0., 40.]), 1.);
        assert_eq!(test([30., 40.], [30., 40.]), 0.);
    }
}

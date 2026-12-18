//! The compass is pinned to the projected joint. Its point travels along
//! the actual sung baseline, even on a tilted or foreshortened span.
use super::nib::{Clearance, feather};
use super::ink::leader_clearance;
use super::*;

fn anchor(p: &Printed, x: f32) -> Pt {
    add(
        p.center,
        rot([x * p.em * p.mark.advance, 0.61 * p.em], p.angle),
    )
}

// Adjacent words share one measured boundary. This avoids a one-frame
// teleport at a syllable change (including a change of measured font size).
fn cursor(row: &[Printed], t: f64) -> Option<(Pt, f32)> {
    let i = row.partition_point(|p| p.mark.at <= t).saturating_sub(1);
    let p = row.get(i)?;
    let a = if i == 0 {
        anchor(p, -0.46)
    } else {
        between(anchor(&row[i - 1], 0.5), anchor(p, -0.5), 0.5)
    };
    let next = row.get(i + 1);
    let b = next.map_or_else(
        || anchor(p, 0.46),
        |q| between(anchor(p, 0.5), anchor(q, -0.5), 0.5),
    );
    let end = next.map_or(p.mark.end, |q| p.mark.end.min(q.mark.at));
    let u = phase(p.mark.at, end, t);
    let pressure =
        ramp(phase(p.mark.at - 0.080, p.mark.at, t)) * (1. - ramp(phase(end, end + 0.24, t)));
    Some((between(a, b, 0.42 * u + 0.58 * ramp(u)), pressure * p.alpha))
}

impl Canvas<'_> {
    pub(super) fn compass(
        &mut self,
        row: &[Printed],
        frame: &Frame,
        view: &View,
        joint: Pt,
        slot: Slot,
        masks: &[Clearance],
    ) {
        if slot.script == Script::Columns
            || !self.display.word_reveal
            || self.display.visual.reduced(self.display.reduced)
        {
            return;
        }
        let Some((tip, pressure)) = cursor(row, view.time) else {
            return;
        };
        let arm = [tip[0] - joint[0], tip[1] - joint[1]];
        let length = arm[0].hypot(arm[1]);
        let em = row[0].em;
        let alpha = pressure
            * self.display.visual.amplitude(false).min(1.)
            * ramp((em - 18.) / 21.)
            * ramp((length / em - 0.9) * 1.4);
        if alpha < 0.004 || !length.is_finite() {
            return;
        }

        let accent = Hsla::from(rgb(frame.draft.focus));
        let guide = Hsla::from(rgb(frame.draft.guide));
        let nib = (em * 0.0082).clamp(0.72, 1.34);
        let clip = row[0].clip;
        // A pale extension beyond the pivot and a short arc, left by
        // swinging the compass. Remove segments behind every other lyric.
        let hinge = add(joint, mul(arm, -0.36 * em / length));
        let tail = add(tip, mul(arm, 0.22 * em / length));
        for (a, b, strength) in [
            (hinge, tail, 0.34),
            (joint, between(joint, tip, 0.18), 0.42),
        ] {
            feather(a, b, masks, |zone, x, y| {
                let v = [1., 0.66, 0.26, 0.][zone] * strength * alpha;
                if v > 0.006 {
                    self.pen([x, y], nib, guide, v, clip);
                }
            });
        }
        let sweep = (0.30 * em / length).min(0.26);
        let point = |phase| add(joint, rot(arm, sweep * phase));
        // The long moving arc is feathered against the letterforms. The
        // short diagonal witness mark stays below the active glyph.
        for i in -4..4 {
            let a = point(i as f32 * 0.25);
            let b = point((i + 1) as f32 * 0.25);
            feather(a, b, masks, |zone, x, y| {
                let v = [0.72, 0.45, 0.26, 0.][zone] * alpha;
                if v > 0.006 {
                    self.pen([x, y], nib, guide, v, clip);
                }
            });
        }
        let delta = rot([0.036 * em, -0.058 * em], row[0].angle);
        self.pen(
            [add(tip, mul(delta, -1.)), add(tip, delta)],
            nib * 1.71,
            accent,
            alpha,
            clip,
        );
        let r = (em * 0.066).clamp(2.8, 7.);
        let visible = view.words.iter().all(|p| {
            p.alpha < 0.1
                || leader_clearance(p.center, p.em, p.mark.advance, p.angle, joint, joint) > 0.3
        });
        if visible {
            self.pen(
                (0..=22).map(|i| add(joint, rot([r, 0.], TAU * i as f32 / 22.))),
                nib,
                accent,
                alpha * 0.85,
                clip,
            );
            self.disc(joint, r * 0.29, accent, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn word(x: f32, at: f64, end: f64, advance: f32) -> Printed {
        Printed {
            mark: Mark {
                run: 0,
                stamp: false,
                backed: false,
                piece: 0,
                glyph: 0,
                at,
                end,
                advance,
                gap: 0.,
                pos: [0.; 2],
                size: 1.,
                angle: 0.,
                main: false,
            },
            page: 0,
            center: [x, 88.],
            angle: -0.19,
            em: 50.,
            alpha: 0.8,
            stamp_opacity: 1.,
            day: false,
            heat: 0.,
            late: 0.,
            clip: [0., 1024.],
        }
    }
    #[test]
    fn moving_witness_follows_word_time_and_replays_without_state() {
        let row = [
            word(155., 2., 2.29, 1.),
            word(268., 2.29, 3.30, 2.4),
            word(412., 4., 5., 1.),
        ];
        let pen = |t| cursor(&row, t).unwrap();
        let hit = pen(2.29);
        assert!((pen(2.289999).0[0] - hit.0[0]).abs() < 0.001);
        assert!(pen(2.6).0[0] > hit.0[0] && pen(2.6).0[0] < pen(3.).0[0]);
        assert_eq!(pen(3.70).1, 0.);
        assert_eq!(pen(2.29), hit);
        assert!(cursor(&[], 1.).is_none());
    }
}

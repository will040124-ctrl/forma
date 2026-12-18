//! Move through an open field of construction lines. Rebase only after the
//! camera has crossed into the next structure, including on a backwards seek.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Move {
    Hold,
    Read,
    Down,
    Right,
    Left,
    Rise,
}

impl Move {
    pub(super) fn step(self) -> Pt {
        match self {
            Self::Down => [0., 0.514],
            Self::Rise => [0., -0.467],
            Self::Right => [0.435, 0.],
            Self::Left => [-0.435, 0.],
            _ => [0., 0.],
        }
    }
    fn choose(a: Slot, b: Slot, from: Cue, to: Cue) -> Self {
        if a.number == b.number || a.continuous_rail(b) {
            return Self::Read;
        }
        if to.day && !from.day {
            return if b.side < 0. { Self::Right } else { Self::Left };
        }
        // Lift out of the section after a refrain or a long rest.
        if (from.day && !to.day && !b.rest) || (a.rest && !b.rest) {
            Self::Rise
        } else {
            Self::Down
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Passage {
    pub from: usize,
    pub to: usize,
    pub kind: Move,
    pub mix: f32,
}

impl Passage {
    pub(super) fn sample(
        lines: &[LoadedLine],
        cues: &[Cue],
        book: &Book,
        active: usize,
        time: f64,
        amount: f32,
        mirror: bool,
    ) -> Self {
        let hold = Self {
            from: active,
            to: active,
            kind: Move::Hold,
            mix: 0.,
        };
        if amount <= 0. {
            return hold;
        }
        // Both sides of a lyric onset sample the same camera arc.
        // Limit how far into either line a cut may extend to avoid clashing
        // with another transition in a rapid sequence.
        for to in [active, active + 1] {
            if to == 0 || to >= lines.len() {
                continue;
            }
            let from = to - 1;
            let at = lines[to].start;
            let prev = lines[from].start;
            let span = at - prev;
            let next = lines.get(to + 1).map_or(lines[to].end, |l| l.start);
            if span <= 0. || next <= at {
                continue;
            }
            let mut a = book.slots[from];
            let mut b = book.slots[to];
            if mirror {
                a.side *= -1.;
                b.side *= -1.;
            }
            let kind = Move::choose(a, b, cues[from], cues[to]);
            let (lead, tail) = match kind {
                Move::Read => (0.90, 0.56),
                _ if a.dial() || b.dial() => (1.24, 0.59),
                Move::Right | Move::Left => (1.08, 0.43),
                _ => (0.89, 0.32),
            };
            let pace = 1.20 - 0.34 * cues[to].energy as f64;
            let pickup = (at - cues[to].cut).clamp(0., 0.17);
            let start = at - (lead * pace + pickup).min(span * 0.46);
            let end = at + (tail * pace).min((next - at) * 0.28);
            if time > start && time < end {
                let u = phase(start, end, time);
                return Self {
                    from,
                    to,
                    kind,
                    mix: ramp(u),
                };
            }
        }
        hold
    }
}

fn by_length(progress: f32, step: Pt, arc: Pt) -> f32 {
    let mut distances = [0f32; 17];
    for i in 1..=16 {
        let d = add(step, mul(arc, 4. * (1. - (2 * i - 1) as f32 / 16.)));
        distances[i] = distances[i - 1] + d[0].hypot(d[1]);
    }
    let target = progress * distances[16];
    let i = distances.partition_point(|&d| d < target).clamp(1, 16);
    let v = (target - distances[i - 1]) / (distances[i] - distances[i - 1]).max(0.000001);
    ((i - 1) as f32 + v) / 16.
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Eye {
    pub offset: Pt,
    pub zoom: f32,
    pub angle: f32,
}

impl Eye {
    pub const FLAT: Self = Self {
        offset: [0.; 2],
        zoom: 1.,
        angle: 0.,
    };

    // Follow the entire line once, not each onset. Individual vocal accents
    // already move the nib. The camera should have much greater inertia.
    fn read(v: &Verse, slot: Slot, time: f64, amount: f32) -> Self {
        if amount <= 0. || slot.rest || v.marks.is_empty() {
            return Self::FLAT;
        }
        let first = v.marks[0];
        let last = v.marks[v.marks.len() - 1];
        let progress = phase(v.start, v.end.max(v.start + 0.1), time);
        let u = ramp(progress);
        let stroke = phase(first.at, last.at.max(first.at + 0.38), time);
        let lead = ramp(stroke) * 0.66 + u * 0.34;
        let pen = between(first.pos, last.pos, lead);
        let side = slot.side;
        if slot.dial() {
            return Self {
                offset: mul([0.024 * side * (1. - 2. * u), 0.012 * (1. - u)], amount),
                zoom: 1. + amount * (0.035 + 0.10 * u),
                angle: side * amount * (0.027 - 0.041 * u),
            };
        }
        if slot.script == Script::Sweep {
            // Ease back out of the detail before moving to the next
            // site so the entire line can be read on the held note.
            let settle = ramp((progress - 0.52) / 0.34);
            let push = 0.075 + 0.084 * ramp(stroke) - 0.108 * settle;
            return Self {
                offset: mul(
                    [
                        (pen[0] - 0.5) * (0.30 - 0.22 * settle),
                        (pen[1] - 0.5) * 0.263,
                    ],
                    amount,
                ),
                zoom: 1. + amount * push,
                angle: amount * (0.028 - 0.052 * u),
            };
        }
        if slot.script == Script::Columns {
            return Self {
                offset: mul([(pen[0] - 0.5) * 0.52, (pen[1] - 0.5) * 0.39], amount),
                zoom: 1. + amount * (0.24 - 0.178 * u),
                angle: amount * (0.039 - 0.052 * u),
            };
        }
        let (pull, depth) = match slot.stock {
            Stock::Detail | Stock::Dial(_) => (0.17, 0.155 + 0.104 * u),
            Stock::Study => (0.15, 0.102 + 0.06 * u),
            _ if slot.pair => (0.24, 0.157 + 0.065 * u),
            _ => (0.235, 0.114 + 0.078 * u),
        };
        let aim = [
            ((pen[0] - 0.5) * pull).clamp(-0.061, 0.061),
            ((pen[1] - 0.5) * if slot.pair { 0.52 } else { 0.31 }).clamp(-0.083, 0.083),
        ];
        Self {
            offset: mul(aim, amount),
            zoom: 1. + depth * amount,
            angle: side * amount * (0.019 - 0.032 * u),
        }
    }

    pub(super) fn follow(
        a: (&Verse, Slot),
        b: (&Verse, Slot),
        pass: Passage,
        time: f64,
        amount: f32,
        aspect: f32,
    ) -> Self {
        let x = Self::read(a.0, a.1, time, amount);
        let y = Self::read(b.0, b.1, time, amount);
        let u = pass.mix;
        let lift = 4. * u * (1. - u) * amount;
        let side = b.1.side;
        let (arc, bank, wide) = match pass.kind {
            _ if a.1.dial() || b.1.dial() => ([0., -0.026], 0.016, -0.064),
            _ if a.1.continuous_rail(b.1) => ([0.015 * side, 0.005], 0.005, 0.013),
            Move::Read => ([0.025 * side, -0.008], 0.014, 0.052),
            Move::Down if b.1.stock == Stock::Detail || b.1.dial() => {
                ([0.058 * side, 0.], 0.057, 0.108)
            }
            Move::Rise => ([-0.046 * side, 0.], -0.038, 0.17),
            Move::Down => ([0.026 * side, 0.], 0.024, 0.125),
            Move::Right | Move::Left => ([0., -0.047], 0.029, 0.102),
            _ => ([0.; 2], 0., 0.127),
        };
        // Preserve the easing envelope but traverse the curved dolly in
        // distance, so a taller bend doesn't add a lurch at either end.
        let step = pass.kind.step();
        let u = if step == [0., 0.] {
            u
        } else {
            by_length(
                u,
                [step[0] * aspect, step[1]],
                [arc[0] * amount * aspect, arc[1] * amount],
            )
        };
        let shift = mul(step, u);
        let offset = add(shift, add(between(x.offset, y.offset, u), mul(arc, lift)));
        let zoom = x.zoom + (y.zoom - x.zoom) * u - wide * lift;
        let angle =
            (x.angle + (y.angle - x.angle) * u + bank * lift * side) * (1.85 / aspect.max(1.85));
        Self {
            offset,
            zoom,
            angle,
        }
    }

    // Point coordinates are logical pixels. Rotate in pixels rather than
    // UV space to keep the type and structure rigid in wide windows.
    pub(super) fn project(self, point: Pt, step: Pt, [w, h, _, _]: [f32; 4]) -> Pt {
        let aim = add(self.offset, mul(step, -1.));
        let delta = [point[0] - w * (0.5 + aim[0]), point[1] - h * (0.5 + aim[1])];
        add([w * 0.5, h * 0.5], mul(rot(delta, self.angle), self.zoom))
    }
}

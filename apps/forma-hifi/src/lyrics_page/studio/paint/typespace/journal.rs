//! Typeset phrases and animate their construction on the same camera.
//! Slots are spatial anchors, independent of playback order and viewport size.
use super::*;
mod drawing;
mod ink;
mod nib;
mod palette;
mod plotter;
mod sight;
use palette::Draft;
mod travel;
use travel::{Eye, Move, Passage};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stock {
    Span,
    Detail,
    Dial(u8),
    Study,
    Instrument,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Lines,
    Sweep,
    Columns,
}
#[derive(Clone, Copy)]
pub(super) struct Slot {
    number: usize,
    stock: Stock,
    subject: u8,
    at: f64,
    script: Script,
    side: f32,
    pair: bool,
    second: bool,
    rest: bool,
}
pub(super) struct Book {
    slots: Vec<Slot>,
    harmony: bool,
}
fn rest(line: &LoadedLine) -> bool {
    line.text.trim().is_empty() || line.text == folia_core::INTERLUDE_TEXT
}

impl Slot {
    // A close shot of the station clock carries short counts into an arc.
    fn dial(&self) -> bool {
        matches!(self.stock, Stock::Dial(_))
    }
    fn continuous_rail(&self, other: Self) -> bool {
        self.subject == 4
            && other.subject == 4
            && self.side == other.side
            && !self.rest
            && !other.rest
            && self.number != other.number
    }
}
fn count_in(text: &str) -> bool {
    let mut digits = text
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation() && !"，、。？！".contains(*c));
    let numeral = |c: char| match c {
        '零' | '〇' => Some(0),
        '一' | '壹' => Some(1),
        '二' | '贰' => Some(2),
        '三' | '叁' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        _ => c.to_digit(10),
    };
    let Some(mut before) = digits.next().and_then(numeral) else {
        return false;
    };
    let mut count = 1;
    for c in digits {
        let Some(n) = numeral(c) else { return false };
        if before != n + 1 {
            return false;
        }
        before = n;
        count += 1;
    }
    (2..=5).contains(&count)
}
impl Book {
    fn compile(lines: &[LoadedLine], cues: &[Cue]) -> Self {
        // Prefer the sung image, then vary the skyline on adjacent phrases.
        let motif = |l: &LoadedLine| {
            let t = l.text.to_lowercase();
            let has = |list: &[&str]| list.iter().any(|s| t.contains(s));
            if t.contains(['车', '車', '駅', '站', '鉄', '轨'])
                || has(&["train", "station", "列車", "기차"])
            {
                1
            } else if t.contains(['潮', '海', '港', '浪', '波', '岸', '帆'])
                || has(&["ocean", "sea", "바다"])
            {
                2
            } else if t.contains(['速', '快', '桥', '橋', '弯', '彎'])
                || has(&["speed", "faster", "rush", "curve", "カーブ", "달려"])
            {
                4
            } else if t.contains(['月', '星', '宇', '夜', '光', '飞', '飛', '梦', '夢'])
                || has(&["天空", "moon", "sky", "star", "달"])
            {
                5
            } else if t.contains(['路', '远', '河', '江', '过', '行', '風', '风'])
                || has(&["bridge", "road", "river", "다리"])
            {
                4
            } else if t.contains(['楼', '城', '窗', '街', '屋', '家', '市'])
                || has(&["city", "town", "home", "집"])
            {
                3
            } else {
                0
            }
        };
        let motif0 = lines.iter().map(motif).find(|&s| s != 0).unwrap_or(3);
        let mut previous = 0;
        let mut slots = Vec::with_capacity(lines.len());
        let mut total = 0;
        let mut saved = false;
        let short = |l: &LoadedLine| {
            !rest(l) && l.text.trim().chars().count() <= 10 && score::sung_end(l) - l.start <= 4.4
        };
        while slots.len() < lines.len() {
            let i = slots.len();
            let l = &lines[i];
            let cue = cues[i];
            total += 1;
            let refrain = cue.day && !saved && !rest(l);
            saved |= refrain;
            let count = count_in(&l.text);
            let memo = !rest(l) && (count || l.text.trim().chars().count() <= 3);
            let pair = !memo
                && short(l)
                && lines.get(i + 1).is_some_and(|next| {
                    short(next)
                        && !count_in(&next.text)
                        && next.text.trim().chars().count() > 3
                        && next.start - l.start <= 4.6
                        && next.start - score::sung_end(l) < 1.2
                        && cues[i + 1].section == cue.section
                });
            // Open out a short lift or a returning hook into a single
            // sweeping line. Only upright, unpunctuated ideographs may
            // end a sequence in columns. Never turn a connected alphabet.
            let text = l.text.trim();
            let solo = !pair
                && !refrain
                && !memo
                && (4..=8).contains(&text.chars().count())
                && text
                    .chars()
                    .all(|c| timing::cjk(c) && c.is_alphabetic() && !fonts::hangul(c));
            let opening = i == 0 && !memo && !rest(l) && !refrain && text.chars().count() <= 10;
            let script = if opening {
                Script::Lines
            } else if solo && i + 1 == lines.len() {
                Script::Columns
            } else if solo && (cue.day || (cue.form == Form::Ribbon && text.chars().count() >= 6)) {
                Script::Sweep
            } else {
                Script::Lines
            };
            let mut subject = motif(l);
            if pair && (subject == 0 || subject == previous) {
                subject = motif(&lines[i + 1]);
            }
            if subject == 0 && (opening || refrain) {
                subject = motif0;
            }
            // Keep the camera with the train through a change of lyric
            // section. Each caption retains its original start and end time.
            let through = subject == 4
                && previous == 4
                && !memo
                && !rest(l)
                && i > 0
                && !rest(&lines[i - 1])
                && lines[i].start - score::sung_end(&lines[i - 1]) < 1.0;
            if count {
                subject = 1;
            } else if subject == 0 || (subject == previous && !through) {
                let order = [3, 4, 5, 1, 2];
                let idx = (total - 1 + motif0 as usize) % order.len();
                subject = order[if previous == order[idx] {
                    (idx + 1) % order.len()
                } else {
                    idx
                }];
            }
            previous = subject;
            let side = if through {
                slots.last().map_or(1., |v: &Slot| v.side)
            } else if (total % 2 == 1) ^ count {
                1.
            } else {
                -1.
            };
            let slot = Slot {
                script,
                number: total,
                at: l.start,
                stock: if count {
                    Stock::Dial(text.chars().filter(|c| c.is_alphanumeric()).count() as u8)
                } else if refrain || opening {
                    Stock::Study
                } else if memo {
                    Stock::Detail
                } else {
                    Stock::Span
                },
                subject,
                side,
                pair,
                second: false,
                rest: rest(l),
            };
            slots.push(slot);
            if pair {
                slots.push(Slot {
                    second: true,
                    ..slot
                });
            }
        }
        Self {
            slots,
            harmony: lines
                .iter()
                .any(|l| !l.background.is_empty() || !l.background_vocals.is_empty()),
        }
    }
}

impl Arrangement {
    pub(in crate::lyrics_page::studio) fn journal_harmony(&self, lines: &[LoadedLine]) -> bool {
        self.book
            .get_or_init(|| Book::compile(lines, &self.cues))
            .harmony
    }
}

// Use the advance of every shaped cluster, including connected words. The
// camera tilts a whole baseline, so its letter spacing stays intact on resize.
pub(super) fn layout(
    mut verse: Verse,
    mut rows: Vec<Range<usize>>,
    lead: usize,
    slot: Slot,
) -> Verse {
    let aspect = verse.aspect.max(0.01);
    let focus = rows[lead].clone();
    let n = verse.marks.len();
    let memo = slot.stock == Stock::Detail || slot.dial();
    let study = slot.stock == Stock::Study;
    let sweep = slot.script == Script::Sweep;
    if slot.script == Script::Columns && rows.len() == 2 && rows.iter().all(|r| r.len() <= 4) {
        // A final dedication, read down the right column and then the left.
        for (column, range) in rows.into_iter().enumerate() {
            let height = if column == 0 { 0.46 } else { 0.565 };
            let pitch = (height / range.len() as f32).min(0.272).min(0.195 * aspect);
            let x = 0.5 - slot.side * 0.137
                + (if column == 0 { 0.147 } else { -0.147 }) / aspect.max(1.1);
            let y = if column == 0 { 0.16 } else { 0.288 };
            for (j, i) in range.enumerate() {
                let m = &mut verse.marks[i];
                m.run = i;
                m.main = column == 1;
                m.stamp = i == n - 1;
                m.size = pitch * if m.stamp { 1.16 } else { 0.90 };
                m.pos = [
                    x + 0.006 * (i as f32 * 4.).sin(),
                    y + (j as f32 + 0.50) * pitch,
                ];
                m.angle = -0.01 + 0.039 * (i as f32).cos();
            }
        }
        return verse;
    }
    if slot.pair || memo || sweep {
        for row in rows.iter().skip(1) {
            let i = row.start;
            if verse.marks[i].advance > 1.3 || verse.marks[i - 1].advance > 1.3 {
                verse.marks[i].gap = verse.marks[i].gap.max(0.28);
            }
        }
        rows.clear();
        rows.push(0..n);
    }
    // A short, wide player with two subtitle fields has much more ink
    // space horizontally. Balance at a measured phrase boundary, keeping
    // the original timed focus and leaving connected words intact.
    let compact = aspect > 2.75;
    if compact && rows.len() > 2 {
        for r in rows.iter().skip(1) {
            let i = r.start;
            if verse.marks[i].advance > 1.3 || verse.marks[i - 1].advance > 1.3 {
                verse.marks[i].gap = verse.marks[i].gap.max(0.28);
            }
        }
        let span = |items: &[Mark]| items.iter().map(|m| m.advance + m.gap).sum::<f32>();
        let half = span(&verse.marks) * 0.5;
        let cut = rows
            .iter()
            .skip(1)
            .map(|r| r.start)
            .min_by(|&a, &b| {
                let cost = |i| (span(&verse.marks[..i]) - half).abs();
                cost(a).total_cmp(&cost(b))
            })
            .unwrap();
        rows = vec![0..cut, cut..n];
    }
    let count = rows.len() as f32;
    let dir = slot.side;
    let last = focus.end - 1;
    let hero = focus
        .clone()
        .max_by(|&a, &b| {
            let span = |i: usize| verse.marks[i].end - verse.marks[i].at;
            span(a).total_cmp(&span(b))
        })
        .unwrap_or(last);
    for (r, indices) in rows.into_iter().enumerate() {
        let u = (r as f32 + 0.5) / count - 0.5;
        // Dimension strings sit on pitched witness lines. The short lift
        // crosses the vanishing axis, with the long elevation underneath.
        let pitch = dir * 0.058;
        let (x, y, width, max_em, angle) = if slot.dial() {
            (0.5 - dir * 0.187, 0.49, 0.362, 0.253, -0.026 * dir)
        } else if memo {
            (0.464 - dir * 0.075, 0.307, 0.385, 0.226, -0.05 * dir)
        } else if sweep {
            // Clear the arch. Most of the track is below the horizon.
            let rise = if slot.subject == 4 { 0.182 } else { 0.262 };
            (0.497, rise, 0.605, 0.226, (-0.088f32).max(-0.218 / aspect))
        } else if slot.pair {
            let step = if slot.second { 1. } else { -1. };
            match slot.subject {
                5 => (
                    0.50 - dir * (0.207 - 0.012 * step),
                    0.478 + 0.152 * step,
                    0.353,
                    if step > 0. { 0.162 } else { 0.126 },
                    if step > 0. { -0.022 * dir } else { 0.106 * dir },
                ),
                4 => (
                    0.5 - dir * (0.182 - 0.028 * step),
                    0.404 + 0.148 * step,
                    0.378,
                    0.15,
                    -0.058 * dir,
                ),
                _ => (
                    0.50 - dir * (0.188 - 0.020 * step),
                    0.467 + 0.149 * step,
                    0.376,
                    if step > 0. { 0.169 } else { 0.139 },
                    -pitch * step * 1.19,
                ),
            }
        } else {
            let (x, width) = if slot.subject == 4 {
                (0.50 - dir * (0.211 - u * 0.063), 0.341)
            } else if compact {
                (0.5 - dir * (0.151 - u * 0.124), 0.50)
            } else if count == 1. && !study {
                (0.5 - dir * 0.156, 0.461)
            } else {
                (0.50 - dir * (0.192 - u * 0.079), 0.388)
            };
            let height = 0.648 / count;
            let scale = if indices.contains(&hero) {
                1.
            } else if compact {
                0.88
            } else {
                0.602
            };
            (
                x,
                0.465 + u * 0.575,
                width,
                (height * 0.76).min(0.293) * scale,
                pitch * (0.7 - u * 1.66),
            )
        };
        let mut length = 0.;
        for i in indices.clone() {
            let m = &mut verse.marks[i];
            m.run = r;
            m.main = focus.contains(&i);
            m.stamp = i == hero && (!slot.pair || slot.second);
            m.backed = false;
            if m.stamp && verse.cue.day && i > indices.start {
                m.gap += 0.090;
            }
            if i == indices.start {
                m.gap = 0.;
            } else if m.advance <= 1.15 {
                m.gap += if memo { 0.11 } else { 0.036 };
            }
            m.size = if i == hero {
                if memo {
                    1.09
                } else if m.advance <= 1.15 {
                    1.188
                } else {
                    1.106
                }
            } else if m.main {
                1.
            } else {
                0.88
            };
            length += m.gap + m.advance * m.size;
        }
        let em = (width * aspect / length.max(0.1)).min(max_em);
        let mut offset = -length * 0.5;
        for i in indices {
            let m = &mut verse.marks[i];
            let advance = m.advance * m.size;
            let u = (offset + m.gap + advance * 0.5) / length.max(0.01);
            let arc = if sweep {
                em * ((u * 0.89).powi(2) - 0.06)
            } else {
                0.
            };
            let local = rot([u * length * em, arc], angle);
            m.pos = [x + local[0] / aspect, y + local[1]];
            // A few degrees of variation for individual letters, never
            // reshape, rotate or space apart a connected word.
            if !memo && m.advance <= 1.15 {
                let drift = ((i + slot.number * 3) as f32 * 2.71).sin();
                m.pos[1] += 0.012 * em * drift;
                m.angle = angle + 0.012 * drift;
            } else {
                m.angle = angle;
            }
            m.size *= em;
            offset += m.gap + advance;
        }
    }
    verse
}

pub(super) struct Frame {
    draft: Draft,
    old: Slot,
    new: Slot,
    eye: Eye,
    pass: Passage,
    gestures: [Gesture; 2],
    first: usize,
}

// Combine continuous camera time with the actual sung syllables. Long held
// notes let a beam finish extending, while rapid notes release successive bays.
#[derive(Clone, Copy, Debug)]
struct Gesture {
    travel: f32,
    written: f32,
}

impl Gesture {
    fn at(lines: &[LoadedLine], index: usize, slot: Slot, time: f64, amount: f32) -> Self {
        let start = index - usize::from(slot.second);
        let lines = &lines[start..=start + usize::from(slot.pair)];
        Self::spanning(lines, slot, time, amount)
    }
    fn spanning(lines: &[LoadedLine], slot: Slot, time: f64, amount: f32) -> Self {
        let end = score::sung_end(lines.last().unwrap()).max(slot.at + 0.12);
        let travel = phase(slot.at - 0.85, end + 0.36, time);
        let written = lines
            .iter()
            .map(|l| {
                if l.words.is_empty() {
                    phase(l.start, score::sung_end(l).max(l.start + 0.12), time)
                } else {
                    l.words
                        .iter()
                        .map(|(a, b, _)| ramp(phase(a - 0.09, b.max(a + 0.12), time)))
                        .sum::<f32>()
                        / l.words.len() as f32
                }
            })
            .sum::<f32>()
            / lines.len() as f32;
        Self {
            travel: 0.52 + (travel - 0.52) * amount,
            written: if slot.dial() {
                1. + (written - 1.) * amount
            } else {
                1. + (0.74 * written + 0.26 * travel - 1.) * amount
            },
        }
    }
}
impl Book {
    fn gesture(&self, lines: &[LoadedLine], i: usize, time: f64, amount: f32) -> Gesture {
        let s = self.slots[i];
        if s.subject != 4 || s.rest {
            return Gesture::at(lines, i, s, time, amount);
        }
        // Sample the entire rail sequence, independently of which lyric is
        // currently on screen. The running stock must not restart mid-track.
        let mut a = i;
        let mut b = i;
        let same = |k: usize| {
            self.slots[k].subject == 4 && self.slots[k].side == s.side && !self.slots[k].rest
        };
        while a > 0 && same(a - 1) {
            a -= 1;
        }
        while b + 1 < lines.len() && same(b + 1) {
            b += 1;
        }
        Gesture::spanning(&lines[a..=b], self.slots[a], time, amount)
    }
}
impl Frame {
    fn take(&self, area: [f32; 4], clock: f32, rhythm: Motion) -> Take {
        let [_, h, top, body] = area;
        Take {
            time: (top + 0.5 * body) / h,
            phase: body / h,
            clock,
            rhythm,
            mapped: true,
            kind: self.pass.kind as u8,
            hit: rhythm.accent,
            scene: Some(Sample {
                shots: [0.; 4],
                lens: [0.; 4],
                title: [0.; 4],
                dark_ink: true,
            }),
            ..Default::default()
        }
    }
    fn project(&self, slot: Slot, point: Pt, area: [f32; 4]) -> Pt {
        let step = if slot.number == self.old.number {
            [0.; 2]
        } else {
            self.pass.kind.step()
        };
        // A clock and the following dome share an axis. Keep the countdown
        // on its own side of the dial while the camera travels to that axis.
        let arc = self.old.dial() || self.new.dial();
        let travel = if arc { 0.17 } else { 0.52 };
        let anchor = mul(self.pass.kind.step(), self.pass.mix);
        self.eye.project(point, between(anchor, step, travel), area)
    }
}

pub(super) fn compose(
    pages: Vec<Rc<Page>>,
    start: usize,
    active: usize,
    lines: &[LoadedLine],
    area: [f32; 4],
    time: f64,
    display: LyricDisplay,
    score: &Arrangement,
    music: Option<&SyncMap>,
) -> View {
    let book = score.book.get_or_init(|| Book::compile(lines, &score.cues));
    let [w, _, top, body] = area;
    let still = display.visual.reduced(display.reduced);
    let amount = display.visual.amplitude(still);
    let writing = display.word_reveal && !still;
    let slot_at = |i: usize| {
        let mut slot = book.slots[i];
        if display.visual.version == 2 {
            slot.side *= -1.;
        }
        slot
    };
    let pass = Passage::sample(
        lines,
        &score.cues,
        book,
        active,
        time,
        amount,
        display.visual.version == 2,
    );
    let old = slot_at(pass.from);
    let new = slot_at(pass.to);
    let verse_at = |i: usize| {
        pages[i - start].inscription.get_or_init(|| {
            Verse::build(
                &pages[i - start],
                w / body.max(1.),
                &lines[i],
                score.cues[i],
                false,
                Some(slot_at(i)),
            )
        })
    };
    let eye = Eye::follow(
        (verse_at(pass.from), old),
        (verse_at(pass.to), new),
        pass,
        time,
        amount,
        w / area[1],
    );
    let frame = Frame {
        draft: Draft::from_cover(display.album),
        old,
        new,
        eye,
        pass,
        gestures: [
            book.gesture(lines, pass.from, time, amount),
            book.gesture(lines, pass.to, time, amount),
        ],
        first: start,
    };
    let rhythm = if still {
        Motion::default()
    } else {
        music.map_or_else(Motion::default, |m| m.motion(time))
    };
    let take = frame.take(area, time as f32 * amount, rhythm);
    let mut words = vec![];
    let mut visibility = 0.;
    for page in 0..pages.len() {
        let i = start + page;
        let slot = slot_at(i);
        if slot.number != old.number && slot.number != new.number {
            continue;
        }
        let clip = [0., w];
        let verse = verse_at(i);
        let preview = if still {
            0.
        } else if i == pass.to && i != pass.from {
            1.05
        } else {
            0.22
        };
        if slot.rest || time < verse.start - preview {
            continue;
        }
        let tail = score::sung_end(&lines[if slot.pair && !slot.second { i + 1 } else { i }]);
        let opacity = if still {
            if time > tail + 1. { 0. } else { 1. }
        } else {
            ramp(phase(verse.start - preview, verse.start, time))
                * (1. - ramp(phase(tail + 0.62, tail + 1.36, time)))
        };
        let opacity = if old.number != new.number {
            if slot.number == old.number {
                opacity * (1. - ramp((pass.mix - 0.24) / 0.48))
            } else {
                opacity * ramp((pass.mix - 0.25) / 0.47)
            }
        } else {
            opacity
        };
        if i == active {
            visibility = opacity
                * if pass.kind == Move::Hold {
                    1.
                } else if active == pass.from {
                    1. - ramp(pass.mix)
                } else {
                    ramp(pass.mix)
                };
        }
        if opacity < 0.001 {
            continue;
        }
        // Leave the previous line on the sheet in dry ink. The
        // incoming line is first pencilled, then filled in in singing order.
        let dry = if slot.pair && !slot.second {
            let next = lines[i + 1].start;
            if still {
                f32::from(time >= next)
            } else {
                ramp(phase(next - 0.17, next + 0.36, time))
            }
        } else {
            0.
        };
        for m in &verse.marks {
            let secs = ((m.end - m.at) * 0.44).clamp(0.105, 0.25);
            let written = if writing {
                ramp(phase(m.at - secs * 0.48, m.at + secs, time))
            } else {
                1.
            };
            let heat = if writing {
                ramp(phase(m.at - 0.085, m.at + 0.032, time))
                    * (1. - ramp(phase(m.end, m.end + 0.27, time)))
            } else {
                0.
            };
            let accent = heat * amount * (0.034 + rhythm.accent * 0.036);
            let em = body * m.size * (1. + accent / m.advance.max(1.)) * eye.zoom;
            let center = frame.project(slot, [w * m.pos[0], top + body * m.pos[1]], area);
            if center[1] < -em || center[1] > area[1] + em {
                continue;
            }
            words.push(Printed {
                page,
                mark: *m,
                clip,
                day: verse.cue.day,
                center: [center[0], center[1] - em * accent * 0.5],
                em,
                angle: m.angle + eye.angle,
                heat,
                late: written,
                alpha: opacity * (1. - 0.29 * dry),
                stamp_opacity: if writing {
                    ramp(phase(m.at, m.end.min(m.at + 0.84), time))
                } else {
                    1.
                },
            });
        }
    }
    View {
        pages,
        words,
        rules: vec![],
        area,
        time,
        visibility,
        take,
        book: Some(frame),
    }
}

pub(super) fn instrumental(
    display: LyricDisplay,
    w: f32,
    h: f32,
    now: f64,
    rhythm: Motion,
) -> AnyElement {
    let site = Slot {
        number: 1,
        stock: Stock::Instrument,
        script: Script::Lines,
        subject: 3,
        at: 0.,
        side: 1.,
        pair: false,
        second: false,
        rest: true,
    };
    let frame = Frame {
        draft: Draft::from_cover(display.album),
        eye: Eye::FLAT,
        pass: Passage {
            from: 0,
            to: 0,
            kind: Move::Hold,
            mix: 0.,
        },
        old: site,
        new: site,
        first: 0,
        gestures: [Gesture {
            travel: 0.5,
            written: 1.,
        }; 2],
    };
    let area = [w, h, 0., h];
    let take = frame.take(
        area,
        now as f32 * display.visual.amplitude(display.reduced),
        rhythm,
    );
    View {
        pages: vec![],
        words: vec![],
        rules: vec![],
        area,
        time: now,
        visibility: 0.,
        take,
        book: Some(frame),
    }
    .render(display, |_, _, _| {})
    .into_any_element()
}

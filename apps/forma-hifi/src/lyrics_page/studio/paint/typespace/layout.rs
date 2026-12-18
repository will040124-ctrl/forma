//! Resolve measured words to a fixed layout in page coordinates.
//! Different views of the same page share the marks and the press rules.
use super::*;

// Short lines use dictionary boundaries and complete timed words. Do this
// once when the composited page enters the cache, never in the paint loop.
pub(super) fn short_break(line: &LoadedLine, marks: &[Mark]) -> Option<usize> {
    let text = line.text.trim();
    let cells = graphemes(text);
    let n = marks.len();
    if cells.len() != n || !(4..=12).contains(&n) {
        return None;
    }
    let words = timing::word_ranges(text, &cells);
    let mut tied = vec![false; n + 1];
    if line.words.len() > 1
        && line
            .words
            .iter()
            .flat_map(|(_, _, word)| word.bytes())
            .eq(text.bytes())
    {
        let mut bytes = 0;
        let mut start = 0;
        for (_, _, word) in &line.words {
            bytes += word.len();
            let stop = cells.partition_point(|c| c.end <= bytes);
            if stop > start + 1 {
                tied[start + 1..stop].fill(true);
            }
            start = stop;
        }
    }
    let cost = |i: usize| {
        let prev = &text[cells[i - 1].clone()];
        let next = &text[cells[i].clone()];
        let pause = (marks[i].at - marks[i - 1].end).clamp(0., 0.35);
        let mut score = (i as f64 / n as f64 - 0.598).abs() - pause * 1.8;
        if !words.iter().any(|w| w.end == i) {
            score += 0.156;
        }
        if prev.ends_with(['了', '着', '过', '過', 'を', 'が', 'は', 'に']) {
            score -= 0.188;
        }
        if next.starts_with(['的', '了', '着', '吧', 'を', 'の', 'が', 'は', 'に', 'と'])
            || prev.ends_with(['把', '被', '和', '与', '的', '在', '一', '第', 'の'])
        {
            score += 0.25;
        }
        score
    };
    (2..=n - 2)
        .filter(|&i| !tied[i])
        .min_by(|&a, &b| cost(a).total_cmp(&cost(b)))
}

// Steps may introduce a third line, but never at the price of severing a
// sung word. Leading and trailing groups must contain at least two cells.
fn steps(line: &LoadedLine, n: usize) -> Option<[usize; 2]> {
    // Three small footprints work for short, regular metre. For a longer
    // clause keep the stronger of the two breaks. Forcing a third line
    // there is likely to strand a particle or cut a noun in half.
    if !(6..=8).contains(&n) {
        return None;
    }
    let text = line.text.trim();
    let cells = graphemes(text);
    if cells.len() != n {
        return None;
    }
    let mut cuts = timing::word_ranges(text, &cells)
        .iter()
        .map(|w| w.end)
        .collect::<Vec<_>>();
    if line.words.len() > 1
        && line
            .words
            .iter()
            .flat_map(|(_, _, s)| s.bytes())
            .eq(text.bytes())
    {
        let mut byte = 0;
        let edges = line
            .words
            .iter()
            .map(|w| {
                byte += w.2.len();
                byte
            })
            .collect::<Vec<_>>();
        cuts.retain(|&i| i > 0 && i < n && edges.contains(&cells[i - 1].end));
    }
    cuts.retain(|&i| {
        i >= 2
            && i <= n - 2
            && !text[cells[i].clone()]
                .starts_with(['了', '的', '着', '过', '過', 'が', 'を', 'は', 'に', 'の'])
            && !text[cells[i - 1].clone()].ends_with(['的', '把', '被', '第', '一', 'の'])
    });
    cuts.iter()
        .flat_map(|&a| cuts.iter().map(move |&b| [a, b]))
        .filter(|[a, b]| *b >= *a + 2)
        .min_by_key(|[a, b]| (a * 3).abs_diff(n) + (b * 3).abs_diff(n * 2))
}

// The shared shaper keeps up to four groups even in a short sentence.
// Rejoin at explicit spaces and retain word boundaries for line breaking.
// Measure in ems so the same sentence works across device scale factors.
fn compact_rows(
    page: &Page,
    line: &LoadedLine,
    marks: &mut [Mark],
    groups: &mut Vec<Range<usize>>,
    aspect: f32,
) {
    if groups.len() < 3 || !line.text.contains(char::is_whitespace) {
        return;
    }
    let glyph = |m: &Mark| -> &str { &page.pieces[m.piece].letters()[m.glyph].shape.text };
    let mut rest = line.text.trim_start();
    let mut width = 0.;
    let mut edges = vec![];
    for i in 0..marks.len() {
        let before = rest;
        rest = rest.trim_start();
        let Some(after) = rest.strip_prefix(glyph(&marks[i])) else {
            return;
        };
        if before.len() != rest.len() && i > 0 {
            marks[i].gap = 0.35;
            edges.push((i, width));
        }
        width += marks[i].advance + marks[i].gap;
        rest = after;
    }
    if !rest.trim().is_empty() || width > (aspect * 7.8).clamp(7., 14.) {
        return;
    }
    let cost = |(i, x): (usize, f32)| {
        let a = glyph(&marks[i - 1]);
        let b = glyph(&marks[i]);
        let weak = matches!(
            a.to_ascii_lowercase().as_str(),
            "a" | "an"
                | "in"
                | "of"
                | "on"
                | "the"
                | "to"
                | "at"
                | "à"
                | "de"
                | "le"
                | "la"
                | "и"
                | "в"
        );
        let script = a.chars().any(timing::cjk) != b.chars().any(timing::cjk);
        let pause = (marks[i].at - marks[i - 1].end).clamp(0., 0.32) as f32;
        (x / width - 0.46).abs() - pause
            + if weak {
                0.33
            } else if script {
                -0.31
            } else {
                0.
            }
    };
    if let Some((i, _)) = edges
        .into_iter()
        .min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
    {
        *groups = vec![0..i, i..marks.len()];
    }
}

impl Verse {
    pub(super) fn build(
        page: &Page,
        aspect: f32,
        line: &LoadedLine,
        mut cue: Cue,
        alternate: bool,
        sheet: Option<journal::Slot>,
    ) -> Self {
        // Mirror the blocking and direction of travel, never the lettering
        // or its reading order. Version changes also change the page key.
        let side = if alternate { -1. } else { 1. };
        cue.center[0] *= side;
        let mut marks = Vec::new();
        let mut groups = Vec::new();
        let mut vertical = true;
        for (piece, p) in page.pieces.iter().enumerate() {
            let a = marks.len();
            for (glyph, g) in p.letters().iter().enumerate() {
                let east = g
                    .shape
                    .text
                    .chars()
                    .all(|c| timing::cjk(c) && !fonts::hangul(c));
                vertical &= east;
                marks.push(Mark {
                    piece,
                    backed: false,
                    run: 0,
                    stamp: false,
                    glyph,
                    at: g.start,
                    end: g.end,
                    advance: (g.width / (p.place.font * g.art.scale).max(0.1)).max(0.28),
                    // Recover explicit spaces from shaping, including the
                    // gaps between groups of separately timed Hangul syllables.
                    gap: if glyph == 0 {
                        0.
                    } else {
                        let last = &p.letters()[glyph - 1];
                        ((g.x - last.x - (g.width + last.width) * 0.5) / p.place.font.max(0.1))
                            .clamp(0., 1.)
                    },
                    pos: [0.; 2],
                    size: 0.,
                    angle: 0.,
                    main: false,
                });
            }
            if marks.len() > a && !p.vertical {
                groups.push(a..marks.len());
            }
        }
        let n = marks.len();
        if n > 0 && groups.iter().map(|g| g.len()).sum::<usize>() != n {
            groups.clear();
            groups.push(0..n);
        }
        let span = page.end - page.start;
        let mut v = Self {
            marks,
            extent: [0.; 2],
            aspect,
            cue,
            runs: Vec::new(),
            center: [
                cue.center[0] * (aspect / 1.7).clamp(0.38, 1.),
                cue.center[1],
            ],
            start: page.start,
            end: page.end,
            tilt: 0.,
            zoom: 1.,
        };
        if n == 0 {
            return v;
        }
        if vertical && (4..=12).contains(&n) {
            groups.clear();
            if cue.form == Form::Steps
                && let Some([a, b]) = steps(line, n)
            {
                groups.extend([0..a, a..b, b..n]);
            } else if let Some(cut) = short_break(line, &v.marks) {
                groups.extend([0..cut, cut..n]);
            } else {
                groups.push(0..n);
            }
        }
        if !vertical {
            compact_rows(page, line, &mut v.marks, &mut groups, aspect);
        }
        // Emphasis depends on the sung lengths, not on line order.
        let value = |r: &Range<usize>| {
            let duration = (v.marks[r.end - 1].end - v.marks[r.start].at).max(0.);
            let hold = v.marks[r.clone()]
                .iter()
                .map(|m| m.end - m.at)
                .fold(0., f64::max);
            hold * 1.35 + duration.sqrt() * 0.53 + if r.end == n { 0.20 } else { 0. }
        };
        let lead = (0..groups.len())
            .max_by(|&a, &b| value(&groups[a]).total_cmp(&value(&groups[b])))
            .unwrap();
        if let Some(slot) = sheet {
            return journal::layout(v, groups, lead, slot);
        }
        let print = cue.form == Form::Print;
        let tower = vertical && n <= 3 && span > 1.1 && !print;
        let turn =
            cue.form == Form::Pivot && vertical && groups.len() == 2 && groups[lead].len() <= 3;
        let flow = groups.len() == 1 || (cue.form == Form::Ribbon && groups.len() == 2);
        v.tilt = side
            * match cue.form {
                Form::Pivot if tower => 0.,
                Form::Pivot => -0.042,
                Form::Ribbon => -0.127,
                Form::Print => 0.056,
                Form::Steps => -0.024,
            };
        let count = groups.len();
        let mut ext = [0.025f32; 2];
        let mut place = |r: Range<usize>,
                         center: Pt,
                         max_w: f32,
                         em: f32,
                         column: bool,
                         main: bool,
                         angle: f32| {
            let line = &mut v.marks[r];
            let beat = line
                .iter()
                .map(|m| (m.end - m.at) as f32)
                .fold(0.12f32, f32::max);
            let backed = !main
                && !column
                && !tower
                && matches!(cue.form, Form::Ribbon | Form::Print)
                && (count <= 2 || v.runs.is_empty());
            let mut width = 0.;
            for (j, m) in line.iter_mut().enumerate() {
                let relative = ((m.end - m.at) as f32 / beat).clamp(0., 1.);
                m.size = em * (0.82 + 0.23 * relative);
                m.main = main;
                m.run = v.runs.len();
                m.backed = backed;
                m.gap = if column || j == 0 {
                    0.
                } else if m.gap > 0.20 {
                    m.gap.max(0.35)
                } else {
                    m.gap.max(0.022)
                };
                width += m.size * (if column { 0.97 } else { m.advance + m.gap });
            }
            let factor = (max_w / width.max(0.01)).min(1.);
            let mut u = -0.5 * width * factor;
            let axis = if column {
                [0., 1.]
            } else {
                rot([1., 0.], angle)
            };
            let normal = [-axis[1], axis[0]];
            for (j, m) in line.iter_mut().enumerate() {
                m.size *= factor;
                let pitch = m.size * (if column { 0.97 } else { m.advance });
                u += m.gap * m.size;
                let wave = if vertical {
                    ((j + cue.section * 3) as f32 * 1.8).sin()
                        * if backed { 0.008 } else { 0.046 }
                        * m.size
                } else {
                    0.
                };
                m.pos = add(center, add(mul(axis, u + pitch * 0.5), mul(normal, wave)));
                m.angle = angle
                    + if vertical {
                        wave / m.size.max(0.001) * 0.7
                    } else {
                        0.
                    };
                let (s, c) = m.angle.abs().sin_cos();
                let pad = if backed { 0.65 } else { 0.54 };
                ext[0] = ext[0].max(m.pos[0].abs() + pad * m.size * (m.advance * c + s));
                ext[1] = ext[1].max(m.pos[1].abs() + pad * m.size * (c + m.advance * s));
                u += pitch;
            }
            if backed {
                let margin = em * factor * 0.72;
                for sign in [-1., 1.] {
                    let edge = add(center, mul(axis, (u + 0.024 + margin * 0.27) * sign));
                    for i in 0..2 {
                        ext[i] = ext[i].max(edge[i].abs() + normal[i].abs() * margin);
                    }
                }
            }
            let side = if column { -0.62 } else { 0.64 };
            let anchor = if backed {
                center
            } else {
                add(center, mul(normal, em * factor * side))
            };
            v.runs.push(Run {
                a: add(anchor, mul(axis, -u - 0.024)),
                b: add(anchor, mul(axis, u + 0.024)),
                band: if backed { em * factor * 0.657 } else { 0. },
                at: line[0].at,
                end: line.last().unwrap().end,
                main,
            });
        };
        let width = (aspect * 0.79).min(1.52);
        if tower {
            place(
                0..n,
                [0., 0.],
                0.67,
                if n == 1 { 0.48 } else { 0.34 },
                true,
                true,
                0.,
            );
        } else if turn {
            for (j, r) in groups.into_iter().enumerate() {
                let sign = side * if lead == 0 { -1. } else { 1. };
                if j == lead {
                    place(r, [0.18 * sign, 0.], 0.66, 0.305, true, true, 0.);
                } else {
                    place(
                        r,
                        [-0.27 * sign, 0.11 * sign],
                        0.52,
                        0.142,
                        false,
                        false,
                        -0.025,
                    );
                }
            }
        } else if flow {
            if groups.len() == 1 {
                place(0..n, [0., 0.], width, 0.238, false, true, -0.012);
            } else {
                let lead_width = width * 0.59;
                for (j, r) in groups.into_iter().enumerate() {
                    let major = j == lead;
                    let sign = if j == 0 { -1. } else { 1. };
                    let col = if major { lead_width } else { width * 0.34 };
                    place(
                        r,
                        [sign * (width - col) * 0.5, sign * 0.035],
                        col,
                        if major { 0.255 } else { 0.156 },
                        false,
                        major,
                        0.,
                    );
                }
            }
        } else {
            let flip = if cue.center[0].is_sign_negative() {
                -1.
            } else {
                1.
            };
            for (j, r) in groups.into_iter().enumerate() {
                let major = j == lead;
                let t = j as f32 / (count - 1) as f32 - 0.5;
                let y = t
                    * (count - 1) as f32
                    * match count {
                        2 if print => 0.294,
                        2 => 0.26,
                        3 => 0.202,
                        _ => 0.163,
                    };
                let x = t * flip * width * if count < 4 { 0.31 } else { 0.20 };
                let em = match (major, count) {
                    (true, 2) => {
                        if print {
                            0.31
                        } else {
                            0.255
                        }
                    }
                    (true, 3) => 0.205,
                    (true, _) => 0.158,
                    (_, 2) => 0.146,
                    (_, 3) => 0.112 + 0.020 * j as f32,
                    (_, _) => 0.106,
                };
                let angle = if print && count == 2 {
                    if major { -0.074 } else { -0.143 }
                } else {
                    0.
                };
                place(r, [x, y], width * 0.83, em, false, major, side * angle);
            }
        }
        // Choose a single watermark once, before activation scales kick in.
        // Otherwise the page background changes glyph mid-syllable.
        if print
            && let Some(mark) = v
                .marks
                .iter_mut()
                .filter(|m| m.main && m.advance < 1.6)
                .max_by(|a, b| (a.end - a.at).total_cmp(&(b.end - b.at)))
        {
            mark.stamp = true;
        }
        v.extent = ext;
        v.zoom = (0.398 * aspect / ext[0])
            .min(0.376 / ext[1])
            .clamp(0.16, 1.34);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_long_modifier_uses_the_main_break_instead_of_three_fragments() {
        let verse = LoadedLine {
            text: "晨风吹过空荡的站台".into(),
            ..Default::default()
        };
        assert_eq!(steps(&verse, 9), None);
        let slow = LoadedLine {
            text: "月亮忘了潮汐".into(),
            ..Default::default()
        };
        assert_eq!(steps(&slow, 6), Some([2, 4]));
    }
}

//! Star-chart and notebook typography. The score itself is the scenery. Nearby
//! verses keep stable world coordinates. The camera, accents, painting and
//! input sample a single absolute timestamp; no spring state survives a seek.
use super::*;
use crate::lyrics_page::studio::reels::{Pigments, Take, cinema::Sample};
use std::sync::OnceLock;
mod camera;
mod journal;
mod layout;
mod paper;
mod press;
pub(in crate::lyrics_page::studio) mod score;
use crate::music_map::{Motion, SyncMap};
use camera::tracking;
use score::{Arrangement, Cue, Form};

/// The old audition switch remains a shortcut. Normal playback selects
/// Orbit explicitly and may return to Coast without changing other scenes.

pub(in crate::lyrics_page::studio) fn enabled(style: LyricStyle) -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    matches!(style, LyricStyle::Orbit | LyricStyle::Journal)
        || style == LyricStyle::Coast
            && *ENABLED.get_or_init(|| {
                if cfg!(test) {
                    std::env::var_os("FORMA_PV_TYPE_STAGE").is_some()
                } else {
                    std::env::args_os().any(|a| a == "--type-stage")
                }
            })
}

type Pt = [f32; 2];
fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Pt, s: f32) -> Pt {
    [a[0] * s, a[1] * s]
}
fn between(a: Pt, b: Pt, k: f32) -> Pt {
    add(mul(a, 1. - k), mul(b, k))
}
fn rot([x, y]: Pt, a: f32) -> Pt {
    let (s, c) = a.sin_cos();
    [x * c - y * s, y * c + x * s]
}
fn ramp(v: f32) -> f32 {
    let f = v.clamp(0., 1.);
    f * f * (3. - 2. * f)
}
fn phase(a: f64, b: f64, t: f64) -> f32 {
    ((t - a) / (b - a).max(0.001)).clamp(0., 1.) as f32
}

#[derive(Clone, Copy)]
struct Mark {
    run: usize,
    stamp: bool,
    backed: bool,
    piece: usize,
    glyph: usize,
    at: f64,
    end: f64,
    advance: f32,
    gap: f32,
    pos: Pt,
    size: f32,
    angle: f32,
    main: bool,
}
struct Run {
    band: f32,
    a: Pt,
    b: Pt,
    at: f64,
    end: f64,
    main: bool,
}
pub(in crate::lyrics_page::studio) struct Verse {
    extent: Pt,
    aspect: f32,
    cue: Cue,
    marks: Vec<Mark>,
    runs: Vec<Run>,
    center: Pt,
    start: f64,
    end: f64,
    tilt: f32,
    zoom: f32,
}

#[derive(Clone, Copy, Debug)]
struct Lens {
    energy: f32,
    center: Pt,
    sun: (Pt, f32),
    day: f32,
    angle: f32,
    zoom: f32,
}
struct Printed {
    stamp_opacity: f32,
    day: bool,
    page: usize,
    mark: Mark,
    center: Pt,
    angle: f32,
    em: f32,
    alpha: f32,
    heat: f32,
    late: f32,
    clip: Pt,
}
struct Line {
    band: f32,
    day: bool,
    a: Pt,
    b: Pt,
    alpha: f32,
    progress: f32,
    main: bool,
}
pub(in crate::lyrics_page::studio) struct View {
    pages: Vec<Rc<Page>>,
    words: Vec<Printed>,
    rules: Vec<Line>,
    area: [f32; 4],
    time: f64,
    visibility: f32,
    take: Take,
    book: Option<journal::Frame>,
}

impl View {
    pub(in crate::lyrics_page::studio) fn new(
        pages: Vec<Rc<Page>>,
        start: usize,
        active: usize,
        lines: &[LoadedLine],
        area: [f32; 4],
        time: f64,
        display: LyricDisplay,
        score: &Arrangement,
        music: Option<&SyncMap>,
    ) -> Self {
        if display.style == LyricStyle::Journal {
            return journal::compose(
                pages, start, active, lines, area, time, display, score, music,
            );
        }
        let [w, h, top, body] = area;
        let body = body.max(1.);
        let i = active - start;
        let verses = pages
            .iter()
            .enumerate()
            .map(|(n, p)| {
                p.inscription.get_or_init(|| {
                    Verse::build(
                        p,
                        w / body,
                        &lines[start + n],
                        score.cues[start + n],
                        display.visual.version == 2,
                        None,
                    )
                })
            })
            .collect::<Vec<_>>();
        let now = &verses[i];
        let still = display.reduced;
        let amount = display.visual.amplitude(still);
        let cam = if still {
            Lens {
                energy: 0.,
                center: now.center,
                sun: (now.center, 0.),
                day: 0.,
                angle: 0.,
                zoom: now.zoom,
            }
        } else {
            tracking(&verses, i, time, amount)
        };
        let middle = [w * 0.5, top + body * 0.5];
        let k = cam.zoom * body;
        let project = |center: Pt, p: Pt| {
            add(
                middle,
                mul(rot(add(add(center, p), mul(cam.center, -1.)), cam.angle), k),
            )
        };
        let mut words = vec![];
        let mut rules = vec![];
        let mut poses = Vec::with_capacity(4);
        let mut syllable = [0.; 4];
        let mut phoneme = 0.;
        let mut prev = f64::NEG_INFINITY;
        let played = if still {
            0.
        } else {
            phase(now.start, now.end, time)
        };
        let rhythm = if still {
            Motion::default()
        } else {
            music.map_or_else(Motion::default, |m| m.motion(time))
        };
        let mut any_voice = 0.0f32;
        let mut visibility = 0.;
        for (j, s) in verses.iter().enumerate() {
            if still && j != i {
                continue;
            }
            let end = s.marks.last().map_or(s.end, |m| m.end);
            let tail = (end + 0.25).min(s.end);
            if time < s.start - 1.38 || time > tail + 2.35 || s.marks.is_empty() {
                continue;
            }
            let cross = if still {
                if time >= s.start && time <= tail {
                    1.
                } else {
                    0.
                }
            } else {
                ramp(phase(s.start - 0.26, s.start + 0.16, time))
                    * (1. - ramp(phase(tail - 0.12, tail + 0.38, time)))
            };
            any_voice = any_voice.max(
                ramp(phase(s.start - 0.96, s.start - 0.38, time))
                    * (1. - ramp(phase(tail + 0.24, tail + 1.09, time))),
            );
            if i == j {
                visibility = cross;
            }
            let exposure = if still {
                cross
            } else {
                (0.17 + 0.83 * cross)
                    * ramp(phase(s.start - 1.38, s.start - 0.48, time))
                    * (1. - ramp(phase(tail + 1.25, tail + 2.35, time)))
            };
            if exposure < 0.005 {
                continue;
            }
            poses.clear();
            for r in &s.runs {
                let pose = paper::Pose::sample(r, s.cue.day, time, !still && display.word_reveal)
                    .attenuate(amount);
                poses.push(pose);
                if pose.opacity < 0.001 {
                    continue;
                }
                let progress = if still {
                    1.
                } else {
                    ramp(phase(r.at - 0.14, r.end, time))
                };
                let a = project(s.center, pose.place(r.a));
                let b = project(s.center, pose.place(r.b));
                let band = if still { 0. } else { r.band * k };
                if a[1].min(b[1]) > top + body + band || a[1].max(b[1]) < top - band {
                    continue;
                }
                rules.push(Line {
                    band,
                    day: s.cue.day,
                    a,
                    b,
                    main: r.main,
                    alpha: exposure * pose.opacity,
                    progress,
                });
            }
            for m in &s.marks {
                let sung = phase(m.at, m.end, time);
                let age = (time - m.at) as f32;
                let intro = if still || !display.word_reveal {
                    1.
                } else {
                    let secs = ((m.end - m.at) * 0.43).clamp(0.095, 0.19);
                    ramp(phase(m.at - secs * 0.80, m.at + secs, time))
                };
                // Upcoming words remain still at their final size. Movement
                // only happens around the onset, with less stretch for long runs.
                let strength = m.advance.max(1.).recip();
                let lead = amount * 4. * intro * (1. - intro) * strength;
                let heat = if still || !display.word_reveal {
                    0.
                } else {
                    ramp(phase(m.at - 0.08, m.at + 0.028, time))
                        * (1. - ramp(phase(m.end - 0.015, m.end + 0.325, time)))
                };
                let forecast = match s.cue.form {
                    Form::Steps => 0.056,
                    Form::Pivot => 0.095,
                    _ => 0.20,
                };
                let pose = poses[m.run];
                let alpha = exposure
                    * pose.opacity
                    * (forecast + (1. - forecast) * ramp((intro * 1.55).min(1.)));
                if alpha < 0.008 {
                    continue;
                }
                let live = if still { 0. } else { cross };
                let beat = if age >= 0. {
                    (-age * 6.7).exp() * (age * 16.).sin() * live
                } else {
                    0.
                };
                let impulse = heat * live;
                let kick = impulse * rhythm.accent * s.cue.energy;
                let em = k
                    * m.size
                    * (1.
                        + amount * strength * (0.055 * impulse + 0.046 * beat + 0.045 * kick)
                        + 0.035 * lead * live);
                let mut center = project(s.center, pose.place(m.pos));
                let dir = if m.main { -1. } else { 1. };
                let pickup = if m.backed {
                    [0., 0.035]
                } else {
                    match s.cue.form {
                        Form::Steps => [0., 0.235],
                        Form::Ribbon => [0.10, 0.061],
                        Form::Pivot => [dir * 0.165, 0.024],
                        Form::Print => [dir * 0.055, -0.146],
                    }
                };
                center = add(center, mul(rot(pickup, cam.angle), em * lead * live));
                center[1] -= amount * em * 0.025 * beat * live;
                let reach = em * m.advance.max(1.);
                if center[0] < -reach
                    || center[0] > w + reach
                    || center[1] < top - em
                    || center[1] > top + body + em
                {
                    continue;
                }
                let angle = cam.angle + pose.angle + m.angle + dir * lead * live * 0.054;
                if !still && m.at <= time && time <= m.end + 0.3 && m.at >= prev {
                    prev = m.at;
                    syllable = [center[0] / w, center[1] / h, em / h, impulse];
                    phoneme = sung;
                }
                words.push(Printed {
                    stamp_opacity: cross * ramp(phase(s.start + 0.15, s.start + 0.64, time)),
                    page: j,
                    day: s.cue.day,
                    mark: Mark {
                        backed: m.backed && !still,
                        ..*m
                    },
                    center,
                    angle,
                    em,
                    alpha,
                    heat: impulse,
                    late: lead * live,
                    clip: [0., w],
                });
            }
        }
        let sun = project(cam.sun.0, [0., 0.]);
        let rest = if still { 0. } else { 1. - any_voice };
        let take = Take {
            rhythm,
            mapped: true,
            hit: rhythm.accent,
            phase: cam.energy,
            words: [cam.day, sun[0] / w, sun[1] / h, cam.sun.1 * k / h],
            caption: if display.translation || display.romanization {
                -(top + body) / h
            } else {
                0.
            },
            legibility: visibility,
            scene: Some(Sample {
                shots: [rest, cam.center[0], cam.center[1], k / h],
                lens: [phoneme, played, cam.angle, middle[1] / h],
                title: [0.; 4],
                dark_ink: false,
            }),
            clock: time as f32 * amount,
            syllable,
            ..Default::default()
        };
        Self {
            pages,
            words,
            rules,
            area,
            time,
            visibility,
            take,
            book: None,
        }
    }

    pub(in crate::lyrics_page::studio) fn caption_alpha(&self) -> f32 {
        self.visibility
    }

    fn letter(&self, p: &Printed) -> (&Letter, f32) {
        let piece = &self.pages[p.page].pieces[p.mark.piece];
        let g = &piece.letters()[p.mark.glyph];
        (g, piece.place.font * g.art.scale)
    }

    pub(in crate::lyrics_page::studio) fn render(
        self,
        display: LyricDisplay,
        seek: impl Fn(f64, &mut Window, &mut App) + Clone + 'static,
    ) -> gpui::Div {
        let [w, h, top, body] = self.area;
        let mut targets = Vec::new();
        for p in &self.words {
            if p.alpha < 0.35
                || (display.word_reveal && !display.reduced && p.mark.at > self.time + 0.025)
            {
                continue;
            }
            let (g, _) = self.letter(p);
            let line = &self.pages[p.page];
            let index = line.pieces[..p.mark.piece]
                .iter()
                .map(|q| q.letters.len())
                .sum::<usize>()
                + p.mark.glyph;
            let key = (line.lines.start << (usize::BITS / 2)) | index;
            let dx = 0.48 * p.em * p.mark.advance;
            let dy = 0.50 * p.em;
            let l = (p.center[0] - dx).max(p.clip[0]);
            let r = (p.center[0] + dx).min(p.clip[1]);
            let t = (p.center[1] - dy).max(top);
            let b = (p.center[1] + dy).min(top + body);
            if l >= r || t >= b {
                continue;
            }
            let at = g.start;
            let seek = seek.clone();
            targets.push(
                div()
                    .id(gpui::ElementId::named_usize("type-note", key))
                    .absolute()
                    .left(px(l))
                    .top(px(t))
                    .w(px(r - l))
                    .h(px(b - t))
                    .role(gpui::Role::Button)
                    .aria_label(g.shape.text.clone())
                    .cursor_pointer()
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, win, cx| {
                        cx.stop_propagation();
                        seek(at, win, cx);
                    }),
            );
        }
        let inks = Inks::new(display.style, display.album[2]);
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, win, cx| {
                        let mut scene =
                            Canvas::new(bounds.origin, w, h, win, cx, inks, self.time, display);
                        if let Some(book) = &self.book {
                            scene.journal(&self, book);
                        } else {
                            scene.engrave(&self);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(targets)
    }
}

/// Empty tracks use the same GPU pipeline. No fabricated lyric pages or
/// decoder state are needed to reproduce an instrumental frame after a seek.
pub(in crate::lyrics_page::studio) fn instrumental(
    display: LyricDisplay,
    w: f32,
    h: f32,
    now: f64,
    music: Option<&crate::music_map::MusicMap>,
) -> AnyElement {
    let t = now as f32 * display.visual.amplitude(display.reduced);
    let rhythm = if display.reduced {
        Motion::default()
    } else {
        music.map_or_else(Motion::default, |m| m.sample(now))
    };
    if display.style == LyricStyle::Journal {
        return journal::instrumental(display, w, h, now, rhythm);
    }
    let size = (w / h.max(1.)).clamp(0.58, 1.);
    let take = Take {
        mapped: true,
        rhythm,
        clock: t,
        hit: rhythm.accent,
        phase: 0.63,
        words: [0., 0.5, 0.5, 0.36 * size],
        scene: Some(Sample {
            shots: [
                1.,
                t * 0.024,
                (t * 0.082).sin() * 0.34,
                0.88 + 0.11 * (t * 0.26).cos(),
            ],
            lens: [
                0.,
                0.5 + 0.5 * (t * 0.42).sin(),
                0.15 * (t * 0.15).sin(),
                0.50,
            ],
            title: [0.; 4],
            dark_ink: false,
        }),
        ..Default::default()
    };
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, win, _| {
            let ink = press::palette(display.album);
            if !reels::native::paint(win, bounds, display, take, display.song_id, ink) {
                win.paint_quad(gpui::fill(bounds, rgb(ink.ink)));
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::layout::short_break;
    use super::*;
    #[test]
    fn phrase_boundary_protects_timed_words_and_a_short_noun() {
        let mut line = LoadedLine {
            text: "末班车过站".into(),
            ..Default::default()
        };
        let notes = (0..5)
            .map(|i| Mark {
                piece: 0,
                run: 0,
                stamp: false,
                backed: false,
                glyph: i,
                at: i as f64,
                end: i as f64 + 1.,
                advance: 1.,
                gap: 0.03,
                pos: [0.; 2],
                size: 0.1,
                angle: 0.,
                main: false,
            })
            .collect::<Vec<_>>();
        assert_eq!(short_break(&line, &notes), Some(3));
        let mut longer = notes.clone();
        longer.extend_from_slice(&notes[1..]);
        for (i, m) in longer.iter_mut().enumerate() {
            m.at = i as f64;
            m.end = m.at + 1.;
        }
        line.text = "晨风吹过空荡的站台".into();
        assert_eq!(short_break(&line, &longer), Some(4));
        line.text = "星光落下来".into();
        line.words = vec![(0., 2., "星光".into()), (2., 5., "落下来".into())];
        assert_eq!(short_break(&line, &notes), Some(2));
    }
    #[test]
    fn camera_carries_through_a_cut_and_rewinds() {
        let build = |k| {
            let mut v = Verse {
                marks: vec![],
                extent: [0.36, 0.22],
                aspect: 1.78,
                cue: Cue {
                    day: k == 1,
                    form: Form::Steps,
                    center: [0., k as f32],
                    energy: 0.45,
                    cut: k as f64 * 3.,
                    section: k,
                },
                runs: vec![],
                center: [0., k as f32],
                start: k as f64 * 3.,
                end: (k + 1) as f64 * 3.,
                tilt: 0.105,
                zoom: 1.1,
            };
            v.marks.push(Mark {
                piece: 0,
                run: 0,
                stamp: false,
                backed: false,
                glyph: 0,
                at: v.start,
                end: v.end,
                advance: 1.,
                gap: 0.03,
                pos: [-0.2, 0.1],
                size: 0.2,
                angle: 0.,
                main: true,
            });
            v
        };
        let verses = [&build(0), &build(1), &build(2)];
        let a = tracking(&verses, 0, 3. - 0.000001, 1.);
        let b = tracking(&verses, 1, 3., 1.);
        assert!((a.center[0] - b.center[0]).abs() < 0.001);
        assert!((a.angle - b.angle).abs() < 0.001 && (a.zoom - b.zoom).abs() < 0.001);
        assert!(tracking(&verses, 1, 3.16, 1.).zoom < tracking(&verses, 1, 4., 1.).zoom);
        assert_eq!(b.center, tracking(&verses, 1, 3., 1.).center);
        let gentle = tracking(&verses, 1, 4., 0.38);
        let standard = tracking(&verses, 1, 4., 1.);
        assert!(gentle.angle.abs() < standard.angle.abs());
        assert!(gentle.center[0].abs() < standard.center[0].abs());
        assert_eq!(gentle.day, standard.day);
    }
}

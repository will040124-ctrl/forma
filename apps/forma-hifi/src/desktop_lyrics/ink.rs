//! Desktop text stays in one place. Shape once per visible line, then update
//! only its colour and the position within an unusually long cue.
use super::layout::{self, Rows};
use crate::lyrics_page::LyricStage;
use gpui::{
    Bounds, ContentMask, FontWeight, Hsla, Pixels, ShapedLine, Window, bounds, canvas, div, point,
    prelude::*, px, rgb, size,
};
use std::{borrow::Cow, rc::Rc};

#[derive(Default)]
pub(super) struct Ink {
    // A song never leaves an unbounded history of shaped lines behind.
    slots: [Option<Rc<Line>>; 3],
}

#[derive(Clone, Copy)]
pub(super) struct Options {
    pub scale: f32,
    pub two_line: bool,
    pub reveal: bool,
    pub translation: bool,
    pub romanization: bool,
    pub colors: (u32, u32, u32),
    pub backing: bool,
    pub dark_ink: bool,
}

struct Line {
    text: gpui::SharedString,
    width: Pixels,
    requested: f32,
    starts: Vec<usize>,
    pages: Vec<ShapedLine>,
}

pub(super) fn shape(
    text: gpui::SharedString,
    font: f32,
    weight: FontWeight,
    w: &Window,
) -> ShapedLine {
    let mut style = w.text_style();
    style.font_weight = weight;
    let run = style.to_run(text.len());
    w.text_system().shape_line(text, px(font), &[run], None)
}

/// Prefer a natural break, but never break a grapheme or a ligature. Keep
/// byte indices in the original line so the audio clock survives paging.
fn paginate(line: ShapedLine, width: Pixels) -> (Vec<usize>, Vec<ShapedLine>) {
    if line.width <= width || line.len() == 0 {
        return (vec![0], vec![line]);
    }
    let mut glyphs = line.runs.iter().flat_map(|r| r.glyphs.iter()).peekable();
    let mut starts = vec![0];
    let mut natural = None;
    let mut x0 = px(0.);
    let mut prev = (0, px(0.));
    let mut cursor = line.cursor();
    let mut pages = Vec::new();
    for range in folia_lyrics::graphemes(&line.text) {
        let byte = range.end;
        while glyphs.peek().is_some_and(|g| g.index < byte) {
            glyphs.next();
        }
        if glyphs.peek().is_some_and(|g| g.index != byte) && byte != line.len() {
            continue;
        }
        let x = glyphs.peek().map_or(line.width, |g| g.position.x);
        if x - x0 > width && prev.0 > *starts.last().unwrap() {
            let (cut, next) = natural
                .take()
                .filter(|(_, end)| *end - x0 >= width * 0.62)
                .unwrap_or(prev);
            starts.push(cut);
            pages.push(cursor.take_until(cut));
            x0 = next;
        }
        prev = (byte, x);
        if line.text[range].ends_with([
            ' ', '　', '，', '。', '！', '？', '、', ',', '.', ';', '!', '?',
        ]) {
            natural = Some(prev);
        }
    }
    pages.push(cursor.take_until(line.len()));
    (starts, pages)
}

impl Line {
    fn new(text: &str, width: Pixels, requested: f32, lead: bool, w: &Window) -> Self {
        // Keep newline offsets (one UTF-8 byte each) intact for word timing.
        let original: gpui::SharedString = text.to_owned().into();
        let text = if text.contains(['\r', '\n', '\t']) {
            text.replace(['\r', '\n', '\t'], " ").into()
        } else {
            original.clone()
        };
        let weight = if lead {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        };
        let mut line = shape(text.clone(), requested, weight, w);
        if line.width > width {
            let ratio = f32::from(width) / f32::from(line.width);
            let floor = if lead { 14. } else { 11. };
            let fit = (requested * (ratio * 0.985).max(0.80))
                .max(floor)
                .min(requested);
            if fit < requested {
                line = shape(text.clone(), fit, weight, w);
            }
        }
        let (starts, pages) = paginate(line, width);
        Self {
            text: original,
            width,
            requested,
            starts,
            pages,
        }
    }
}

fn mix(a: u32, b: u32, t: f32) -> Hsla {
    let a = rgb(a);
    let b = rgb(b);
    let interpolate = |x: f32, y: f32| x + (y - x) * t;
    gpui::Rgba {
        r: interpolate(a.r, b.r),
        g: interpolate(a.g, b.g),
        b: interpolate(a.b, b.b),
        a: 1.,
    }
    .into()
}

#[derive(Clone, Copy)]
struct Face {
    colors: (u32, u32, u32),
    shadow: f32,
    front: (usize, usize, f32),
}

/// Position the ink on whole device pixels. Paint a glyph's face only once
/// per pixel, including the fully lit final frame. Repainting the waiting
/// glyph underneath a bright copy produces a visible weight change at rests.
fn paint_face(line: &ShapedLine, area: Bounds<Pixels>, face: Face, w: &mut Window) {
    let (sung, waiting, outline) = face.colors;
    let x = w.pixel_snap(area.center().x - line.width * 0.5);
    let y = w.pixel_snap(area.center().y + (line.ascent - line.descent) * 0.5);
    let origin = point(x, y);
    let (from, to, progress) = face.front;
    let shadow: Hsla = rgb(outline).opacity(face.shadow).into();
    w.paint_layer(|w| {
        for run in &line.runs {
            for glyph in &run.glyphs {
                if !glyph.is_emoji {
                    let _ = w.paint_glyph_shadow(
                        origin + glyph.position,
                        run.font_id,
                        glyph.id,
                        line.font_size,
                        shadow,
                    );
                }
            }
        }
    });
    let front = if from >= line.len() || sung == waiting {
        None
    } else {
        Some(layout::feather(
            line.x_for_index(from).into(),
            line.x_for_index(to).into(),
            progress,
            line.font_size.into(),
        ))
    };
    w.paint_layer(|w| {
        for run in &line.runs {
            for glyph in &run.glyphs {
                let pos = origin + glyph.position;
                if glyph.is_emoji {
                    let _ = w.paint_emoji(pos, run.font_id, glyph.id, line.font_size);
                    continue;
                }
                let draw = |w: &mut Window, ink| {
                    let _ = w.paint_glyph(pos, run.font_id, glyph.id, line.font_size, ink);
                };
                if front.is_none() || glyph.index < from {
                    draw(w, rgb(sung).into());
                } else if glyph.index >= to || progress <= 0. {
                    draw(w, rgb(waiting).into());
                } else if let Some([a, b]) = front {
                    // Only the sounding grapheme needs mask changes. Round
                    // shared slice edges once, so neighbouring masks never
                    // both cover a fractional device pixel.
                    let mut left = area.left();
                    for i in 0..=6 {
                        let right = if i == 6 {
                            area.right()
                        } else {
                            w.pixel_snap(x + px(a + (b - a) * i as f32 / 5.))
                        };
                        if right > left {
                            let mask = ContentMask {
                                bounds: bounds(
                                    point(left, area.top()),
                                    size(right - left, area.size.height),
                                ),
                            };
                            let color =
                                mix(sung, waiting, [0., 0.06, 0.24, 0.5, 0.76, 0.94, 1.][i]);
                            w.with_content_mask(Some(mask), |w| draw(w, color));
                        }
                        left = right;
                    }
                }
            }
        }
    });
}

pub(super) fn legend(
    text: &'static str,
    size: f32,
    active: bool,
    ink: u32,
    dark: bool,
    motion: forma_ui::ReliefMotion,
) -> impl IntoElement {
    canvas(
        move |_, w, _| {
            shape(
                text.into(),
                size,
                if active {
                    FontWeight::BOLD
                } else {
                    FontWeight::SEMIBOLD
                },
                w,
            )
        },
        move |area, line, w, _| {
            let ink = super::tools::touched(ink, dark, &motion);
            paint_face(
                &line,
                area,
                Face {
                    colors: (ink, ink, if dark { 0xf6fbff } else { 0x101b27 }),
                    shadow: if dark { 0.68 } else { 0.82 },
                    front: (usize::MAX, usize::MAX, 0.),
                },
                w,
            );
        },
    )
    .size_full()
}

type Row = (Rc<Line>, usize, Face);

fn when_sooner(next: &mut Option<f64>, candidate: Option<f64>) {
    if let Some(when) = candidate
        && next.is_none_or(|current| when < current)
    {
        *next = Some(when);
    }
}

impl Ink {
    fn line(&mut self, slot: usize, text: &str, width: Pixels, font: f32, w: &Window) -> Rc<Line> {
        let cache = &mut self.slots[slot];
        if let Some(line) = cache
            && &*line.text == text
            && line.width == width
            && line.requested == font
        {
            return line.clone();
        }
        let line = Rc::new(Line::new(text, width, font, slot == 0, w));
        *cache = Some(line.clone());
        line
    }

    pub fn body(
        &mut self,
        stage: Option<(&LyricStage, f64)>,
        options: Options,
        placeholder: &'static str,
        window: &Window,
    ) -> (gpui::AnyElement, Option<f64>) {
        let mut next = None;
        let mut rows: [Option<Row>; 3] = [None, None, None];
        let size = window.viewport_size();
        let width = size.width - px(if size.width < px(500.) { 24. } else { 44. });
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let (sung, waiting, outline) = options.colors;
        let shadow = if options.backing {
            0.28
        } else if options.dark_ink {
            0.68
        } else {
            0.81
        };
        let mut label: gpui::SharedString = placeholder.into();
        let mut support = 0;
        let mut layout = Rows::fit(w, h, support, options.scale);
        if let Some((stage, time)) = stage
            && let Some(index) = stage.lyrics.active(time)
        {
            let line = &stage.lyrics.lines[index];
            let (translated, romanized) = stage.desktop_tracks();
            let translation = options.translation && translated;
            let romanization = options.romanization && romanized;
            let voices = stage.responses();
            let preview =
                options.two_line && (stage.lyrics.lines.len() > 1 || !voices.lines.is_empty());
            support = layout::support_rows(translation, romanization, preview);
            layout = Rows::fit(w, h, support, options.scale);
            let lead = self.line(0, &line.text, width, layout.lead, window);
            let ((from, to, t), change) =
                stage.desktop_timing(index, time, options.reveal, &lead.starts);
            let page = layout::active_page(&lead.starts, from, t);
            let offset = lead.starts[page];
            let front = if options.reveal {
                (from.saturating_sub(offset), to.saturating_sub(offset), t)
            } else {
                (usize::MAX, usize::MAX, 0.)
            };
            label = lead.text.clone();
            rows[0] = Some((
                lead,
                page,
                Face {
                    colors: options.colors,
                    shadow,
                    front,
                },
            ));
            next = change;

            let nonempty = |s: &String| !s.trim().is_empty();
            let mut extra: [Option<Cow<'_, str>>; 2] = [None, None];
            if translation {
                extra[0] = line
                    .translation
                    .as_ref()
                    .filter(|s| nonempty(s))
                    .map(|s| Cow::Borrowed(s.as_str()));
            }
            if romanization {
                extra[usize::from(translation)] = line
                    .romanization
                    .as_ref()
                    .filter(|s| nonempty(s))
                    .map(|s| Cow::Borrowed(s.as_str()));
            }
            let fallback = extra.iter().all(Option::is_none);
            if preview && fallback {
                let parts = voices.visible(time, 0.);
                extra[0] = if parts.is_empty() {
                    stage
                        .lyrics
                        .lines
                        .get(index + 1)
                        .map(|s| Cow::Borrowed(s.text.as_str()))
                } else {
                    Some(Cow::Owned(
                        parts
                            .iter()
                            .map(|&i| voices.lines[i].text.as_str())
                            .collect::<Vec<_>>()
                            .join("   ·   "),
                    ))
                };
                when_sooner(&mut next, voices.next_boundary(time));
            }

            for (i, text) in extra.into_iter().enumerate() {
                let Some(text) = text.filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                // The next line is only a visual cue. Reading it now would
                // repeat it at the actual line change.
                if !fallback && window.is_a11y_active() {
                    label = format!("{label}\n{text}").into();
                }
                let sub = self.line(i + 1, &text, width, layout.sub, window);
                let count = sub.starts.len();
                let mut page = 0;
                if count > 1 {
                    // Translations have no word clock. Turn their pages on
                    // equal portions of the current cue, even in reduced mode.
                    let end = stage.lyrics.lines.get(index + 1).map_or(line.end, |next| {
                        next.start.min(line.end.max(line.start + 0.1))
                    });
                    let span = (end - line.start).max(0.1) / count as f64;
                    page = (((time - line.start) / span) as usize).min(count - 1);
                    if page + 1 < count {
                        when_sooner(&mut next, Some(line.start + span * (page + 1) as f64));
                    }
                }
                let tint = if fallback {
                    waiting
                } else if options.dark_ink {
                    0x304154
                } else {
                    0xf4f6f8
                };
                rows[i + 1] = Some((
                    sub,
                    page,
                    Face {
                        colors: (tint, tint, outline),
                        shadow,
                        front: (usize::MAX, usize::MAX, 0.),
                    },
                ));
            }
        } else {
            if let Some((stage, _)) = stage
                && let Some(line) = stage.lyrics.lines.first()
            {
                next = Some(line.start);
                label = crate::i18n::text("前奏…", "Intro…").into();
            }
            layout.lead = (layout.lead * 0.68).clamp(14., 22.);
            let lead = self.line(0, &label, width, layout.lead, window);
            rows[0] = Some((
                lead,
                0,
                Face {
                    colors: (sung, sung, outline),
                    shadow,
                    front: (usize::MAX, usize::MAX, 0.),
                },
            ));
        }

        let surface = canvas(
            |_, _, _| (),
            move |area, _, w, _| {
                let mut top = area.center().y - px(layout.height(support) * 0.5);
                for (i, row) in rows.iter().enumerate().take(1 + support) {
                    let height =
                        px(if i == 0 { layout.lead } else { layout.sub } * layout::LEADING);
                    if let Some((line, page, face)) = row {
                        let rect =
                            bounds(point(area.left(), top), gpui::size(area.size.width, height));
                        paint_face(&line.pages[*page], rect, *face, w);
                    }
                    top += height + px(layout.gap);
                }
            },
        )
        .size_full();
        let body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .id("dl:caption")
            .role(gpui::Role::Label)
            // AccessKit exposes static text through its value on Windows.
            .aria_value(label)
            .child(surface);
        (body.into_any_element(), next)
    }
}

/// Exercise the installed font fallback and real DirectWrite glyph widths
/// rather than predicting the width from the Unicode character count.
#[cfg(test)]
pub(super) fn check_native_pages(w: &Window) {
    for value in [
        "清晨的第一班轮渡，经过长长的防波堤，向着晨曦里的小港缓缓靠岸",
        "Soft light on a long breakwater, an open book, and a folded map.",
        "Am Hafen steht ein leeres Boot, der Morgen ist noch still.",
        "ひとつの窓に明かりが灯り、やがて波に細い道が浮かび上がる",
        "Cafe\u{301} · 海辺へ · \u{1f469}\u{200d}\u{1f4bb} · Low tide · leise · 窓の灯り · Cafe\u{301} au lait",
    ] {
        let spans = folia_lyrics::graphemes(value);
        for width in [204., 356., 736.] {
            for font in [14., 19., 32., 47.] {
                let fit = Line::new(value, px(width), font, true, w);
                assert_eq!(fit.pages.len(), fit.starts.len());
                let mut joined = String::new();
                for (i, page) in fit.pages.iter().enumerate() {
                    assert!(spans.iter().any(|span| span.start == fit.starts[i]));
                    assert_eq!(fit.starts[i], joined.len());
                    assert!(!page.text.is_empty());
                    assert!(
                        page.width <= px(width + 0.02),
                        "{value} {font}/{width} page {i} = {:?}",
                        page.width
                    );
                    joined.push_str(&page.text);
                }
                assert_eq!(joined, value);
            }
        }
    }
}

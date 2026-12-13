//! Opt-in GPU regression fixture. Uses the native renderer without a library,
//! audio device, user preferences or a visible window. Set FORMA_PV_FRAMES to
//! an empty directory to retain stills, and FORMA_PV_FPS to sample a timeline.
//! FORMA_PV_PROGRESS=1 captures each Chinese character's arrival, then seeks
//! back through the same instants to check the layout and the rendered pixels.
use super::*;
use gpui::{Bounds, Context, Render, RenderImage, WindowBounds, WindowOptions, point, size};
use std::{path::PathBuf, sync::Arc};

const TINT: u32 = 0xb35642;
const STYLES: [LyricStyle; 8] = [
    LyricStyle::Roma,
    LyricStyle::Monet,
    LyricStyle::Album,
    LyricStyle::Cut,
    LyricStyle::Scatter,
    LyricStyle::Inversion,
    LyricStyle::Mirror,
    LyricStyle::Strings,
];

// One sample per character in the third line of sample(), clear of both
// scene cuts and the next character's 50 ms anticipation window.
const REVEAL_TIMES: [f64; 8] = [3.98, 4.32, 4.55, 4.83, 5.16, 5.59, 5.94, 6.56];

fn check_reveal(page: &Page, style: LyricStyle, time: f64) {
    const TEXT: &str = "风把整座城市吹亮";
    let letters = page
        .pieces
        .iter()
        .filter(|piece| piece.line == 2)
        .flat_map(|piece| piece.letters())
        .collect::<Vec<_>>();
    assert_eq!(letters.len(), REVEAL_TIMES.len(), "{style:?} lost letters");
    let mut visible = String::new();
    for (letter, expected) in letters.iter().zip(TEXT.chars()) {
        let text: &str = &letter.shape.text;
        assert_eq!(
            text,
            expected.to_string(),
            "{style:?} changed reading order"
        );
        assert!(letter.start < letter.end);
        assert_eq!(
            letter.enter(letter.start - 0.050_001),
            0.,
            "{style:?} {text} appeared more than 50 ms early"
        );
        let alpha = letter.enter(time);
        assert!((0.0..=1.0).contains(&alpha));
        if alpha > 0. {
            visible.push_str(text);
        }
    }
    let count = REVEAL_TIMES.partition_point(|&t| t <= time);
    let expected = TEXT.chars().take(count).collect::<String>();
    assert_eq!(visible, expected, "{style:?} reveal at {time}s");
    println!("{style:?} {time}s {visible}");
}

struct Fixture {
    logical: (f32, f32),
    stage: LyricStage,
    textures: Vec<Arc<RenderImage>>,
    index: usize,
    time: f64,
    reduced: bool,
    font: LyricFont,
    instrumental: bool,
    dual: bool,
    song: u64,
    album: [u32; 6],
}

fn sample(with_gap: bool) -> LyricStage {
    let mut t = 0.;
    let mut lines = Vec::new();
    let data = &[
        (
            &[
                ("夜", 0.31),
                ("風", 0.29),
                ("が", 0.26),
                ("吹", 0.30),
                ("い", 0.22),
                ("た", 0.44),
            ][..],
            "夜风吹来",
        ),
        (
            &[
                ("灯", 0.42),
                ("り", 0.32),
                ("が", 0.26),
                ("揺", 0.33),
                ("れ", 0.26),
                ("た", 0.39),
            ][..],
            "灯火摇曳",
        ),
        (
            &[
                ("风", 0.42),
                ("把", 0.18),
                ("整座", 0.53),
                ("城市", 0.83),
                ("吹", 0.31),
                ("亮", 0.82),
            ][..],
            "",
        ),
        (&[("向着", 0.42), ("明天", 0.56), ("奔跑", 0.88)][..], ""),
        (&[("もう", 0.50), ("一度", 0.70)][..], "再一次"),
        (
            &[("奏", 0.36), ("で", 0.24), ("よ", 0.28), ("う", 0.48)][..],
            "奏响它",
        ),
        (
            &[
                ("在记忆的", 0.9),
                ("那一头", 1.1),
                ("与你", 0.55),
                ("不期而遇", 1.2),
            ][..],
            "WALKING INTO A MEMORY",
        ),
        (
            &[
                ("Even ", 0.6),
                ("the ", 0.55),
                ("stars ", 1.10),
                ("are ", 0.3),
                ("listening", 1.2),
            ][..],
            "星星也在听",
        ),
    ];
    for &(words, tr) in data {
        if with_gap && lines.len() == 3 {
            t += 8.8;
        }
        let start = t;
        let mut line = LoadedLine {
            start,
            translation: (!tr.is_empty()).then(|| tr.to_owned()),
            is_chorus: with_gap && lines.len() >= 3,
            ..Default::default()
        };
        for &(text, duration) in words {
            line.text.push_str(text);
            line.words.push((t, t + duration, text.into()));
            t += duration;
        }
        line.end = t;
        lines.push(line);
    }
    LyricStage::new(super::super::LoadedLyrics {
        lines,
        word_timed: true,
    })
}

fn difficult_verses() -> LyricStage {
    let data = [
        (
            0.0,
            4.0,
            "I can hear the echoes of the city fall into the spaces between our words",
            "在我们对话的缝隙里，整座城市的回声随夜风一道落下来。",
            "I can hear the echoes of the city fall into the spaces between our words",
        ),
        (
            4.,
            7.8,
            "天気雨の中で名前を呼ぶ声がした",
            "晴天雨里传来了呼唤我名字的声音",
            "Tenkiame no naka de namae o yobu koe ga shita",
        ),
        (
            8.,
            12.,
            "在十三号站台等到最后一班没有终点的列车",
            "We waited on platform thirteen for the last train without a destination",
            "Zài shísān hào zhàntái děng dào zuìhòu yìbān méiyǒu zhōngdiǎn de lièchē",
        ),
        (12., 14.5, "拉开 Radio 的天线", "On the radio", ""),
        (
            14.5,
            16.9,
            "「きっと」君が笑う",
            "你笑着说一定",
            "Kitto kimi ga warau",
        ),
        (22., 24., "雲が", "云起", "Kumo ga"),
        (24., 25.8, "ほどける", "云散", "Hodokeru"),
    ];
    let lines = data
        .into_iter()
        .map(|(start, end, text, tr, rom)| LoadedLine {
            start,
            end,
            text: text.into(),
            translation: Some(tr.into()),
            romanization: Some(rom.into()),
            ..Default::default()
        })
        .collect();
    LyricStage::new(super::super::LoadedLyrics {
        word_timed: false,
        lines,
    })
}

impl Render for Fixture {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let (w, h) = (
            self.logical.0.min(view.width.into()),
            self.logical.1.min(view.height.into()),
        );
        let style = STYLES[self.index];
        let mut palette = style
            .paired_backdrop()
            .lyric_palette(forma_ui::ControlPalette::DARK);
        palette.accent = TINT;
        let full = style.directed();
        let display = LyricDisplay {
            safe_edges: (52., h * 0.035),
            song_id: self.song,
            album: self.album,
            style,
            font: self.font,
            ink_ready: false,
            translation: true,
            romanization: self.dual,
            reduced: self.reduced,
            word_reveal: true,
            browse_line: None,
            scroll_pos: None,
            audio_energy: (0.2, (self.time as f32 * 5.).sin().abs() * 0.6),
        };
        let lyrics = if self.instrumental {
            display.instrumental(w, h, self.time)
        } else {
            self.stage.render(
                window,
                palette,
                if full { w } else { w * 0.905 },
                if full { h } else { h * 0.855 },
                self.time,
                display,
                |_, _, _| {},
            )
        };
        div()
            .relative()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .child(gpui::img(self.textures[self.index].clone()).size_full())
            .child(
                crate::lyric_backdrop::atmosphere::Light::at(
                    (!self.instrumental).then_some(&self.stage.lyrics),
                    self.time,
                    self.reduced,
                )
                .layer(style.paired_backdrop(), px(0.)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .when(!full, |s| {
                        s.left(px(w * 0.0475))
                            .top(px(h * 0.0725))
                            .w(px(w * 0.905))
                            .h(px(h * 0.855))
                    })
                    .child(lyrics),
            )
    }
}

#[test]
#[ignore = "requires the Windows GPU backend"]
fn render_lyric_frames() {
    let temporary = tempfile::tempdir().unwrap();
    let directory = std::env::var_os("FORMA_PV_FRAMES")
        .map(PathBuf::from)
        .unwrap_or_else(|| temporary.path().to_owned());
    std::fs::create_dir_all(&directory).unwrap();
    let fps = std::env::var("FORMA_PV_FPS")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .map(|n| n.min(120))
        .unwrap_or(0);
    let instrumental = std::env::var_os("FORMA_PV_INSTRUMENTAL").is_some();
    let with_gap = !instrumental && std::env::var_os("FORMA_PV_INTERLUDE").is_some();
    let gallery = with_gap || instrumental || std::env::var_os("FORMA_PV_GALLERY").is_some();
    let compact = std::env::var_os("FORMA_PV_COMPACT").is_some();
    let progress = std::env::var("FORMA_PV_PROGRESS").as_deref() == Ok("1");
    let reduced = !progress && std::env::var_os("FORMA_PV_REDUCED").is_some();
    let edge = !progress && std::env::var_os("FORMA_PV_EDGE").is_some();
    gpui_platform::application().run(move |cx| {
        let song = std::env::var("FORMA_PV_SONG")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let album = if std::env::var_os("FORMA_PV_COOL").is_some() {
            [0x008c98, 0x254780, 0xffdc8b, 0x69e5d4, 0x647fa8, 0x303441]
        } else {
            [0xb33929, 0x451b61, 0xfa894f, 0xb6579a, 0xe1c5b2, 0x503a85]
        };
        let textures = STYLES
            .into_iter()
            .map(|s| {
                let tex = crate::lyric_backdrop::pigment::plate(
                    s.paired_backdrop(),
                    TINT,
                    album,
                    song,
                    1024,
                    576,
                );
                crate::visual::rgba_vec_to_render_image(tex, 1024, 576).unwrap()
            })
            .collect();
        let (w, h) = if compact { (544., 210.) } else { (1024., 576.) };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(w), px(h)),
            })),
            focus: false,
            show: false,
            titlebar: None,
            ..Default::default()
        };
        let handle = cx
            .open_window(options, |_, cx| {
                cx.new(|_| Fixture {
                    logical: (w, h),
                    stage: if edge {
                        difficult_verses()
                    } else {
                        sample(with_gap)
                    },
                    dual: edge,
                    instrumental,
                    song,
                    album,
                    textures,
                    index: 0,
                    time: 0.,
                    reduced,
                    font: LyricFont::from_id(&std::env::var("FORMA_PV_FONT").unwrap_or_default()),
                })
            })
            .unwrap();
        let any: gpui::AnyWindowHandle = handle.into();
        let frames = if instrumental && fps == 0 {
            vec![0.5, 2.2, 4., 4.6, 4.8, 5.0, 5.6, 7.8, 11.8, 14.]
        } else if progress {
            REVEAL_TIMES
                .into_iter()
                .chain(REVEAL_TIMES.into_iter().rev().skip(1))
                .collect()
        } else if edge {
            vec![
                1.65, 5.93, 10.65, 12.75, 15.96, 18.44, 22.54, 25.42, 10.65, 1.65,
            ]
        } else if with_gap && fps == 0 {
            vec![
                4.38, 6.50, 7.33, 8.31, 10.4, 12.92, 14.96, 15.68, 16.40, 17.22,
            ]
        } else if fps == 0 {
            vec![
                0.15, 1.22, 2.91, 3.74, 5.57, 6.68, 7.72, 10.63, 13.21, 16.93,
            ]
        } else {
            // Extend the clip through the instrumental and back to the chorus.
            let length = if with_gap { 1980 } else { 1110 };
            (0..(fps * length).div_ceil(100))
                .map(|n| n as f64 / fps as f64)
                .collect()
        };
        for (index, style) in STYLES.into_iter().enumerate() {
            if gallery && !style.has_performance() {
                continue;
            }
            if style.has_performance() {
                handle
                    .update(cx, |_, win, _| {
                        let family = fonts::display_family(win.text_system(), style)
                            .expect("Missing display font");
                        let probe: SharedString = "风把整座城市吹亮".into();
                        let face =
                            fonts::typeface(win, style, LyricFont::Auto, true, &probe, false);
                        println!("{style:?} display face {}", face.font_family);
                        assert_eq!(face.font_family.as_ref(), family);
                    })
                    .unwrap();
            }
            if std::env::var("FORMA_PV_STYLE").is_ok_and(|id| id != style.id()) {
                continue;
            }
            let mut previous = std::collections::HashMap::new();
            for (frame, &time) in frames.iter().enumerate() {
                handle
                    .update(cx, |view, win, cx| {
                        view.index = index;
                        view.time = time;
                        win.refresh();
                        cx.notify();
                    })
                    .unwrap();
                let (rendered, dpi) = any
                    .update(cx, |_, win, cx| {
                        win.draw(cx).clear(cx);
                        let dpi = win.scale_factor();
                        win.render_to_image().map(|frame| (frame, dpi))
                    })
                    .unwrap()
                    .unwrap();
                let target = (
                    (w * dpi).min(rendered.width() as f32) as u32,
                    (h * dpi).min(rendered.height() as f32) as u32,
                );
                let rendered =
                    image::imageops::crop_imm(&rendered, 0, 0, target.0, target.1).to_image();
                if frame == 0 {
                    println!("{} {}x{}", style.id(), rendered.width(), rendered.height());
                }
                assert!(rendered.width() > 320 && rendered.height() > 90);
                if !progress || frame < REVEAL_TIMES.len() {
                    let path = directory.join(format!("{}-{frame:04}.png", style.id()));
                    rendered.save(path).unwrap();
                }
                if !instrumental && (edge || progress) {
                    let placement = handle
                        .update(cx, |view, _, _| {
                            let active = view.stage.lyrics.active(time).unwrap_or(0);
                            let pages = view.stage.studio.pages.borrow();
                            let page = &pages
                                .iter()
                                .find(|(key, page)| {
                                    key.style == style && page.lines.contains(&active)
                                })
                                .unwrap()
                                .1;
                            if progress {
                                assert_eq!(active, 2);
                                check_reveal(page, style, time);
                            }
                            page.pieces
                                .iter()
                                .map(|p| {
                                    (
                                        p.text.clone(),
                                        p.place.area.center(),
                                        p.place.font,
                                        p.front(time),
                                        p.start,
                                        p.end,
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap();
                    let min = placement.iter().map(|p| p.2).fold(f32::INFINITY, f32::min);
                    if edge
                        && frame == 0
                        && style == LyricStyle::Cut
                        && compact
                        && rendered.width() >= 544
                    {
                        assert!(min >= 12., "The English verse became too small: {min}");
                    }
                    if edge && frame < 4 {
                        println!("{style:?} {time}s smallest font {min:.2}");
                    }
                    if let Some((source, before)) =
                        previous.insert(time.to_bits(), (frame, placement.clone()))
                    {
                        assert_eq!(placement, before, "{style:?} moved after a seek to {time}s");
                        let source = directory.join(format!("{}-{source:04}.png", style.id()));
                        let reference = image::open(source).unwrap().to_rgba8();
                        let mut diff = 0;
                        let mut max = 0;
                        for (a, b) in rendered.as_raw().iter().zip(reference.as_raw()) {
                            let delta = a.abs_diff(*b);
                            diff += usize::from(delta > 1);
                            max = max.max(delta);
                        }
                        println!(
                            "{style:?} seek {time}s changed={diff} max={max} of {}",
                            rendered.as_raw().len()
                        );
                        assert!(
                            diff * 1000 < rendered.as_raw().len(),
                            "seek changed the rendered composition"
                        );
                    }
                }
            }
        }
        cx.quit();
    });
}

//! Opt-in GPU regression fixture. Uses the native renderer without a library,
//! audio device, user preferences or a visible window. Set FORMA_PV_FRAMES to
//! an empty directory to retain stills, and FORMA_PV_FPS to sample a timeline.
//! FORMA_PV_NO_MAP keeps the decoder duration but skips rhythm analysis.
//! FORMA_PV_LANGUAGES shows complete lines and logs the primary and shaped faces.
//! FORMA_PV_PROGRESS=1 captures each Chinese character's arrival, then seeks
//! back through the same instants to check the layout and the rendered pixels.
use super::*;
use gpui::{Bounds, Context, Render, RenderImage, WindowBounds, WindowOptions, point, size};
use std::{path::PathBuf, sync::Arc};

const TINT: u32 = 0xb35642;
const STYLES: [LyricStyle; 5] = [
    LyricStyle::Roma,
    LyricStyle::Monet,
    LyricStyle::Album,
    LyricStyle::Mad,
    LyricStyle::Coast,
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
    textures: Vec<(LyricStyle, Arc<RenderImage>)>,
    index: usize,
    time: f64,
    reduced: bool,
    font: LyricFont,
    element: crate::music_map::MadElement,
    instrumental: bool,
    languages: bool,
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

// Give every writing system a full shot. Sample away from the transitions,
// so a partially occluded word cannot be mistaken for missing glyphs.
const LANGUAGE_LINES: [(&str, &str); 7] = [
    ("zh", "晨风吹过空荡的站台"),
    ("ja", "窓に朝焼けが映る"),
    ("ko", "파도 소리에 잠이 깨"),
    ("en", "Dawn at the last stop"),
    ("ru", "Город ещё спит"),
    ("mixed", "等一班 Blue Hour 列车"),
    ("latin", "Été à São Paulo"),
];

fn language_verses() -> LyricStage {
    let lines = LANGUAGE_LINES.iter().enumerate().map(|(i, &(_, text))| {
        let start = i as f64 * 6.;
        LoadedLine { start, end: start + 6., text: text.into(), ..Default::default() }
    }).collect();
    LyricStage::new(super::super::LoadedLyrics { word_timed: false, lines })
}

fn report_language(
    win: &Window,
    page: &Page,
    style: LyricStyle,
    font: LyricFont,
    active: usize,
    frame: usize,
) {
    let (language, text) = LANGUAGE_LINES[active];
    let probe: SharedString = text.into();
    let face = fonts::typeface(win, style, font, true, &probe, text.is_ascii());
    let mut families = std::collections::BTreeSet::new();
    let mut missing = 0;
    let mut painted = String::new();
    for letter in page.pieces.iter().flat_map(|piece| piece.letters()) {
        painted.push_str(&letter.shape.text);
        for run in &letter.shape.unwrapped_layout.runs {
            let name = win.text_system().get_font_for_id(run.font_id)
                .map_or_else(|| format!("#{}", run.font_id.0), |f| f.family.to_string());
            families.insert(name);
            missing += run.glyphs.iter().filter(|g| g.id.0 == 0).count();
        }
    }
    println!(
        "language {} {language} frame={frame:04} primary={} runs={families:?} missing={missing} text={text}",
        style.id(), face.font_family
    );
    // Word gaps are tracked advances, not necessarily glyphs.
    let letters = |s: &str| s.split_whitespace().collect::<String>();
    assert_eq!(letters(&painted), letters(text), "{style:?} incomplete {language} line");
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

thread_local! {
    static CLICKED_TIME: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

// Optional pointer probes use fractions of the rendered viewport. Dispatch
// both events through GPUI, so a decorative layer swallowing a click fails
// just as a wrong timestamp or a misplaced word would.
fn probe_clicks(win: &mut Window, cx: &mut App, w: f32, h: f32, probes: &str) {
    use gpui::{InputEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
    for spec in probes.split(';') {
        let fields = spec.split(',').map(|s|s.parse::<f64>().unwrap()).collect::<Vec<_>>();
        let [x,y,expected] = fields[..] else { panic!("use x,y,seconds for each click") };
        let position = point(px(w*x as f32), px(h*y as f32));
        let button = MouseButton::Left;
        CLICKED_TIME.set(None);
        win.dispatch_event(MouseMoveEvent {
            position, pressed_button: None, modifiers: Default::default(),
        }.to_platform_input(), cx);
        win.dispatch_event(MouseDownEvent {
            position, button, modifiers: Default::default(), first_mouse: false, click_count: 1,
        }.to_platform_input(), cx);
        win.dispatch_event(MouseUpEvent {
            position, button, modifiers: Default::default(), click_count: 1,
        }.to_platform_input(), cx);
        let target = CLICKED_TIME.take();
        println!("click {x:.3} {y:.3} -> {target:?}");
        if expected < 0. { assert!(target.is_none()); }
        else { assert!(target.is_some_and(|t| (t-expected).abs() < 0.001), "{spec}"); }
    }
}

impl Render for Fixture {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let (w, h) = (
            self.logical.0.min(view.width.into()),
            self.logical.1.min(view.height.into()),
        );
        let &(style, ref texture) = &self.textures[self.index];
        let mut palette = style
            .paired_backdrop()
            .lyric_palette(forma_ui::ControlPalette::DARK);
        palette.accent = TINT;
        let full = style.directed();
        let display = LyricDisplay {
            safe_edges: (52., h * 0.035),
            corner_radius: 0.,
            song_id: self.song,
            visual: Default::default(),
            album: self.album,
            style,
            font: self.font,
            mad_element: self
                .element
                .resolve(self.stage.studio.music.as_ref().map(|m| m.map.as_ref())),
            ink: Default::default(),
            translation: !self.languages,
            romanization: self.dual,
            reduced: self.reduced,
            word_reveal: !self.languages,
            browse_line: None,
            scroll_pos: None,
            audio_energy: (0.2, (self.time as f32 * 5.).sin().abs() * 0.6),
        };
        let lyrics = if self.instrumental {
            let seconds = self.stage.studio.transport.duration;
            display.instrumental(
                w,
                h,
                self.time,
                if seconds > 0. { seconds } else { 12. },
                self.stage.studio.music.as_ref().map(|m| m.map.as_ref()),
            )
        } else {
            self.stage.render(
                window,
                palette,
                if full { w } else { w * 0.905 },
                if full { h } else { h * 0.855 },
                self.time,
                display,
                |time, _, _| CLICKED_TIME.set(Some(time)),
            )
        };
        div()
            .relative()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .child(gpui::img(texture.clone()).size_full())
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

fn profile(label: &str, mut samples: Vec<f64>) {
    if samples.len() < 10 {
        return;
    }
    samples.drain(..5);
    samples.sort_by(f64::total_cmp);
    let p = |q: usize| samples[(samples.len() - 1) * q / 100];
    println!(
        "{label} n={} P50={:.3}ms P95={:.3}ms P99={:.3}ms max={:.3}ms",
        samples.len(),
        p(50),
        p(95),
        p(99),
        p(100)
    );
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
    let reel = std::env::var_os("FORMA_PV_REEL").map(|p| std::fs::read_to_string(p).unwrap());
    let selected = std::env::var("FORMA_PV_STYLE").ok();
    // The two type scenes are opt-in. Avoid allocating unrelated textures
    // and leave the default set of captures unchanged.
    let styles: &[LyricStyle] = match selected.as_deref() {
        #[cfg(feature = "cinema-preview")]
        Some("orbit") => &[LyricStyle::Orbit],
        #[cfg(feature = "cinema-preview")]
        Some("journal") => &[LyricStyle::Journal],
        #[cfg(not(feature = "cinema-preview"))]
        Some("orbit" | "journal") => panic!("Type scenes require the cinema-preview feature"),
        _ => &STYLES,
    };
    if let Some(id) = &selected {
        assert!(styles.iter().any(|s| s.id() == id), "Unknown fixture style {id}");
    }
    let summer = std::env::var_os("FORMA_PV_MONET").is_some();
    let instrumental = std::env::var_os("FORMA_PV_INSTRUMENTAL").is_some();
    let with_gap = !instrumental && std::env::var_os("FORMA_PV_INTERLUDE").is_some();
    let gallery = with_gap || instrumental || std::env::var_os("FORMA_PV_GALLERY").is_some();
    let compact = std::env::var_os("FORMA_PV_COMPACT").is_some();
    let progress = std::env::var("FORMA_PV_PROGRESS").as_deref() == Ok("1");
    let reduced = !progress && std::env::var_os("FORMA_PV_REDUCED").is_some();
    let edge = !progress && std::env::var_os("FORMA_PV_EDGE").is_some();
    let languages = std::env::var_os("FORMA_PV_LANGUAGES").is_some();
    gpui_platform::application().run(move |cx| {
        let song = std::env::var("FORMA_PV_SONG")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let album = if let Some(path) = std::env::var_os("FORMA_PV_COVER") {
            let im = image::open(path).unwrap().into_rgba8();
            let colors = crate::visual::palette6_from_rgba(im.as_raw(), im.width(), im.height());
            println!("cover palette={colors:x?}");
            colors
        } else if let Ok(list) = std::env::var("FORMA_PV_PALETTE") {
            list.split(',')
                .map(|s| u32::from_str_radix(s, 16).unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        } else if std::env::var_os("FORMA_PV_COOL").is_some() {
            [0x008c98, 0x254780, 0xffdc8b, 0x69e5d4, 0x647fa8, 0x303441]
        } else if selected.as_deref()==Some("journal") {
            crate::lyric_backdrop::StageBackdropCache::JOURNAL_COLORS
        } else if selected.as_deref()==Some("orbit") {
            crate::lyric_backdrop::StageBackdropCache::ORBIT_COLORS
        } else {
            [0xb33929, 0x451b61, 0xfa894f, 0xb6579a, 0xe1c5b2, 0x503a85]
        };
        let textures = styles
            .iter()
            .map(|&s| {
                let tex = crate::lyric_backdrop::pigment::plate(
                    s.paired_backdrop(),
                    TINT,
                    album,
                    song,
                    1024,
                    576,
                );
                (s, crate::visual::rgba_vec_to_render_image(tex, 1024, 576).unwrap())
            })
            .collect();
        let hd = !compact && std::env::var_os("FORMA_PV_HD").is_some();
        let (w, h) = if std::env::var_os("FORMA_PV_SQUARE").is_some() {
            (656., 656.)
        } else if compact {
            (544., 210.)
        } else {
            (1024., 576.)
        };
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
                    stage: {
                        let mut stage = if let Some(raw) = &reel {
                            let lyrics = crate::lyrics_page::from_parsed(folia_lyrics::parse_file(
                                "ttml", raw, "",
                            ));
                            assert!(lyrics.word_timed);
                            LyricStage::new(lyrics)
                        } else if summer {
                            let raw = include_str!("../../../resources/monet/summer.ttml");
                            let lyrics = crate::lyrics_page::from_parsed(folia_lyrics::parse_file(
                                "ttml", raw, "",
                            ));
                            assert!(lyrics.word_timed);
                            assert_eq!(
                                lyrics
                                    .lines
                                    .iter()
                                    .filter(|l| l.text != folia_core::INTERLUDE_TEXT)
                                    .count(),
                                4
                            );
                            LyricStage::new(lyrics)
                        } else if languages {
                            language_verses()
                        } else if edge {
                            difficult_verses()
                        } else {
                            sample(with_gap)
                        };
                        if let Some(file) = std::env::var_os("FORMA_PV_AUDIO") {
                            let path = std::path::Path::new(&file);
                            let seconds = forma_audio::Decoder::open(path).unwrap().duration();
                            stage.attach_transport(seconds, 0);
                            let started = std::time::Instant::now();
                            if std::env::var_os("FORMA_PV_NO_MAP").is_none()
                                && let Some(map) = crate::music_map::MusicMap::decode(
                                    path,
                                    0.,
                                    seconds,
                                    &std::sync::atomic::AtomicBool::new(false),
                                )
                            {
                                println!(
                                    "Rhythm map {:.1}ms {:?}",
                                    started.elapsed().as_secs_f64() * 1000.,
                                    map.element
                                );
                                stage.attach_music(&Arc::new(map), 0);
                            } else {
                                println!("Transport {seconds:.3}s without a rhythm map");
                            }
                        }
                        stage
                    },
                    languages,
                    dual: edge && !languages,
                    instrumental,
                    song,
                    album,
                    textures,
                    index: 0,
                    time: 0.,
                    reduced,
                    font: LyricFont::from_id(&std::env::var("FORMA_PV_FONT").unwrap_or_default()),
                    element: std::env::var("FORMA_PV_ELEMENT")
                        .map(|s| serde_json::from_value(serde_json::Value::String(s)).unwrap())
                        .unwrap_or_default(),
                })
            })
            .unwrap();
        // A hidden Win32 window defers its requested placement until it is
        // shown. Size its *client* explicitly before sampling the backbuffer.
        let (w, h) = if hd {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows::Win32::{
                Foundation::{HWND, RECT},
                UI::WindowsAndMessaging::*,
            };
            let (native, dpi) = handle
                .update(cx, |_, win, _| {
                    let raw = HasWindowHandle::window_handle(win).unwrap();
                    let RawWindowHandle::Win32(raw) = raw.as_raw() else {
                        unreachable!()
                    };
                    (HWND(raw.hwnd.get() as *mut _), win.scale_factor())
                })
                .unwrap();
            let (w, h) = (1920. / dpi, 1080. / dpi);
            let (mut client, mut outer) = (RECT::default(), RECT::default());
            unsafe {
                GetWindowRect(native, &mut outer).unwrap();
                GetClientRect(native, &mut client).unwrap();
                SetWindowPos(
                    native,
                    None,
                    0,
                    0,
                    (w * dpi).round() as i32 + (outer.right - outer.left) - client.right,
                    (h * dpi).round() as i32 + (outer.bottom - outer.top) - client.bottom,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .unwrap();
            }
            // The swap chain is resized by WM_SIZE synchronously. Its GPUI
            // callback cannot re-enter the App that is running this fixture.
            // Refresh the logical viewport as well, before the first draw.
            handle
                .update(cx, |view, win, cx| {
                    win.bounds_changed(cx);
                    let actual = win.viewport_size();
                    assert!((f32::from(actual.width) - w).abs() < 0.01, "{actual:?}");
                    assert!((f32::from(actual.height) - h).abs() < 0.01, "{actual:?}");
                    view.logical = (w, h);
                })
                .unwrap();
            (w, h)
        } else {
            (w, h)
        };
        let any: gpui::AnyWindowHandle = handle.into();
        let frames = if let Ok(times) = std::env::var("FORMA_PV_TIMES") {
            times
                .split(',')
                .map(|s| s.parse::<f64>().unwrap())
                .collect()
        } else if std::env::var_os("FORMA_PV_CHAPTERS").is_some() {
            (0..=48).map(|n| n as f64 * 2.2).collect()
        } else if summer && fps == 0 {
            vec![
                0.5, 3.7, 5.73, 7.2, 9.75, 11.35, 12.17, 12.50, 12.82, 13.6, 14.55, 15.27, 16.73,
                19.82, 21.5, 22.4, 23.10, 24.7, 27.7, 29.45, 12.17, 19.82, 3.7,
            ]
        } else if instrumental && fps == 0 {
            vec![0.5, 2.2, 4., 4.6, 4.8, 5.0, 5.6, 7.8, 11.8, 14.]
        } else if progress {
            REVEAL_TIMES
                .into_iter()
                .chain(REVEAL_TIMES.into_iter().rev().skip(1))
                .collect()
        } else if languages {
            (0..LANGUAGE_LINES.len()).map(|i| i as f64 * 6. + 2.5).collect()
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
            let length = if let Some(raw) = std::env::var_os("FORMA_PV_SECONDS") {
                raw.to_string_lossy().parse::<u32>().unwrap().clamp(1, 600) * 100
            } else if reel.is_some() {
                if selected.as_deref() == Some("roma") {
                    1600
                } else {
                    1200
                }
            } else if summer {
                3000
            } else if with_gap {
                1980
            } else {
                1110
            };
            (0..(fps * length).div_ceil(100))
                .map(|n| n as f64 / fps as f64)
                .collect()
        };
        for (index, &style) in styles.iter().enumerate() {
            if selected.as_ref().is_some_and(|id| id != style.id())
                || (summer && style != LyricStyle::Monet)
            {
                continue;
            }
            if gallery && !style.has_performance() {
                continue;
            }
            if style.has_performance() && !languages {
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
            let mut previous = std::collections::HashMap::new();
            let mut costs = Vec::new();
            let mut layout_ms = Vec::new();
            let mut movie: Option<std::process::Child> = None;
            let record = fps > 0 && std::env::var_os("FORMA_PV_MOVIE").is_some();
            for (frame, &time) in frames.iter().enumerate() {
                let start = std::time::Instant::now();
                handle
                    .update(cx, |view, win, cx| {
                        view.index = index;
                        view.time = time;
                        win.refresh();
                        cx.notify();
                    })
                    .unwrap();
                let draws = || monet::native::DRAWS.get() + reels::native::DRAWS.get();
                let before_draw = draws();
                let (rendered, dpi) = any
                    .update(cx, |_, win, cx| {
                        win.draw(cx).clear(cx);
                        layout_ms.push(start.elapsed().as_secs_f64() * 1000.);
                        if frame == 0 {
                            println!("Device {:?}", win.gpu_specs());
                        }
                        let dpi = win.scale_factor();
                        win.render_to_image().map(|frame| (frame, dpi))
                    })
                    .unwrap()
                    .unwrap();
                costs.push(start.elapsed().as_secs_f64() * 1000.);
                if style.has_performance() {
                    assert!(draws() > before_draw, "GPU pass did not run");
                }
                let target = (
                    (w * dpi).round().min(rendered.width() as f32) as u32,
                    (h * dpi).round().min(rendered.height() as f32) as u32,
                );
                let rendered =
                    image::imageops::crop_imm(&rendered, 0, 0, target.0, target.1).to_image();
                if frame == 0 {
                    if hd {
                        assert_eq!(rendered.dimensions(), (1920, 1080));
                        if summer || reel.is_some() {
                            let painted = |x, y| rendered.get_pixel(x, y).0[..3] != [255; 3];
                            assert!((0..1920).any(|x| painted(x, 1079)), "unpainted last row");
                            assert!((0..1080).any(|y| painted(1919, y)), "unpainted last column");
                        }
                    }
                    println!("{} {}x{}", style.id(), rendered.width(), rendered.height());
                }
                assert!(rendered.width() > 320 && rendered.height() > 90);
                if frame == 0 && let Ok(probes) = std::env::var("FORMA_PV_CLICKS") {
                    any.update(cx, |_, win, cx| probe_clicks(win, cx, w, h, &probes)).unwrap();
                }
                if record {
                    use std::io::Write;
                    use std::os::windows::process::CommandExt;
                    let encoder = movie.get_or_insert_with(|| {
                        let dim = format!("{}x{}", rendered.width(), rendered.height());
                        std::process::Command::new("ffmpeg")
                            .args([
                                "-hide_banner",
                                "-loglevel",
                                "error",
                                "-y",
                                "-f",
                                "rawvideo",
                                "-pixel_format",
                                "rgba",
                                "-video_size",
                                &dim,
                                "-framerate",
                                &fps.to_string(),
                                "-i",
                                "-",
                                "-an",
                                "-vf",
                                "crop=trunc(iw/2)*2:trunc(ih/2)*2",
                                "-c:v",
                                "libx264",
                                "-pix_fmt",
                                "yuv420p",
                                "-preset",
                                "fast",
                                "-crf",
                                "15",
                                "-movflags",
                                "+faststart",
                            ])
                            .arg(directory.join(format!("{}.mp4", style.id())))
                            .stdin(std::process::Stdio::piped())
                            .creation_flags(0x08000000)
                            .spawn()
                            .expect("start ffmpeg")
                    });
                    encoder
                        .stdin
                        .as_mut()
                        .unwrap()
                        .write_all(rendered.as_raw())
                        .unwrap();
                } else if (!progress || frame < REVEAL_TIMES.len())
                    && (fps == 0 || std::env::var_os("FORMA_PV_PROFILE").is_none())
                {
                    let path = directory.join(format!("{}-{frame:04}.png", style.id()));
                    rendered.save(path).unwrap();
                }
                if !instrumental && (languages || edge || progress || ((summer || reel.is_some()) && fps == 0)) {
                    let placement = handle
                        .update(cx, |view, win, _| {
                            let active = view.stage.lyrics.active(time).unwrap_or(0);
                            let pages = view.stage.studio.pages.borrow();
                            let page = &pages
                                .iter()
                                .find(|(key, page)| {
                                    key.style == style && page.lines.contains(&active)
                                })
                                .unwrap_or_else(|| panic!("Missing {style:?} page for line {active} at {time}s"))
                                .1;
                            #[cfg(feature = "cinema-preview")]
                            if matches!(style, LyricStyle::Orbit | LyricStyle::Journal) {
                                // A successful GPU draw alone can also indicate the
                                // older coastal renderer. Require the type layout.
                                assert!(
                                    page.inscription.get().is_some(),
                                    "Missing {style:?} inscription for line {active} at {time}s"
                                );
                                if !previous.contains_key(&time.to_bits()) {
                                    let letters = page.pieces.iter().map(|p| p.letters().len()).sum::<usize>();
                                    println!("{style:?} {time}s line={active} shaped={letters} dual={edge} reduced={reduced}");
                                }
                            }
                            if languages && !previous.contains_key(&time.to_bits()) {
                                report_language(win, page, style, view.font, active, frame);
                            }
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
                        && style == LyricStyle::Roma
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
            if let Some(mut encoder) = movie {
                drop(encoder.stdin.take());
                assert!(encoder.wait().unwrap().success());
            }
            if style.has_performance() && std::env::var_os("FORMA_PV_PROFILE").is_some() {
                let gpu = monet::native::profile::finish();
                assert!(gpu.len() > frames.len() * 9 / 10, "missing GPU timestamps");
                profile("GPU scene pass", gpu);
                profile("CPU layout", layout_ms);
                profile("frame including readback", costs);
            }
        }
        cx.quit();
    });
}

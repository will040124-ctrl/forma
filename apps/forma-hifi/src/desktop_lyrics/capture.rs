//! An isolated native desktop window for regression screenshots and motion.
//! Only built for tests or debug builds. No audio session or user library.
#[cfg(test)]
mod tour;
use super::*;
use crate::lyrics_page::{LoadedLine, LoadedLyrics, LyricStage};
use std::sync::Arc;

pub(super) struct Preview {
    pub time: f64,
    pub show_controls: bool,
    pub locked: bool,
    pub backing: bool,
    pub topmost: bool,
    pub two_line: bool,
    pub font_scale: f32,
    pub theme: DesktopLyricsTheme,
    pub show_translation: bool,
    pub playing: bool,
    pub reduced: bool,
    pub dark_ink: bool,
    pub clock: Option<Instant>,
    pub stage: LyricStage,
}

fn line(start: f64, text: &str) -> LoadedLine {
    let spans = folia_lyrics::graphemes(text);
    let beat = 5. / spans.len().max(1) as f64;
    LoadedLine {
        start,
        end: start + 5.,
        text: text.to_owned(),
        words: spans
            .into_iter()
            .enumerate()
            .map(|(i, span)| {
                let at = start + i as f64 * beat;
                (at, at + beat, text[span].to_owned())
            })
            .collect(),
        ..Default::default()
    }
}

fn stage(lines: Vec<LoadedLine>) -> LyricStage {
    LyricStage::new(Arc::new(LoadedLyrics {
        word_timed: true,
        lines,
    }))
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            time: 7.2,
            show_controls: true,
            locked: false,
            backing: false,
            topmost: true,
            two_line: true,
            font_scale: 1.,
            theme: DesktopLyricsTheme::WarmGold,
            show_translation: true,
            playing: true,
            reduced: false,
            dark_ink: false,
            clock: None,
            stage: stage(vec![
                line(0., "晚风吹过安静的港口"),
                line(5., "一盏灯落在潮汐里"),
                line(10., "远处的云慢慢亮了起来"),
            ]),
        }
    }
}

fn translated() -> Preview {
    let mut cue = line(0., "A quiet tide carries the last light home");
    cue.translation = Some("潮水把最后一缕光带回了家".to_owned());
    Preview {
        time: 2.67,
        two_line: false,
        theme: DesktopLyricsTheme::SkyBlue,
        stage: stage(vec![cue]),
        ..Preview::default()
    }
}

fn compact() -> Preview {
    let mut cue = line(0., "静かな海に朝の光が届く");
    cue.translation = Some("晨光抵达寂静的海面".into());
    cue.romanization = Some("Shizuka na umi ni asa no hikari ga todoku".into());
    Preview {
        time: 2.4,
        font_scale: 1.5,
        theme: DesktopLyricsTheme::ClassicWhite,
        stage: stage(vec![cue]),
        ..Preview::default()
    }
}

pub(crate) fn run_capture_mode(dir: PathBuf, cx: &mut App) {
    std::fs::create_dir_all(&dir).unwrap();
    let bounds = Bounds {
        origin: point(px(8.), px(8.)),
        size: size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)),
    };
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            appears_transparent: true,
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        is_resizable: true,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };

    let view = cx
        .open_window(options, |w, cx| {
            w.resize(bounds.size);
            cx.new(|cx| {
                let mut v = DesktopLyrics::new(None, bounds, w, cx);
                v.preview = Some(Preview::default());
                v
            })
        })
        .expect("native caption preview");
    let any: gpui::AnyWindowHandle = view.into();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        #[cfg(test)]
        {
            any.update(cx, |_, w, cx| {
                w.bounds_changed(cx);
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
            if std::env::var_os("FORMA_UI_DESKTOP_FRAMES").is_some() {
                tour::render(&dir, view, cx).await;
            }
            any.update(cx, |_, w, _| {
                ink::check_native_pages(w);
                tools::check_native_labels(w);
            })
            .unwrap();
        }
        let cases = [
            ("two_line_hover", Preview::default()),
            (
                "two_line_clean",
                Preview {
                    show_controls: false,
                    ..Preview::default()
                },
            ),
            (
                "two_line_backing_hover",
                Preview {
                    backing: true,
                    ..Preview::default()
                },
            ),
            ("single_line_trans_hover", translated()),
            (
                "locked_unlock_pill",
                Preview {
                    locked: true,
                    ..Preview::default()
                },
            ),
            (
                "white",
                Preview {
                    theme: DesktopLyricsTheme::ClassicWhite,
                    ..Preview::default()
                },
            ),
            (
                "adjust",
                Preview {
                    theme: DesktopLyricsTheme::MintGreen,
                    ..Preview::default()
                },
            ),
            (
                "ink",
                Preview {
                    dark_ink: true,
                    ..Preview::default()
                },
            ),
            (
                "ink_white",
                Preview {
                    theme: DesktopLyricsTheme::ClassicWhite,
                    dark_ink: true,
                    ..Preview::default()
                },
            ),
            (
                "ink_adjust",
                Preview {
                    dark_ink: true,
                    ..Preview::default()
                },
            ),
            (
                "ink_translation",
                Preview {
                    dark_ink: true,
                    ..translated()
                },
            ),
            ("compact", compact()),
            ("compact_adjust", compact()),
        ];
        for (name, scene) in cases {
            let viewport = if name.starts_with("compact") {
                size(px(MIN_WIDTH), px(MIN_HEIGHT))
            } else {
                bounds.size
            };
            view.update(cx, |v, w, cx| {
                if w.viewport_size() != viewport {
                    w.resize(viewport);
                }
                v.preview = Some(scene);
                v.tools.adjusting = name.ends_with("adjust");
                cx.notify();
            })
            .unwrap();
            cx.background_executor()
                .timer(Duration::from_millis(32))
                .await;
            let image = any
                .update(cx, |_, w, cx| {
                    w.bounds_changed(cx);
                    for _ in 0..3 {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    }
                    w.render_to_image().unwrap()
                })
                .unwrap();
            assert!(image.pixels().any(|p| p.0[3] > 40), "empty {name}");
            assert!(image.pixels().any(|p| p.0[3] == 0), "opaque {name}");
            image.save(dir.join(format!("{name}-raw.png"))).unwrap();
            composite_over_light_and_dark(&image)
                .save(dir.join(format!("{name}.png")))
                .unwrap();
            println!("{name} {}x{}", image.width(), image.height());
        }
        #[cfg(all(test, windows))]
        tour::check_scales(&dir, view, cx).await;
        any.update(cx, |_, w, _| w.remove_window()).unwrap();
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "requires an isolated native GPU window"]
fn render_desktop_lyrics() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("FORMA_UI_FRAMES")
        .map(PathBuf::from)
        .unwrap_or_else(|| tmp.path().to_owned());
    gpui_platform::application().run(move |cx| run_capture_mode(dir, cx));
}

fn composite_over_light_and_dark(fg: &image::RgbaImage) -> image::RgbaImage {
    let fw = fg.width();
    let fh = fg.height();
    let pad = 24u32;
    let panel_w = fw + pad * 2;
    let panel_h = fh + pad * 2;
    let div_h = 12u32;
    let total_h = panel_h * 2 + div_h;
    let mut canvas = image::RgbaImage::new(panel_w, total_h);

    for y in 0..total_h {
        for x in 0..panel_w {
            let px_rgb = if y < panel_h {
                let tx = x as f32 / panel_w.max(1) as f32;
                let ty = y as f32 / panel_h.max(1) as f32;
                let wave = ((tx * 5.0 + ty * 3.0).sin() * 0.5 + 0.5) * 14.0;
                let r = (218.0 + 20.0 * tx + wave * 0.6).clamp(215.0, 245.0) as u8;
                let g = (228.0 + 14.0 * ty + wave * 0.5).clamp(225.0, 248.0) as u8;
                let b = (238.0 + 10.0 * (1.0 - ty) + wave * 0.4).clamp(235.0, 252.0) as u8;
                [r, g, b, 255]
            } else if y < panel_h + div_h {
                [28, 32, 38, 255]
            } else {
                let by = (y - panel_h - div_h) as f32 / panel_h.max(1) as f32;
                let bx = x as f32 / panel_w.max(1) as f32;
                let r = (18.0 + 18.0 * bx).clamp(18.0, 36.0) as u8;
                let g = (22.0 + 22.0 * by).clamp(22.0, 44.0) as u8;
                let b = (32.0 + 26.0 * (bx * 0.5 + by * 0.5)).clamp(32.0, 58.0) as u8;
                [r, g, b, 255]
            };
            canvas.put_pixel(x, y, image::Rgba(px_rgb));
        }
    }

    let top_y0 = pad;
    let bot_y0 = panel_h + div_h + pad;
    for y0 in [top_y0, bot_y0] {
        for fy in 0..fh {
            for fx in 0..fw {
                let f = fg.get_pixel(fx, fy).0;
                let fa = f[3] as f32 / 255.0;
                let bg = canvas.get_pixel(pad + fx, y0 + fy).0;
                let blend = |fc: u8, bc: u8| -> u8 {
                    (fc as f32 + bc as f32 * (1.0 - fa))
                        .clamp(0.0, 255.0)
                        .round() as u8
                };
                canvas.put_pixel(
                    pad + fx,
                    y0 + fy,
                    image::Rgba([
                        blend(f[0], bg[0]),
                        blend(f[1], bg[1]),
                        blend(f[2], bg[2]),
                        255,
                    ]),
                );
            }
        }
    }
    canvas
}

#[test]
fn desktop_pages_wake_at_their_own_words_with_motion_off() {
    let mut cue = line(0., "河流入海");
    cue.words = vec![
        (0., 0.5, "河".into()),
        (0.5, 1., "流".into()),
        (3., 4., "入".into()),
        (4., 5., "海".into()),
    ];
    let stage = stage(vec![cue]);
    let pages = [0, 6];
    for (time, expected, next) in [
        (0., 0, Some(3.)),
        (1.9, 0, Some(3.)),
        (3., 1, None),
        (5., 1, None),
        (1., 0, Some(3.)),
    ] {
        let ((from, _, t), wake) = stage.desktop_timing(0, time, false, &pages);
        assert_eq!(layout::active_page(&pages, from, t), expected);
        assert_eq!(wake, next);
    }
    let (front, next) = stage.desktop_timing(0, 2., true, &pages);
    assert_eq!(front.2, 0.);
    assert_eq!(layout::active_page(&pages, front.0, front.2), 0);
    assert_eq!(next, Some(3.));
    let (_, next) = stage.desktop_timing(0, 2., false, &[0]);
    assert_eq!(next, None);
}

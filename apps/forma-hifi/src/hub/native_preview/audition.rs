//! End-to-end virtual-output check of the normal playback path, with no
//! library access or audible output. Supply the short sample FLAC and TTML.
use super::*;
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires Windows, a dedicated process and a sample FLAC with a TTML sidecar"]
fn play_monet_sample() {
    let Some(file) = std::env::var_os("FORMA_REEL_SAMPLE")
        .or_else(|| std::env::var_os("FORMA_MONET_SAMPLE"))
        .map(PathBuf::from)
    else {
        panic!("set FORMA_REEL_SAMPLE to the sample FLAC");
    };
    let theme = std::env::var("FORMA_REEL_STYLE")
        .map(|id| {
            LyricStyle::CURATED
                .into_iter()
                .find(|s| s.id() == id)
                .expect("unknown style")
        })
        .unwrap_or(LyricStyle::Monet);
    let instrumental = std::env::var_os("FORMA_REEL_INSTRUMENTAL").is_some();
    let track = forma_library::read_track(&file).unwrap();
    let duration = track.duration;
    let tmp = tempfile::tempdir().unwrap();
    let out = std::env::var_os("FORMA_UI_FRAMES")
        .map(PathBuf::from)
        .unwrap_or_else(|| tmp.path().to_owned());
    std::fs::create_dir_all(&out).unwrap();
    let passed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let complete = passed.clone();
    gpui_platform::application().run(move |cx| {
        let handle = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| AppState::new(cx, tmp.path().to_owned())),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = handle.into();
        handle
            .update(cx, |state, window, cx| {
                state.engine =
                    forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
                state.select_stage_scene(theme, cx);
                state.preview_lyrics(track, window, cx);
                assert_eq!(state.lyric_style, theme);
                println!("preview seed={}", state.stage_song_id());
            })
            .unwrap();
        cx.spawn(async move |cx| {
            let started = Instant::now();
            let mut captures = match theme {
                LyricStyle::Monet => vec![
                    (1.2, "field"),
                    (3.6, "sky"),
                    (9.47, "grass"),
                    (12.17, "poppy"),
                    (12.83, "parasol"),
                    (19.61, "walk"),
                    (24.8, "letter"),
                    (28.1, "trail"),
                ],
                LyricStyle::Roma => vec![
                    (2.8, "silk"),
                    (4.93, "stair"),
                    (8.96, "vault"),
                    (11.35, "stone"),
                    (14.8, "sun"),
                ],
                LyricStyle::Album => vec![
                    (1.3, "disc"),
                    (3.81, "rest"),
                    (5.2, "fold"),
                    (8.05, "flight"),
                    (11.2, "flock"),
                ],
                LyricStyle::Mad | LyricStyle::Coast if duration >= 185. => vec![
                    (19.25, "verse"),
                    (55.3, "horizon"),
                    (111.3, "fracture"),
                    (133., "bridge"),
                    (159.3, "daylight"),
                    (183.3, "outro"),
                ],
                _ => vec![
                    (1.21, "burst"),
                    (2.61, "rush"),
                    (4.19, "eclipse"),
                    (5.01, "still"),
                    (7.28, "line"),
                    (8.37, "drop"),
                    (11.61, "dawn"),
                ],
            }
            .into_iter()
            .peekable();
            let mut n = 0usize;
            let mut frozen = 0usize;
            let mut prior = 0.;
            let mut worst = 0f64;
            let mut ready = false;
            let mut analysed = false;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(4))
                    .await;
                let img = any
                    .update(cx, |_, win, cx| {
                        win.refresh();
                        win.draw(cx).clear(cx);
                        win.render_to_image().unwrap()
                    })
                    .unwrap();
                let (audio, stage, style, parsed, has_map) = handle
                    .update(cx, |state, _, _| {
                        let text = if instrumental {
                            state.lyric_sources.ready && state.instrumental_active()
                        } else {
                            state.lyric.as_ref().is_some_and(|s| {
                                s.lyrics.word_timed
                                    && if theme == LyricStyle::Monet {
                                        s.lyrics.lines.len() == 5
                                    } else {
                                        !s.lyrics.lines.is_empty()
                                    }
                            })
                        };
                        (
                            state.snap.position,
                            state.lyric_time(),
                            state.lyric_style,
                            text,
                            state.analysis.ready.is_some(),
                        )
                    })
                    .unwrap();
                if has_map && parsed && !analysed {
                    analysed = true;
                    let choice = handle
                        .update(cx, |state, _, _| state.mad_element())
                        .unwrap();
                    println!("local rhythm ready at {audio:.3}s, MAD {choice:?}");
                    if let Ok(expected) = std::env::var("FORMA_REQUIRE_ELEMENT") {
                        assert_eq!(format!("{choice:?}").to_lowercase(), expected);
                    }
                }
                if parsed && !ready {
                    ready = true;
                    println!(
                        "{} ready in {:.1}ms",
                        if instrumental {
                            "instrumental"
                        } else {
                            "sidecar"
                        },
                        started.elapsed().as_secs_f64() * 1000.
                    );
                }
                if audio > 0.7 {
                    n += 1;
                    frozen += usize::from(stage == prior);
                    worst = worst.max((stage - audio).abs());
                    assert!(stage >= prior, "clock reversed at {stage}");
                    assert_eq!(style, theme);
                    prior = stage;
                }
                if let Some(&(at, label)) = captures.peek()
                    && stage >= at
                {
                    assert!(parsed);
                    let palette = handle
                        .update(cx, |state, _, _| state.stage_backdrop.album_colors(theme))
                        .unwrap();
                    println!("palette={palette:x?}");
                    img.save(out.join(format!("{label}.png"))).unwrap();
                    println!("{label} audio={audio:.3} stage={stage:.3}");
                    captures.next();
                }
                if audio >= duration - 0.06 || started.elapsed().as_secs_f64() > duration + 20. {
                    break;
                }
            }
            println!(
                "live frames={n} held={frozen} largest audio delta={:.3}ms",
                worst * 1000.
            );
            complete.store(
                ready
                    && (std::env::var_os("FORMA_REQUIRE_RHYTHM").is_none() || analysed)
                    && captures.peek().is_none()
                    && n > (duration * 10.) as usize
                    && worst < 0.016,
                std::sync::atomic::Ordering::Release,
            );
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(passed.load(std::sync::atomic::Ordering::Acquire));
}

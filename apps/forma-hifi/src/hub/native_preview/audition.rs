//! End-to-end virtual-output check of the normal playback path, with no
//! library access or audible output. Supply the short sample FLAC and TTML.
//! Set FORMA_LIVE_HD=1 to request a 1920x1080 physical client area.
use super::*;
use std::time::{Duration, Instant};

#[derive(Default)]
struct LiveCadence {
    previous: Option<(Instant, f64, u64)>,
    first: Option<f64>,
    last: f64,
    gaps: Vec<Duration>,
}

impl LiveCadence {
    fn sample(&mut self, now: Instant, audio: f64, seek: Option<u64>) {
        // Break the sequence across a pending or completed seek. Don't trim
        // long real stalls by comparing the wall clock to the playhead.
        let Some(seek) = seek else {
            self.previous = None;
            return;
        };
        if let Some((before, at, previous_seek)) = self.previous.replace((now, audio, seek))
            && previous_seek == seek
        {
            self.first.get_or_insert(at);
            self.last = audio;
            self.gaps.push(now.duration_since(before));
        }
    }

    fn report(mut self) {
        let Some(first) = self.first else {
            println!("live cadence: no eligible intervals");
            return;
        };
        self.gaps.sort_unstable();
        let n = self.gaps.len();
        let percentile = |p: usize| self.gaps[(p * n).div_ceil(100) - 1].as_secs_f64() * 1000.;
        let over = |us| {
            self.gaps
                .iter()
                .filter(|&&d| d > Duration::from_micros(us))
                .count()
        };
        println!(
            "live GPUI draw loop (4ms poll) audio={first:.3}..{:.3}s intervals={n} \
             p50={:.2}ms p95={:.2}ms p99={:.2}ms >16.67ms={} >33.33ms={}",
            self.last,
            percentile(50),
            percentile(95),
            percentile(99),
            over(16_670),
            over(33_330)
        );
    }
}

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
        crate::desktop::attach_preview(handle, cx);
        let any: gpui::AnyWindowHandle = handle.into();
        let hd = std::env::var("FORMA_LIVE_HD").as_deref() == Ok("1");
        if hd {
            // Hidden Win32 windows defer initial placement. Account for the
            // non-client border in physical pixels before starting playback.
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows::Win32::{
                Foundation::{HWND, RECT},
                UI::WindowsAndMessaging::*,
            };
            let native = any
                .update(cx, |_, win, _| {
                    let raw = HasWindowHandle::window_handle(win).unwrap();
                    let RawWindowHandle::Win32(raw) = raw.as_raw() else {
                        unreachable!()
                    };
                    HWND(raw.hwnd.get() as *mut _)
                })
                .unwrap();
            let (mut outer, mut client) = (RECT::default(), RECT::default());
            unsafe {
                GetWindowRect(native, &mut outer).unwrap();
                GetClientRect(native, &mut client).unwrap();
                SetWindowPos(
                    native,
                    None,
                    0,
                    0,
                    1920 + (outer.right - outer.left) - client.right,
                    1080 + (outer.bottom - outer.top) - client.bottom,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .unwrap();
            }
        }
        handle
            .update(cx, |state, window, cx| {
                if hd {
                    window.bounds_changed(cx);
                }
                println!(
                    "live viewport={:?} scale={} hd={hd}",
                    window.viewport_size(),
                    window.scale_factor()
                );
                state.engine =
                    forma_audio::Engine::spawn(|| Box::new(forma_audio::NullSink::new()));
                state.select_stage_scene(theme, cx);
                state.preview_lyrics(track, window, cx);
                if let Some(mode)=std::env::var("FORMA_REEL_INK").ok().and_then(|s|crate::lyric_ink::Reveal::parse(&s)){
                    state.writing.set(theme, mode);
                }
                if std::env::var_os("FORMA_REEL_READING").is_some(){
                    state.show_translation=true;
                    state.show_romanization=true;
                }
                assert_eq!(state.lyric_style, theme);
                println!("preview seed={}", state.stage_song_id());
            })
            .unwrap();
        cx.spawn(async move |cx| {
            let started = Instant::now();
            let mut captures = match theme {
                LyricStyle::Doom | LyricStyle::Nebbia => [
                    (2.31, "clock"), (5.94, "line"), (6.64,"solo"), (9.40,"scripts"), (11.22, "birds"), (11.58, "phrase"),
                    (15.54, "wall"), (18.20, "warning"), (24.91, "train"), (25.57,"answer"),
                    (28.10, "surge"), (31.07, "eclipse"), (32.77, "dark"),
                    (34.83, "return"), (37.86, "coda"), (38.84, "mixed"),
                ].into_iter().map(|(at,name)| (at*duration/40.,name)).collect(),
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
                LyricStyle::Mad | LyricStyle::Coast | LyricStyle::Orbit | LyricStyle::Journal
                    if duration >= 185. =>
                {
                    vec![
                        (19.25, "verse"),
                        (55.3, "horizon"),
                        (111.3, "fracture"),
                        (133., "bridge"),
                        (159.3, "daylight"),
                        (183.3, "outro"),
                    ]
                }
                // Express and Satellite each last 30 seconds. Capture either
                // side of their chorus changes, including the ink boundary.
                LyricStyle::Orbit | LyricStyle::Journal if duration >= 29.5 => vec![
                    (2.10, "01-opening"),
                    (5.15, "02-response"),
                    (10.75, "03-hold"),
                    (12.00, "04-first-cut"),
                    (14.10, "05-entry"),
                    (17.10, "06-close"),
                    (18.00, "07-second-cut"),
                    (22.26, "08-after"),
                    (26.13, "09-return"),
                    (29.00, "10-ending"),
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
            let mut cadence = LiveCadence::default();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(4))
                    .await;
                any.update(cx, |_, win, cx| {
                    win.refresh();
                    win.draw(cx).clear(cx);
                })
                .unwrap();
                let now = Instant::now();
                let (audio, stage, style, parsed, has_map, playing_seek) = handle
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
                            (state.snap.playing && !state.lyric_seek_pending(&state.snap))
                                .then_some(state.snap.completed_seek),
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
                if parsed && audio >= 1.0 && audio < duration - 0.1 {
                    cadence.sample(now, audio, playing_seek);
                } else {
                    cadence.previous = None;
                }
                if let Some(&(at, label)) = captures.peek()
                    && stage >= at
                {
                    assert!(parsed);
                    // Only read the GPU back for requested stills. The next
                    // interval would include this readback and PNG encoding.
                    cadence.previous = None;
                    let img = any
                        .update(cx, |_, win, _| win.render_to_image().unwrap())
                        .unwrap();
                    // Hidden windows defer DirectXSurface::draw until readback.
                    if theme == LyricStyle::Doom {
                        assert!(handle.update(cx, |s,_,_| s.stage_backdrop.relief_ready()).unwrap(),
                            "native wall did not present after readback");
                    }
                    let palette = handle
                        .update(cx, |state, _, _| state.stage_backdrop.album_colors(theme))
                        .unwrap();
                    println!("palette={palette:x?}");
                    img.save(out.join(format!("{label}.png"))).unwrap();
                    println!(
                        "{label} audio={audio:.3} stage={stage:.3} drawn={}x{}",
                        img.width(),
                        img.height()
                    );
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
            cadence.report();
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

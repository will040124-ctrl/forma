//! Compare native CeramicMatte surfaces with the 2× film in tools/forma-ceramic/bake.py.
use super::*;
use forma_ui::{Porcelain, PorcelainKeys, PorcelainShape, paint_porcelain};
use gpui::Render;

#[derive(Clone, Copy)]
enum Part {
    Bank,
    Latch,
    Return,
    Button,
    Fader,
    Switch,
}

impl Part {
    // Opening and exterior pad in atlas texels. Use the top-left colour of
    // each bare *-film--1.png so the background stays constant across poses.
    fn tile(self) -> (&'static str, u32, u32, u32, u32) {
        match self {
            Self::Bank => ("bank", 480, 80, 16, 0xe4e1de),
            Self::Latch => ("latch", 480, 80, 16, 0xe4e1de),
            Self::Return => ("return", 192, 80, 16, 0xe2e0dc),
            Self::Button => ("button", 160, 80, 16, 0xe2e0dc),
            Self::Fader => ("fader", 64, 80, 16, 0xe1dfdc),
            Self::Switch => ("switch", 144, 64, 12, 0xe2e0dc),
        }
    }
}

#[derive(Clone, Copy)]
struct Sample(Part, u32);

impl Render for Sample {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Self(part, frame) = *self;
        let (name, width, height, pad, paper) = part.tile();
        div().size_full().bg(rgb(paper)).child(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    let scale = 2. / w.scale_factor();
                    let logical = |n: u32| px(n as f32 * scale);
                    let count = if matches!(part, Part::Bank | Part::Latch) {
                        3
                    } else {
                        1
                    };
                    let step = width / count;
                    let keys = PorcelainKeys::new(count as usize);
                    for i in 0..count {
                        let shape = match part {
                            Part::Bank | Part::Latch => PorcelainShape::Segment {
                                first: i == 0,
                                last: i == 2,
                            },
                            Part::Return => PorcelainShape::Command,
                            Part::Button => PorcelainShape::Floating,
                            Part::Fader => PorcelainShape::Fader,
                            Part::Switch => PorcelainShape::Switch {
                                position: (frame % 33) as f32 / 32.,
                            },
                        };
                        let depth = match part {
                            Part::Switch => (frame / 33) as f32,
                            Part::Latch => {
                                let t = (frame % 15 + 1) as f32 / 15.;
                                let smooth = |x: f32| {
                                    let x = x.clamp(0., 1.);
                                    x * x * (3. - 2. * x)
                                };
                                if i == frame / 15 {
                                    smooth(t / 0.68)
                                } else if i == (frame / 15 + 2) % 3 {
                                    1. - smooth((t - 0.28) / 0.72)
                                } else {
                                    0.
                                }
                            }
                            _ => frame as f32 / 6.,
                        };
                        let bounds = Bounds::new(
                            point(logical(pad + i * step), logical(pad)),
                            size(logical(step), logical(height)),
                        );
                        let state = Porcelain::new(shape, depth, 0., 1.);
                        let painted = if count == 1 {
                            paint_porcelain(w, bounds, true, state)
                        } else {
                            keys.paint(i as usize, w, bounds, true, state)
                        };
                        assert!(painted, "{name} GPU unavailable");
                    }
                },
            )
            .size_full(),
        )
    }
}

#[test]
#[ignore = "hidden Windows renderer, dedicated process"]
fn compare_ceramic_controls() {
    let out = PathBuf::from(std::env::var_os("FORMA_UI_FRAMES").unwrap()).join("gpu");
    std::fs::create_dir_all(&out).unwrap();
    let done = Rc::new(Cell::new(false));
    let finish = done.clone();
    gpui_platform::application().run(move |cx| {
        let win = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Sample(Part::Bank, 0)),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        any.update(cx, |_, w, _| {
            // Leave slack for OS rounding. Crop only, never resample a readback.
            let dpi = w.scale_factor();
            w.resize(size(px(1056. / dpi), px(256. / dpi)));
        })
        .unwrap();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            any.update(cx, |_, w, cx| w.bounds_changed(cx)).unwrap();
            for part in [
                Part::Bank,
                Part::Latch,
                Part::Return,
                Part::Button,
                Part::Fader,
                Part::Switch,
            ] {
                let (name, width, height, pad, _) = part.tile();
                let (width, height) = (2 * (width + pad * 2), 2 * (height + pad * 2));
                let frames = match part {
                    Part::Switch => 66,
                    Part::Latch => 45,
                    _ => 7,
                };
                let mut previous = None;
                for i in 0..frames {
                    win.update(cx, |sample, _, cx| {
                        *sample = Sample(part, i);
                        cx.notify();
                    })
                    .unwrap();
                    let frame = any
                        .update(cx, |_, w, cx| {
                            w.refresh();
                            w.draw(cx).clear(cx);
                            w.render_to_image().unwrap()
                        })
                        .unwrap();
                    assert!(frame.width() >= width && frame.height() >= height);
                    let crop = image::imageops::crop_imm(&frame, 0, 0, width, height).to_image();
                    let paper = crop.get_pixel(0, 0)[1];
                    assert!(
                        crop.pixels().any(|p| p[1].abs_diff(paper) > 1),
                        "{name}-{i} blank"
                    );
                    assert!(previous.as_ref() != Some(&crop), "{name}-{i} did not move");
                    crop.save(out.join(format!("{name}-{i:02}.png"))).unwrap();
                    previous = Some(crop);
                }
                println!("{name} {width}×{height} × {frames}");
            }
            finish.set(true);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(done.get());
}

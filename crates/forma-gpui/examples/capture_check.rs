use std::time::Duration;

use forma_gpui::Backdrop;
use forma_material::{AetherPreset, AetherQuality, MaterialSpec, SurfaceRect};
use gpui::{
    App, Bounds, Context, Render, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    prelude::*, rgb, size,
};
use gpui_platform::application;

const BACKGROUND: u32 = 0x336699;

struct Base;

impl Render for Base {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(BACKGROUND))
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(gpui::px(400.0), gpui::px(300.0)), cx);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Forma backdrop capture check".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|_cx| Base),
            )
            .expect("open capture check window");

        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(800))
                .await;
            let result = window.update(cx, |_, window, _| Backdrop::capture(window));
            match result {
                Ok(Ok(backdrop)) => {
                    let width = backdrop.width();
                    let height = backdrop.height();
                    let index = ((height / 2) * width + width / 2) * 4;
                    let pixels = backdrop.rgba();
                    let center = (pixels[index], pixels[index + 1], pixels[index + 2]);
                    let expected = (
                        ((BACKGROUND >> 16) & 0xff) as u8,
                        ((BACKGROUND >> 8) & 0xff) as u8,
                        (BACKGROUND & 0xff) as u8,
                    );
                    let close = |a: u8, b: u8| a.abs_diff(b) <= 8;
                    let ok = close(center.0, expected.0)
                        && close(center.1, expected.1)
                        && close(center.2, expected.2);
                    let surface = backdrop.material_surface(
                        SurfaceRect::new(20.0, 20.0, 160.0, 100.0),
                        MaterialSpec::preset(AetherPreset::Clear, AetherQuality::Lite),
                        6.0,
                    );
                    println!(
                        "BACKDROP {} {}x{} center={:?} expected={:?} surface={}",
                        if ok { "OK" } else { "MISMATCH" },
                        width,
                        height,
                        center,
                        expected,
                        surface.is_some()
                    );
                    let success = ok && surface.is_some();
                    cx.update(|cx| cx.quit());
                    if !success {
                        std::process::exit(1);
                    }
                }
                Ok(Err(error)) => {
                    eprintln!("BACKDROP CAPTURE FAILED: {error:#}");
                    cx.update(|cx| cx.quit());
                    std::process::exit(1);
                }
                Err(_) => {
                    eprintln!("BACKDROP CAPTURE FAILED: window unavailable");
                    cx.update(|cx| cx.quit());
                    std::process::exit(1);
                }
            }
        })
        .detach();
    });
}

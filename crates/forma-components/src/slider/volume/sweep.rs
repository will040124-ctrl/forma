//! Render all subpixel phases on a real GPUI surface. This is independent
//! of decoder timing and does not change the desktop's display settings.
use super::*;
use gpui::{
    AppContext, Context, IntoElement, ParentElement, Render, Styled, WindowOptions, canvas, div,
};
use std::{cell::Cell, rc::Rc, time::Duration};

struct Sweep(ControlPalette);

fn center(i: i32) -> (f32, f32) {
    (
        (32 + (i % 8) * 48) as f32 + i as f32 / 32.,
        (32 + (i / 8) * 52) as f32,
    )
}

impl Render for Sweep {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = self.0;
        div().size_full().bg(rgb(palette.card)).child(
            canvas(
                |_, _, _| (),
                move |_, _, w, _| {
                    let scale = w.scale_factor();
                    for i in 0..32 {
                        let (x, y) = center(i);
                        let position = point(px(x / scale), px(y / scale));
                        let cap = Bounds::centered_at(
                            position,
                            size(px(PLAYER_GRIP.0), px(PLAYER_GRIP.1)),
                        );
                        paint_ceramic_thumb(w, cap, palette, 0., 0.);
                    }
                },
            )
            .size_full(),
        )
    }
}

#[test]
#[ignore = "Native Windows renderer. Run in a dedicated process"]
fn moving_ceramic_index_has_constant_weight_at_fractional_dpi() {
    let contrast = Rc::new(Cell::new(0f32));
    let result = contrast.clone();
    gpui_platform::application().run(move |cx| {
        let win = cx
            .open_window(
                WindowOptions {
                    show: false,
                    focus: false,
                    titlebar: None,
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Sweep(ControlPalette::LIGHT)),
            )
            .unwrap();
        let any: gpui::AnyWindowHandle = win.into();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let mut worst = 1f32;
            for p in [ControlPalette::LIGHT, ControlPalette::DARK] {
                win.update(cx, |s, _, cx| {
                    forma_gpui::prepare_porcelain(!p.is_dark(), cx);
                    s.0 = p;
                    cx.notify();
                })
                .unwrap();
                for scale in [1., 1.25, 1.5, 1.75, 2.] {
                    let frame = any
                        .update(cx, |_, w, cx| {
                            w.set_scale_factor(scale);
                            w.draw(cx).clear(cx);
                            w.render_to_image().unwrap()
                        })
                        .unwrap();
                    let mut low = f32::MAX;
                    let mut high = 0f32;
                    for i in 0..32 {
                        let (x, y) = center(i);
                        let column = |dx: i32| {
                            let x = (x.floor() as i32 + dx) as u32;
                            (y as u32 - 2..y as u32 + 2)
                                .map(|j| f32::from(frame.get_pixel(x, j)[1]))
                                .sum::<f32>()
                                / 4.
                        };
                        let side = (3.25 * scale).round() as i32;
                        let face = (column(-side) + column(side)) * 0.5;
                        let polarity = if p.is_dark() { 1. } else { -1. };
                        let reach = (1.5 * scale).ceil() as i32;
                        let total = (-reach..=reach)
                            .map(|dx| (polarity * (column(dx) - face)).max(0.))
                            .sum::<f32>()
                            / scale;
                        low = low.min(total);
                        high = high.max(total);
                    }
                    println!(
                        "dark={} scale={scale:.2} low={low:.1} high={high:.1} ratio={:.4}",
                        p.is_dark(),
                        low / high
                    );
                    worst = worst.min(if high > 85. { low / high } else { 0. });
                }
            }
            result.set(worst);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    // Keep assertions outside the native window's callback boundary.
    let worst = contrast.get();
    assert!(worst > 0.80, "index loses contrast during travel: {worst:.3}");
}

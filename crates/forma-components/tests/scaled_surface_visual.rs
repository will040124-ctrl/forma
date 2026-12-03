//! Pixel-level proof that ScaledSurface stretches a fixed design layout.

use forma_components::{ScaledSurface, SubpixelSurface};
use gpui::{
    Context, PathBuilder, Render, TestAppContext, Window, canvas, div, point, prelude::*, px, rgb,
    size,
};

struct Host;

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        ScaledSurface::new(
            size(px(10.0), px(10.0)),
            size(px(40.0), px(40.0)),
            div().size_full().bg(rgb(0xff0000)),
        )
        .into_any_element()
    }
}

#[gpui::test]
fn design_space_child_is_painted_at_the_live_size(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(60.0), px(60.0)), |_, _cx| Host);
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.debug_quad_bounds())
        .unwrap();
    assert!(
        bounds.iter().any(|bounds| {
            (f32::from(bounds.size.width) - 40.0).abs() < 0.5
                && (f32::from(bounds.size.height) - 40.0).abs() < 0.5
        }),
        "the 10x10 design-space square must be painted at 40x40: {bounds:?}"
    );
}

#[gpui::test]
fn design_space_paths_are_painted_at_the_live_size(cx: &mut TestAppContext) {
    struct PathHost;

    impl Render for PathHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let icon = canvas(
                |bounds, _, _| bounds,
                |_outer, bounds, window, _| {
                    let x = f32::from(bounds.origin.x);
                    let y = f32::from(bounds.origin.y);
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let mut path = PathBuilder::fill();
                    path.add_polygon(
                        &[
                            point(px(x), px(y)),
                            point(px(x + w), px(y)),
                            point(px(x + w), px(y + h)),
                            point(px(x), px(y + h)),
                        ],
                        true,
                    );
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(0x112233));
                    }
                },
            )
            .size_full();
            ScaledSurface::new(
                size(px(10.0), px(10.0)),
                size(px(40.0), px(40.0)),
                icon,
            )
            .into_any_element()
        }
    }

    let window = cx.open_window(size(px(60.0), px(60.0)), |_, _cx| PathHost);
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.debug_path_bounds())
        .unwrap();
    let path = bounds.first().expect("the icon path must reach the scene");
    // The binner dilates the path by a subpixel margin, so allow a pixel.
    assert!(
        (f32::from(path.size.width) - 40.0).abs() <= 2.5
            && (f32::from(path.size.height) - 40.0).abs() <= 2.5,
        "the 10x10 design-space path must be painted at 40x40: {path:?}"
    );
}

#[gpui::test]
fn subpixel_surface_keeps_fractional_layout_and_paint_bounds(cx: &mut TestAppContext) {
    struct SubpixelHost;

    impl Render for SubpixelHost {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().relative().size_full().child(SubpixelSurface::new(
                div()
                    .absolute()
                    .left(px(10.3))
                    .top(px(11.7))
                    .w(px(40.2))
                    .h(px(30.6))
                    .bg(rgb(0x112233)),
            ))
        }
    }

    let window = cx.open_window(size(px(100.0), px(100.0)), |_, _cx| SubpixelHost);
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.debug_quad_bounds())
        .unwrap();
    let quad = bounds
        .iter()
        .find(|bounds| f32::from(bounds.size.width) > 35.0)
        .unwrap_or_else(|| panic!("the subpixel card must reach the scene: {bounds:?}"));
    assert!(
        (f32::from(quad.origin.x) - 10.3).abs() < 0.2
            && (f32::from(quad.origin.y) - 11.7).abs() < 0.2
            && (f32::from(quad.size.width) - 40.2).abs() < 0.2
            && (f32::from(quad.size.height) - 30.6).abs() < 0.2,
        "layout and paint must keep subpixel bounds: {quad:?}"
    );
}
//! Layout-level evidence for the slider: the pointer mapping must agree with the
//! geometry the engine actually paints, in fixed, fill and vertical modes.

use std::{cell::Cell, rc::Rc};

use forma_components::Slider;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, Modifiers, Render, TestAppContext, VisualTestContext,
    Window, WindowHandle, div, point, prelude::*, px, size,
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Fixed,
    Fill,
    Vertical,
}

struct Host {
    focus: FocusHandle,
    drag: Rc<Cell<bool>>,
    mode: Mode,
    value: f32,
}

impl Host {
    fn new(mode: Mode, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            drag: Rc::new(Cell::new(false)),
            mode,
            value: 0.0,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut slider = Slider::<Self>::new(
            ElementId::Name("slider:layout".into()),
            self.value,
            0.0,
            100.0,
            &self.focus,
            self.drag.clone(),
            |this, value, _, cx| {
                this.value = value;
                cx.notify();
            },
        )
        .step(1.0);

        slider = match self.mode {
            Mode::Fixed => slider.width(400.0),
            Mode::Fill => slider.fill(true),
            Mode::Vertical => slider.vertical(true).length(200.0),
        };

        div()
            .size_full()
            .child(slider.into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx))
    }
}

fn open(mode: Mode, cx: &mut TestAppContext) -> WindowHandle<Host> {
    let window = cx.open_window(size(px(400.0), px(240.0)), |_, cx| Host::new(mode, cx));
    cx.run_until_parked();
    window
}

fn click_at(
    window: WindowHandle<Host>,
    cx: &mut TestAppContext,
    x: f32,
    y: f32,
) -> f32 {
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(point(px(x), px(y)), Modifiers::default());
    window.update(cx, |host, _, _| host.value).unwrap()
}

#[gpui::test]
fn fixed_width_slider_maps_pointer_to_value(cx: &mut TestAppContext) {
    let window = open(Mode::Fixed, cx);
    // travel = 400 - 18; the thumb radius offsets the lane start.
    let value = click_at(window, cx, 200.0, 17.0);
    assert!((value - 50.0).abs() <= 1.0, "expected ~50, got {value}");
}

#[gpui::test]
fn fill_slider_uses_the_painted_parent_width(cx: &mut TestAppContext) {
    let window = open(Mode::Fill, cx);
    let mid = click_at(window, cx, 200.0, 17.0);
    assert!((mid - 50.0).abs() <= 1.0, "expected ~50, got {mid}");

    let max = click_at(window, cx, 391.0, 17.0);
    assert!((max - 100.0).abs() <= 1.0, "expected ~100, got {max}");

    let min = click_at(window, cx, 9.0, 17.0);
    assert!(min.abs() <= 1.0, "expected ~0, got {min}");
}

#[gpui::test]
fn vertical_slider_grows_upward(cx: &mut TestAppContext) {
    let window = open(Mode::Vertical, cx);
    // travel = 200 - 18, measured from the bottom of the track.
    let top = click_at(window, cx, 17.0, 18.0);
    assert!((top - 100.0).abs() <= 1.0, "top should be max, got {top}");

    // The track spans y in [0, 200); 199 is the last row inside it.
    let bottom = click_at(window, cx, 17.0, 199.0);
    assert!(bottom.abs() <= 1.0, "bottom should be min, got {bottom}");

    let mid = click_at(window, cx, 17.0, 109.0);
    assert!((mid - 50.0).abs() <= 1.0, "expected ~50, got {mid}");
}
/// Slider positions its lane and thumb inside two nested inset containers. That
/// only works while `.absolute()` alone stays the containing block: GPUI's
/// `Position` is a single enum, so a trailing `.relative()` puts the container
/// back in flow and the second one stacks 34 px below the first. This guards the
/// platform behaviour the geometry depends on.
mod container_positioning {
    use super::*;
    use gpui::{DefiniteLength, Length, canvas};

    struct Probe {
        first: Rc<Cell<(f32, f32)>>,
        second: Rc<Cell<f32>>,
    }

    impl Render for Probe {
        fn render(&mut self, _w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let first = self.first.clone();
            let second = self.second.clone();

            let rail = div()
                .absolute()
                .left(px(0.0))
                .right(px(18.0))
                .top(px(0.0))
                .h(px(34.0))
                .child(
                    canvas(
                        move |b, _, _| b,
                        move |_, b, _, _| {
                            first.set((f32::from(b.origin.x), f32::from(b.origin.y)));
                        },
                    )
                    .absolute()
                    .left(Length::Definite(DefiniteLength::Fraction(0.5)))
                    .top(px(8.0))
                    .w(px(18.0))
                    .h(px(18.0)),
                );

            let lane_box = div()
                .absolute()
                .left(px(0.0))
                .right(px(18.0))
                .top(px(0.0))
                .h(px(34.0))
                .child(
                    canvas(
                        move |b, _, _| b,
                        move |_, b, _, _| second.set(f32::from(b.origin.y)),
                    )
                    .absolute()
                    .left(px(0.0))
                    .top(px(8.0))
                    .w(px(18.0))
                    .h(px(18.0)),
                );

            div()
                .relative()
                .w(px(400.0))
                .h(px(34.0))
                .child(lane_box)
                .child(rail)
        }
    }

    #[gpui::test]
    fn nested_absolute_containers_overlap_instead_of_stacking(cx: &mut TestAppContext) {
        let first = Rc::new(Cell::new((-1.0, -1.0)));
        let second = Rc::new(Cell::new(-1.0));
        let (f, s) = (first.clone(), second.clone());
        let window = cx.open_window(size(px(400.0), px(120.0)), move |_, _| Probe {
            first: f,
            second: s,
        });
        cx.run_until_parked();
        let _visual = VisualTestContext::from_window(window.into(), cx);

        let (x, y) = first.get();
        assert_eq!(y, 8.0, "rail child must sit at its own top, not below the lane box");
        assert_eq!(second.get(), 8.0, "lane box child must share the same origin");
        // right(18) must shrink the container: 0.5 * (400 - 18) = 191.
        assert_eq!(x, 191.0, "the far inset must apply to the container width");
    }
}

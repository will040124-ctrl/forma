//! Both views use one caller-owned drag flag, like the player's volume controls.
use std::{cell::Cell, rc::Rc};

use forma_components::{Slider, TactileSlider};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, Entity, FocusHandle, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, Window, div, point, prelude::*, px,
};

struct Panel {
    focus: [FocusHandle; 2],
    drag: Rc<Cell<bool>>,
    disabled: bool,
    compact: bool,
    value: f32,
    changes: Vec<usize>,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let slider = |i: usize| {
            Slider::<Self>::new(
                ["level", "duplicate"][i].into(),
                self.value,
                0.,
                100.,
                &self.focus[i],
                self.drag.clone(),
                move |panel, value, _, cx| {
                    panel.changes.push(i);
                    panel.value = value;
                    cx.notify();
                },
            )
            .step(1.)
            .wheel_step(2.)
            .width(200.)
            .disabled(i == 0 && self.disabled)
            .reduced_motion(true)
        };
        let alias: TactileSlider<Self> = if self.compact {
            slider(1).volume_fader()
        } else {
            slider(1).tactile()
        };
        let p = ControlPalette::LIGHT;
        let m = ControlMetrics::DEFAULT;
        div()
            .flex()
            .flex_col()
            .child(slider(0).into_element(p, m, cx))
            .child(alias.into_element(p, m, cx))
    }
}

fn mount(cx: &mut TestAppContext) -> (Entity<Panel>, &mut VisualTestContext) {
    cx.add_window_view(|_, cx| Panel {
        focus: std::array::from_fn(|_| cx.focus_handle()),
        drag: Rc::new(Cell::new(false)),
        value: 50.,
        changes: vec![],
        disabled: false,
        compact: false,
    })
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

#[gpui::test]
fn hidden_unfocused_slider_drags_until_the_left_button_is_lost(cx: &mut TestAppContext) {
    let (panel, win) = mount(cx);
    win.deactivate_window();
    win.update(|w, cx| {
        assert!(!w.is_window_active());
        w.disable_focus(cx);
    });
    let mods = Modifiers::default();
    let left = MouseButton::Left;
    win.simulate_mouse_down(at(40., 17.), left, mods);
    win.simulate_mouse_move(at(130., 17.), left, mods);
    win.simulate_mouse_move(at(180., 51.), left, mods);
    win.update(|_, cx| {
        let p = panel.read(cx);
        assert!(p.drag.get());
        assert!(p.value > 50.);
        assert_eq!(p.changes, [0, 0]);
    });
    // No MouseUp: the next move outside the slider already reports no button.
    win.simulate_mouse_move(at(250., 90.), None, mods);
    win.simulate_mouse_move(at(30., 17.), left, mods);
    win.update(|_, cx| {
        assert!(!panel.read(cx).drag.get());
        assert_eq!(panel.read(cx).changes, [0, 0]);
    });
}

#[gpui::test]
fn deactivation_and_focus_transfer_cancel_the_owning_slider(cx: &mut TestAppContext) {
    let (panel, win) = mount(cx);
    win.update(|w, _| w.activate_window());
    win.run_until_parked();
    let mods = Modifiers::default();
    let left = MouseButton::Left;
    win.simulate_mouse_down(at(40., 51.), left, mods);
    win.update(|w, cx| {
        assert!(w.is_window_active());
        assert!(panel.read(cx).drag.get());
    });
    win.deactivate_window();
    win.update(|w, cx| {
        assert!(!panel.read(cx).drag.get());
        w.activate_window();
    });
    win.run_until_parked();
    win.simulate_mouse_move(at(130., 51.), left, mods);
    win.simulate_mouse_down(at(90., 17.), left, mods);
    win.update(|w, cx| {
        assert!(panel.read(cx).focus[0].is_focused(w));
        panel.read(cx).focus[1].clone().focus(w, cx);
        w.draw(cx).clear(cx);
        assert!(!panel.read(cx).drag.get());
    });
    win.simulate_mouse_move(at(190., 17.), left, mods);
    win.update(|_, cx| assert_eq!(panel.read(cx).changes, [1, 0]));
}

#[gpui::test]
fn disabling_cancels_only_the_owner_and_preserves_unfocused_wheel_input(cx: &mut TestAppContext) {
    let (panel, win) = mount(cx);
    let mods = Modifiers::default();
    let left = MouseButton::Left;
    let wheel = || ScrollEvent {
        position: at(80., 17.),
        delta: ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    };
    let disable = |win: &mut VisualTestContext, disabled| {
        win.update(|w, cx| {
            panel.update(cx, |p, cx| {
                p.disabled = disabled;
                cx.notify();
            });
            w.draw(cx).clear(cx);
        });
    };
    win.update(|w, cx| panel.read(cx).focus[1].clone().focus(w, cx));
    win.simulate_event(wheel());
    win.update(|w, cx| {
        assert!(panel.read(cx).focus[1].is_focused(w));
        assert_eq!(panel.read(cx).value, 52.);
        assert!(!panel.read(cx).drag.get());
    });
    win.simulate_mouse_down(at(90., 17.), left, mods);
    disable(win, true);
    win.update(|_, cx| assert!(!panel.read(cx).drag.get()));
    win.simulate_event(wheel());
    win.simulate_click(at(50., 17.), mods);
    win.simulate_mouse_down(at(130., 51.), left, mods);
    win.simulate_mouse_move(at(160., 51.), left, mods);
    win.update(|_, cx| assert!(panel.read(cx).drag.get()));
    win.simulate_mouse_up(at(300., 90.), left, mods);
    disable(win, false);
    win.simulate_mouse_move(at(180., 17.), left, mods);
    win.update(|_, cx| {
        assert_eq!(panel.read(cx).changes, [0, 0, 1, 1]);
        assert!(!panel.read(cx).drag.get());
    });
}

#[gpui::test]
fn compact_volume_stays_captured_off_axis_and_releases_the_shared_owner(cx: &mut TestAppContext) {
    let (panel, win) = mount(cx);
    win.update(|w, cx| {
        panel.update(cx, |panel, cx| {
            panel.compact = true;
            cx.notify();
        });
        w.draw(cx).clear(cx);
    });
    let mods = Modifiers::default();
    let left = MouseButton::Left;
    win.simulate_mouse_down(at(100., 51.), left, mods);
    win.simulate_mouse_move(at(250., 94.), left, mods);
    win.update(|_, cx| {
        let p = panel.read(cx);
        assert_eq!(p.value, 100.);
        assert_eq!(p.changes, [1, 1]);
    });
    win.simulate_mouse_move(at(2., 17.), left, mods);
    win.simulate_mouse_up(at(2., 17.), left, mods);
    win.simulate_mouse_move(at(160., 17.), None, mods);
    win.update(|_, cx| {
        let p = panel.read(cx);
        assert_eq!(p.value, 0.);
        assert!(!p.drag.get());
        assert_eq!(p.changes, [1, 1, 1]);
    });
    win.simulate_click(at(100., 17.), mods);
    win.update(|_, cx| {
        let p = panel.read(cx);
        assert_eq!(p.value, 50.);
        assert_eq!(p.changes, [1, 1, 1, 0]);
    });
}

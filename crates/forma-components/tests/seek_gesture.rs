//! Exercise the two states of the player with real GPUI input. No audio device.
use forma_components::{MediaScrubber, ScrubInspector};
use forma_theme::ControlPalette;
use gpui::{
    Context, Entity, FocusHandle, Modifiers, MouseButton, TestAppContext, VisualTestContext,
    Window, div, point, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

struct Player {
    focus: FocusHandle,
    other: FocusHandle,
    preview: Rc<Cell<Option<f32>>>,
    inspector: ScrubInspector,
    commits: Vec<f32>,
    position: f32,
    duration: f32,
    fold: f32,
    visible: bool,
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lane = MediaScrubber::new(
            "fader".into(),
            self.duration,
            self.position,
            &self.focus,
            self.preview.clone(),
            |s: &mut Self, t, _, cx| {
                s.position = t;
                s.commits.push(t);
                cx.notify();
            },
        )
        .player_rail(1., 1., self.fold)
        .inspect(self.inspector.clone(), Some(vec![0., 0.5, 1.].into()))
        .into_element(ControlPalette::DARK, cx);
        div().w(px(216.)).when(self.visible, |d| d.child(lane))
    }
}

fn mount(cx: &mut TestAppContext) -> (Entity<Player>, &mut VisualTestContext) {
    cx.add_window_view(|_, cx| Player {
        focus: cx.focus_handle(),
        other: cx.focus_handle(),
        preview: Rc::new(Cell::new(None)),
        inspector: ScrubInspector::default(),
        commits: Vec::new(),
        position: 40.,
        duration: 100.,
        fold: 0.,
        visible: true,
    })
}

#[gpui::test]
fn measured_axis_survives_folding_endpoint_drags_and_precision_return(cx: &mut TestAppContext) {
    let (player, win) = mount(cx);
    let left = MouseButton::Left;
    let mods = Modifiers::default();
    let at = |x| point(px(x), px(16.));
    for fold in [0., 0.4, 1.] {
        win.update(|w, cx| {
            player.update(cx, |p, cx| {
                p.fold = fold;
                p.commits.clear();
                cx.notify();
            });
            w.draw(cx).clear(cx);
        });
        win.simulate_mouse_move(at(108.), None, mods);
        win.update(|_, cx| {
            let p = player.read(cx);
            assert!(p.commits.is_empty() && p.preview.get().is_none());
            assert_eq!(p.inspector.point().unwrap().seconds, 50.);
        });
        win.simulate_mouse_down(at(108.), left, mods);
        win.simulate_mouse_move(point(px(148.), px(-32.)), left, mods);
        win.update(|_, cx| {
            let p = player.read(cx);
            assert_eq!(p.preview.get(), Some(52.));
            assert!(p.inspector.point().unwrap().fine);
            assert!(p.commits.is_empty());
        });
        win.simulate_mouse_move(at(148.), left, mods);
        win.simulate_mouse_up(at(148.), left, mods);
        win.simulate_click(at(4.), mods);
        win.simulate_click(at(212.), mods);
        win.update(|_, cx| {
            let p = player.read(cx);
            assert!(p.preview.get().is_none());
            assert_eq!(p.commits, [52., 0., 100.], "fold {fold}");
        });
    }
}

#[gpui::test]
fn seek_cancels_on_blur_deactivation_escape_lost_release_and_unmount(cx: &mut TestAppContext) {
    let (player, win) = mount(cx);
    let left = MouseButton::Left;
    let mods = Modifiers::default();
    let hit = point(px(108.), px(16.));
    let outside = point(px(260.), px(76.));
    for cancel in 0..5 {
        win.update(|w, _| w.activate_window());
        win.run_until_parked();
        win.simulate_mouse_down(hit, left, mods);
        win.update(|_, cx| assert_eq!(player.read(cx).preview.get(), Some(50.)));
        match cancel {
            0 => win.deactivate_window(),
            1 => win.update(|w, cx| player.read(cx).other.clone().focus(w, cx)),
            2 => win.simulate_keystrokes("escape"),
            3 => win.simulate_mouse_move(outside, None, mods),
            _ => win.update(|w, cx| {
                player.update(cx, |p, cx| {
                    p.visible = false;
                    cx.notify();
                });
                w.draw(cx).clear(cx);
            }),
        }
        win.run_until_parked();
        win.update(|_, cx| {
            let p = player.read(cx);
            assert!(p.preview.get().is_none(), "cancel {cancel}");
            assert!(p.inspector.point().is_none(), "cursor {cancel}");
        });
        win.simulate_mouse_up(outside, left, mods);
        win.update(|_, cx| {
            assert!(
                player.read(cx).commits.is_empty(),
                "seek after cancel {cancel}"
            )
        });
    }
}

#[gpui::test]
fn seek_keyboard_steps_endpoints_and_unknown_duration(cx: &mut TestAppContext) {
    let (player, win) = mount(cx);
    win.update(|w, cx| player.read(cx).focus.clone().focus(w, cx));
    for key in ["left", "right", "home", "end"] {
        win.simulate_keystrokes(key);
    }
    win.update(|_, cx| assert_eq!(player.read(cx).commits, [39., 40., 0., 100.]));
    for duration in [0., -4., f32::NAN, f32::INFINITY] {
        win.update(|w, cx| {
            player.update(cx, |p, cx| {
                p.duration = duration;
                p.position = f32::NAN;
                p.commits.clear();
                cx.notify();
            });
            w.draw(cx).clear(cx);
        });
        win.simulate_click(point(px(108.), px(16.)), Modifiers::default());
        win.simulate_keystrokes("right");
        win.update(|_, cx| {
            let p = player.read(cx);
            assert!(p.commits.is_empty() && p.preview.get().is_none());
        });
    }
}

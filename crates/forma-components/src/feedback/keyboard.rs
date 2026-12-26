//! Observe only the host's activation keys. No key binding, action, synthetic
//! click or propagation changes. GPUI's focused Div activates on key-up.
use super::Input;
use gpui::{Div, FocusHandle, Keystroke, Stateful, Window, prelude::*};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
pub(super) struct Binding {
    focus: FocusHandle,
    // The host installs its listeners before its child paints. Connect the
    // per-render listeners to the input retained by the stable element ID.
    current: Rc<RefCell<Option<Rc<Input>>>>,
}

fn activation(key: &Keystroke) -> bool {
    matches!(key.key.as_str(), "space" | "enter") && !key.modifiers.modified()
}

impl Binding {
    pub(super) fn attach(button: Stateful<Div>, focus: &FocusHandle) -> (Stateful<Div>, Self) {
        let keys = Self {
            focus: focus.clone(),
            current: Rc::default(),
        };
        let down = keys.clone();
        let up = keys.clone();
        let button = button
            .on_key_down(move |event, w, _| {
                let Some(input) = down.current.borrow().clone() else {
                    return;
                };
                if !down.owns_focus(w) || w.default_prevented() || !activation(&event.keystroke) {
                    if input.cancel_key() {
                        w.refresh();
                    }
                } else if !event.is_held && !input.key_down.replace(true) {
                    input.key_tapped.set(true);
                    w.refresh();
                }
            })
            // Release in capture even when the original click switches pages
            // or stops propagation. Any intervening release ends the stroke.
            .capture_key_up(move |event, w, _| {
                let Some(input) = up.current.borrow().clone() else {
                    return;
                };
                let changed = if up.owns_focus(w) && activation(&event.keystroke) {
                    input.key_down.replace(false)
                } else {
                    input.cancel_key()
                };
                if changed {
                    w.refresh();
                }
            });
        (button, keys)
    }

    fn owns_focus(&self, w: &Window) -> bool {
        self.focus.is_focused(w) && w.is_window_active()
    }
}

impl Input {
    fn cancel_key(&self) -> bool {
        self.key_tapped.set(false);
        self.key_down.replace(false)
    }
}

pub(super) fn connect(keys: Option<Binding>, input: &Rc<Input>, w: &Window) {
    if let Some(keys) = keys
        && keys.owns_focus(w)
    {
        *keys.current.borrow_mut() = Some(input.clone());
    } else {
        // Focus loss, window deactivation, or an ID reused for a passive row.
        input.cancel_key();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ControlFeedback, ReliefKind, ReliefMotion};
    use forma_theme::ControlPalette;
    use gpui::{Context, KeyDownEvent, KeyUpEvent, TestAppContext, div, px};
    use std::cell::Cell;

    struct Fixture {
        button: FocusHandle,
        editor: FocusHandle,
        motion: ReliefMotion,
        clicks: Rc<Cell<usize>>,
        reduced: bool,
    }

    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            div()
                .id("host")
                .relative()
                .size_full()
                .track_focus(&self.button)
                .relief_feedback_with_focus(
                    ControlPalette::LIGHT,
                    false,
                    self.reduced,
                    ReliefKind::Inscription,
                    self.motion.clone(),
                    &self.button,
                )
                .on_click(move |_, _, cx| {
                    clicks.set(clicks.get() + 1);
                    cx.stop_propagation();
                })
                .child(div().id("editor").size(px(10.)).track_focus(&self.editor))
        }
    }

    #[gpui::test]
    fn only_the_exact_focused_button_moves_and_gpui_clicks_once_on_release(
        cx: &mut TestAppContext,
    ) {
        let motion = ReliefMotion::default();
        let clicks = Rc::new(Cell::new(0));
        let (host, win) = cx.add_window_view(|_, cx| Fixture {
            button: cx.focus_handle(),
            editor: cx.focus_handle(),
            motion: motion.clone(),
            clicks: clicks.clone(),
            reduced: true,
        });
        win.update(|w, _| w.activate_window());
        win.run_until_parked();
        let focus = |win: &mut gpui::VisualTestContext, child: bool| {
            win.update(|w, cx| {
                let host = host.read(cx);
                let target = if child { &host.editor } else { &host.button };
                w.focus(&target.clone(), cx);
                w.draw(cx).clear(cx);
            });
        };
        let down = |key: &'static str, is_held| KeyDownEvent {
            keystroke: Keystroke::parse(key).unwrap(),
            is_held,
            prefer_character_input: false,
        };
        let up = |key: &'static str| KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        };
        focus(win, false);
        for (i, key) in ["space", "enter"].into_iter().enumerate() {
            win.simulate_event(down(key, false));
            assert_eq!(motion.pose().press, 1.);
            win.simulate_event(down(key, true));
            assert_eq!(clicks.get(), i);
            win.simulate_event(up(key));
            assert_eq!(clicks.get(), i + 1);
            assert_eq!(motion.pose().press, 0.);
        }
        win.simulate_event(down("ctrl-enter", false));
        assert_eq!(motion.pose().press, 0.);
        win.simulate_event(up("ctrl-enter"));
        win.simulate_event(down("space", false));
        win.simulate_event(down("escape", false));
        assert_eq!(motion.pose().press, 0.);
        win.simulate_event(up("space"));
        win.simulate_event(down("enter", false));
        focus(win, true);
        assert_eq!(motion.pose().press, 0.);
        win.simulate_event(up("enter"));
        win.simulate_event(down("space", false));
        assert_eq!(motion.pose().press, 0.);
        win.simulate_event(up("space"));
        assert_eq!(clicks.get(), 2);
        focus(win, false);
        win.update(|_, cx| {
            host.update(cx, |s, cx| {
                s.reduced = false;
                cx.notify();
            })
        });
        win.simulate_event(down("space", false));
        assert!(!motion.pose().reduced);
        assert_eq!(motion.pose().hover, 0.);
        win.simulate_event(up("space"));
        assert_eq!(clicks.get(), 3);
    }
}

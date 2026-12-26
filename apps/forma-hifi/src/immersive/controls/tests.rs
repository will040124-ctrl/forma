use super::*;
use gpui::{Entity, KeyUpEvent, Keystroke, Render, TestAppContext, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

#[test]
fn each_tab_has_one_shallow_seat_even_with_header_tools_beside_it() {
    for width in [208., 278., 342., 370., 404., 436.] {
        let row = Bounds::new(point(px(21.25), px(40.)), size(px(width), px(36.)));
        assert_eq!(seat(row, 0, 0), None);
        assert_eq!(seat(row, 5, 5), None);
        let pitch = (width - 2.) / 5.;
        for index in 0..5 {
            let slot = seat(row, 5, index).unwrap();
            let left = row.left() + px(1. + pitch * index as f32);
            assert!(slot.left() > left && slot.right() < left + px(pitch));
            assert!(slot.top() > row.top() && slot.bottom() < row.bottom());
            assert!((slot.center().x - left - px(pitch * 0.5)).abs() < px(0.01));
        }
    }
}

type Buttons = Rc<RefCell<Vec<Bounds<Pixels>>>>;

struct Host {
    player: Entity<AppState>,
    checks: Buttons,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let checks = self.checks.clone();
        self.player.update(cx, |s, cx| {
            let (_, second) = s.center_shortcuts(238., cx);
            let row = div().w_full().on_children_prepainted(move |slots, _, _| {
                checks.replace(slots);
            });
            let options = s.lyric_switches(row, cx);
            div()
                .w(px(238.))
                .flex()
                .flex_col()
                .child(second)
                .child(options)
        })
    }
}

#[gpui::test]
fn lyric_checks_cancel_independently_and_respect_writing_modes(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let player = cx.new(|cx| AppState::new(cx, root.path().into()));
    player.update(cx, |s, _| {
        s.reduced = true;
        s.lyric_style = LyricStyle::Scroll;
        s.show_translation = false;
        s.show_romanization = false;
        s.word_reveal = true;
    });
    let checks = Buttons::default();
    let (_, win) = cx.add_window_view(|_, _| Host {
        player: player.clone(),
        checks: checks.clone(),
    });
    win.run_until_parked();
    let values = |win: &mut VisualTestContext| {
        win.update(|_, cx| {
            let s = player.read(cx);
            (s.show_translation, s.show_romanization, s.word_reveal)
        })
    };
    assert_eq!(checks.borrow().len(), 3);
    assert!(
        checks
            .borrow()
            .iter()
            .all(|b| b.left() >= px(0.) && b.right() <= px(238.5))
    );
    let first = checks.borrow()[0].center();
    let away = point(px(290.), first.y);
    let left = MouseButton::Left;
    win.simulate_mouse_down(first, left, Default::default());
    win.simulate_mouse_move(away, left, Default::default());
    win.simulate_mouse_up(away, left, Default::default());
    assert_eq!(values(win), (false, false, true));
    win.simulate_click(first, Default::default());
    assert_eq!(values(win), (true, false, true));
    win.update(|w, cx| w.focus_next(cx));
    win.simulate_keystrokes("space");
    win.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("space").unwrap(),
    });
    assert_eq!(values(win), (true, true, true));
    for (style, count) in [
        (LyricStyle::Nebbia, 2),
        (LyricStyle::Doom, 2),
        (LyricStyle::Scroll, 3),
    ] {
        win.update(|w, cx| {
            player.update(cx, |s, _| s.lyric_style = style);
            w.refresh();
        });
        win.run_until_parked();
        assert_eq!(checks.borrow().len(), count);
        assert_eq!(values(win), (true, true, true));
    }
}

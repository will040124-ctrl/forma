//! The C placeholders must mount, and an empty state's next step must be
//! reachable by mouse — a reason without a way out is not an empty state.

use std::{cell::Cell, rc::Rc};

use forma_components::{
    Button, ButtonVariant, EmptyState, ProgressBar, Skeleton, Toast, ToastState,
};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Bounds, Context, ElementId, FocusHandle, Modifiers, MouseButton, Pixels, Render,
    TestAppContext, VisualTestContext, Window, canvas, div, point, prelude::*, px, size,
};

struct Host {
    focus: FocusHandle,
    action: Rc<Cell<Bounds<Pixels>>>,
    fired: Rc<Cell<u32>>,
    toast: ToastState,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut toast = ToastState::new();
        toast.show("正在打开歌单…");
        Self {
            focus: cx.focus_handle(),
            action: Rc::default(),
            fired: Rc::new(Cell::new(0)),
            toast,
        }
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;

        if self.toast.tick(1.0 / 60.0) {
            window.request_animation_frame();
        }

        let fired = self.fired.clone();
        let action = self.action.clone();
        let empty = EmptyState::new(
            ElementId::Name("c:empty".into()),
            "曲库为空",
            "还没有添加本地文件夹，先选一个包含音频的目录。",
        )
        .action(
            Button::new(ElementId::Name("c:empty:action".into()), "添加文件夹")
                .variant(ButtonVariant::Primary)
                .focus(&self.focus)
                .on_click(move |_, _, _| fired.set(fired.get() + 1))
                .into_element(palette, metrics)
                .child(
                    canvas(move |bounds, _, _| action.set(bounds), |_, _, _, _| ())
                        .absolute()
                        .inset_0(),
                ),
        )
        .into_element(palette, metrics);

        let bars = div()
            .w(px(300.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                ProgressBar::new(ElementId::Name("c:bar:determinate".into()), 0.42)
                    .buffer(0.71)
                    .label("播放进度")
                    .into_element(palette, metrics),
            )
            .child(
                ProgressBar::new(ElementId::Name("c:bar:unknown".into()), 0.0)
                    .indeterminate(true)
                    .height(6.0)
                    .into_element(palette, metrics),
            );

        let skeleton = div()
            .w(px(300.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(Skeleton::block(64.0, 64.0).into_element(palette))
            .child(Skeleton::lines(3, 6.0, palette));

        div()
            .size_full()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(bars)
            .child(skeleton)
            .child(empty)
            .child(
                Toast::new(ElementId::Name("c:toast".into()), self.toast.message())
                    .progress(self.toast.progress())
                    .into_element(palette, metrics),
            )
    }
}

#[gpui::test]
fn placeholders_mount_and_the_empty_state_action_is_clickable(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(420.0), px(520.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();

    // The skeleton, reason text and line height all affect the button's
    // position. This probe measures inside its border, including in release.
    let (bounds, fired) = window
        .update(cx, |host, _, _| (host.action.get(), host.fired.clone()))
        .unwrap();
    assert!(bounds.size.height >= px(28.) && bounds.size.width >= px(64.));
    let inside = bounds.center();
    let outside = point(inside.x, bounds.bottom() + px(6.));
    let modifiers = Modifiers::default();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(outside, modifiers);
    visual.simulate_mouse_down(inside, MouseButton::Left, modifiers);
    visual.simulate_mouse_move(outside, MouseButton::Left, modifiers);
    visual.simulate_mouse_up(outside, MouseButton::Left, modifiers);
    assert_eq!(fired.get(), 0, "a release outside must cancel the press");
    visual.simulate_click(inside, modifiers);
    assert_eq!(fired.get(), 1, "one click must trigger exactly one action");
}

#[gpui::test]
fn toast_state_drives_visibility_without_a_loop(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(420.0), px(520.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();
    let visible = window
        .update(cx, |host, _, _| host.toast.is_visible())
        .unwrap();
    assert!(
        visible,
        "a shown toast must be visible after the first frames"
    );
}

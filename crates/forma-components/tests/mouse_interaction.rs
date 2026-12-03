use std::{cell::Cell, rc::Rc};

use forma_components::{MediaScrubber, MorphStage};
use forma_layout::{MorphLayout, MorphRect};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, Modifiers, MouseButton, Render, TestAppContext, VisualTestContext, Window,
    div, point, prelude::*, px, size,
};

struct ClickHost {
    focus: FocusHandle,
    selected: Option<u64>,
}

struct ScrubHost {
    focus: FocusHandle,
    preview: Rc<Cell<Option<f32>>>,
    commits: Vec<f32>,
}

impl Render for ScrubHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(div().w(px(160.0)).child(MediaScrubber::new(
            "test:media".into(), 100.0, 10.0, &self.focus, self.preview.clone(),
            |host: &mut Self, value, _, _| host.commits.push(value),
        ).into_element(ControlPalette::DARK, cx)))
    }
}

#[gpui::test]
fn media_drag_commits_once_when_released_outside_the_track(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(320.0), px(160.0)), |_, cx| ScrubHost {
        focus: cx.focus_handle(),
        preview: Rc::new(Cell::new(None)),
        commits: Vec::new(),
    });
    cx.run_until_parked();

    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let mods = Modifiers::default();
    let down = point(px(60.0), px(12.0));
    let outside = point(px(260.0), px(90.0));
    visual.simulate_mouse_down(down, MouseButton::Left, mods);
    visual.simulate_mouse_move(outside, MouseButton::Left, mods);
    window.update(cx, |host, _, _| {
        assert_eq!(host.preview.get(), Some(100.0));
        assert!(host.commits.is_empty());
    }).unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_mouse_up(outside, MouseButton::Left, mods);
    visual.simulate_mouse_move(down, None, mods);
    window.update(cx, |host, _, _| {
        assert_eq!(host.preview.get(), None);
        assert_eq!(host.commits, [100.0]);
    }).unwrap();
}

impl ClickHost {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            selected: None,
        }
    }
}

impl Render for ClickHost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut layout = MorphLayout::new();
        layout.add(1, MorphRect::new(20.0, 10.0, 100.0, 70.0), 6.0);
        layout.add(2, MorphRect::new(150.0, 20.0, 100.0, 70.0), 6.0);
        div().size_full().child(
            MorphStage::<Self>::new(
                ElementId::Name("click:morph".into()),
                layout,
                None,
                &self.focus,
            )
            .size(300.0, 110.0)
            .label(1, "一")
            .label(2, "二")
            .on_select(|this, id, _, cx| {
                this.selected = Some(id);
                cx.notify();
            })
            .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx),
        )
    }
}

#[gpui::test]
fn clicking_shared_element_updates_selection(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(320.0), px(160.0)), |_, cx| ClickHost::new(cx));
    cx.run_until_parked();

    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(point(px(70.0), px(45.0)), Modifiers::default());

    let selected = window
        .update(cx, |host, _, _| host.selected)
        .unwrap();
    assert_eq!(selected, Some(1));

    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_click(point(px(200.0), px(55.0)), Modifiers::default());
    let selected = window
        .update(cx, |host, _, _| host.selected)
        .unwrap();
    assert_eq!(selected, Some(2));
}

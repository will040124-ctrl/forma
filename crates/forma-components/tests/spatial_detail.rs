use std::cell::{Cell, RefCell};
use std::rc::Rc;

use forma_components::{SpatialItem, SpatialViewport};
use forma_layout::MorphRect;
use forma_spatial::{SemanticLevel, SpatialCanvas};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, ElementId, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px, size};

struct Host {
    focus: FocusHandle,
    seen: Rc<Cell<usize>>,
    levels: Rc<RefCell<Vec<SemanticLevel>>>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let seen = self.seen.clone();
        let levels = self.levels.clone();
        let items = vec![
            SpatialItem::new(1, MorphRect::new(40.0, 40.0, 120.0, 80.0)).label("甲"),
            SpatialItem::new(2, MorphRect::new(220.0, 80.0, 120.0, 80.0)).label("乙"),
        ];
        let viewport = SpatialViewport::<Self>::new(
            ElementId::Name("detail:spatial".into()),
            SpatialCanvas::new([360.0, 200.0], 0.9, [180.0, 100.0], 0.3, 4.0),
            items,
            &self.focus,
            |_, _, _, _| {},
        )
        .size(360.0, 200.0)
        .level(SemanticLevel::Collection)
        .detail(move |id, level| {
            seen.set(seen.get() + 1);
            levels.borrow_mut().push(level);
            div()
                .text_size(px(11.0))
                .child(format!("集合 {id}"))
                .into_any_element()
        })
        .into_element(ControlPalette::DARK, ControlMetrics::DEFAULT, cx);

        div()
            .size_full()
            .p(px(8.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(viewport)
    }
}

#[gpui::test]
fn detail_callback_receives_semantic_level(cx: &mut TestAppContext) {
    let seen = Rc::new(Cell::new(0));
    let levels = Rc::new(RefCell::new(Vec::new()));
    let _window = cx.open_window(size(px(400.0), px(260.0)), |_, cx| Host {
        focus: cx.focus_handle(),
        seen: seen.clone(),
        levels: levels.clone(),
    });
    cx.run_until_parked();

    assert!(seen.get() > 0);
    assert!(levels
        .borrow()
        .iter()
        .all(|level| *level == SemanticLevel::Collection));
}
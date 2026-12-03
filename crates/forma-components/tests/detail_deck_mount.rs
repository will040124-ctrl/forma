use forma_components::{DetailDeck, DetailItem};
use forma_layout::MorphRect;
use forma_theme::{ControlPalette};
use gpui::{Context, ElementId, Entity, Render, TestAppContext, Window, div, prelude::*, px, size};

struct Host {
    deck: Entity<DetailDeck>,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(8.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(self.deck.clone())
    }
}

#[gpui::test]
fn detail_deck_mounts_and_opens(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(800.0), px(400.0)), |_, cx| {
        let deck = cx.new(|cx| {
            DetailDeck::new(
                cx,
                ElementId::Name("mount:detail".into()),
                vec![
                    DetailItem::new(1, "一", MorphRect::new(40.0, 40.0, 180.0, 120.0)),
                    DetailItem::new(2, "二", MorphRect::new(280.0, 40.0, 180.0, 120.0)),
                ],
                ControlPalette::DARK,
                |id| div().child(format!("详情 {id}")).into_any_element(),
            )
            .size(760.0, 360.0)
        });
        Host { deck }
    });
    cx.run_until_parked();

    let deck = window.update(cx, |host, _, _| host.deck.clone()).unwrap();
    deck.update(cx, |deck, cx| deck.open(2, cx));
    cx.run_until_parked();
    assert_eq!(deck.update(cx, |deck, _| deck.opened()), Some(2));
}
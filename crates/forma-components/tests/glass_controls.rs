use std::{cell::Cell, rc::Rc};

use forma_components::{
    Chip, ChipGroup, ChipSelection, FeatureTile, GlassSheet, IconKind, IconSource, SectionCard,
    StepperPreviewRow,
};
use forma_material::GlassTier;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{Context, InputEvent, KeyUpEvent, Keystroke, Render, TestAppContext, Window, prelude::*, px, size};

struct Host {
    selected: Rc<Cell<usize>>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::LIGHT;
        let metrics = ControlMetrics::DEFAULT;
        let selected = self.selected.clone();
        let tile = FeatureTile::new("tile".into(), "循环", IconSource::Builtin(IconKind::Play))
            .active(false)
            .on_click(move |_, _, _| selected.set(1))
            .into_element(palette, metrics);
        let selected = self.selected.clone();
        let chips = ChipGroup::new(
            "chips".into(),
            "歌词",
            vec![Chip::new("译文", false, move |_, _, _| selected.set(2))],
        )
        .selection(ChipSelection::Single)
        .into_element(palette, metrics);
        let row = StepperPreviewRow::new("lyric".into(), "歌词", "逐字")
            .sub_chips(chips)
            .into_element(palette, metrics);
        let section = SectionCard::new("settings".into(), "播放设置")
            .row(tile)
            .row(row)
            .into_element(palette, metrics);
        GlassSheet::new("sheet".into(), GlassTier::Sheet)
            .reduced_motion(true)
            .into_element(section, palette)
    }
}

#[gpui::test]
fn glass_controls_are_keyboard_reachable(cx: &mut TestAppContext) {
    let selected = Rc::new(Cell::new(0));
    let window = cx.open_window(size(px(360.0), px(420.0)), |_, _| Host {
        selected: selected.clone(),
    });
    cx.run_until_parked();
    for target in [1, 2] {
        window
            .update(cx, |_, window, cx| window.focus_next(cx))
            .unwrap();
        cx.run_until_parked();
        cx.simulate_keystrokes(window.into(), "enter");
        window
            .update(cx, |_, window, cx| {
                let keystroke = Keystroke {
                    key: "enter".into(),
                    key_char: None,
                    modifiers: Default::default(),
                };
                window.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
            })
            .unwrap();
        assert_eq!(selected.get(), target);
    }
}

use std::cell::Cell;
use std::rc::Rc;

use forma_components::{
    Button, ButtonVariant, Checkbox, Dialog, FloatingWindow, ListControl, ListItem, Menu,
    MenuEntry, Popover, RadioGroup, ScrollArea, SearchInput, Select, Slider, Table, TableColumn,
    Tabs, TextInput, Toggle, Tooltip, Tree, TreeRow,
};
use forma_interaction::ScrollModel;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, Entity, FocusHandle, Render, TestAppContext, Window, div, prelude::*, px,
    size,
};

struct Host {
    focus: FocusHandle,
    input: Entity<TextInput>,
    search: Entity<SearchInput>,
    drag: Rc<Cell<bool>>,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let palette = ControlPalette::DARK;
        let input = cx.new(|cx| {
            TextInput::new(ElementId::Name("l2:input".into()), "输入", palette, cx)
        });
        let search = cx.new(|cx| {
            SearchInput::new(ElementId::Name("l2:search".into()), "搜索", palette, cx)
        });
        Self {
            focus,
            input,
            search,
            drag: Rc::new(Cell::new(false)),
        }
    }
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;
        let f = self.focus.clone();
        let list = ListControl::<Self>::new(
            ElementId::Name("l2:list".into()),
            vec![ListItem::new("一").secondary("第一"), ListItem::new("二")],
            ScrollModel::new(120.0, 200.0),
            &self.focus,
            |_, _, _, _| {},
            |_, _, _, _| {},
            |_, _, _, _| {},
            |_, _, _, _| {},
        )
        .size(220.0, 100.0)
        .into_element(palette, metrics, cx);

        let tabs = Tabs::<Self>::new(
            ElementId::Name("l2:tabs".into()),
            vec!["一".into(), "二".into()],
            0,
            &self.focus,
            |_, _, _, _| {},
        )
        .into_element(palette, metrics, cx);

        let menu = Menu::<Self>::new(
            ElementId::Name("l2:menu".into()),
            vec![MenuEntry::item("命令"), MenuEntry::separator()],
            Some(0),
            &self.focus,
        )
        .into_element(palette, metrics, cx);

        let select = Select::<Self>::new(
            ElementId::Name("l2:select".into()),
            vec!["一".into(), "二".into()],
            Some(0),
            false,
            &self.focus,
        )
        .into_element(palette, metrics, cx);

        let table = Table::<Self>::new(
            ElementId::Name("l2:table".into()),
            vec![TableColumn::new("列", 100.0)],
            vec![vec!["值".into()]],
            Some(0),
            &self.focus,
        )
        .into_element(palette, metrics, cx);

        let tree = Tree::<Self>::new(
            ElementId::Name("l2:tree".into()),
            vec![TreeRow::new("根", 0).expanded(true), TreeRow::new("叶", 1).leaf(true)],
            Some(0),
            &self.focus,
        )
        .into_element(palette, metrics, cx);

        let popover = Popover::new(ElementId::Name("l2:popover".into()))
            .title("浮层")
            .body("内容")
            .into_element(palette, metrics);

        let tooltip = Tooltip::new("提示").into_element(
            div().px(px(6.0)).child("触发器"),
            palette,
            metrics,
        );

        let dialog = Dialog::<Self>::new(
            ElementId::Name("l2:dialog".into()),
            "对话框",
            &self.focus,
        )
        .body("内容")
        .into_element(palette, metrics, cx);

        let floating = FloatingWindow::<Self>::new(
            ElementId::Name("l2:window".into()),
            "窗口",
            420.0,
            10.0,
            220.0,
            100.0,
            &self.focus,
            Rc::new(Cell::new(None)),
        )
        .child("内容")
        .into_element(palette, metrics, cx);

        let scroll = ScrollArea::<Self>::new(
            ElementId::Name("l2:scroll".into()),
            ScrollModel::new(100.0, 300.0),
            &self.focus,
            |_, _, _, _| {},
        )
        .size(220.0, 100.0)
        .content_height(300.0)
        .child(div().h(px(300.0)).child("内容"))
        .into_element(palette, metrics, cx);

        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .size_full()
            .p(px(4.0))
            .bg(gpui::rgb(0x0b0d10))
            .child(
                Button::new(ElementId::Name("l2:button".into()), "按钮")
                    .variant(ButtonVariant::Primary)
                    .focus(&f)
                    .into_element(palette, metrics),
            )
            .child(
                Toggle::<Self>::new(ElementId::Name("l2:toggle".into()), true, &self.focus)
                    .on_toggle(|_, _, _, _| {})
                    .into_element(palette, metrics, cx),
            )
            .child(
                Checkbox::<Self>::new(ElementId::Name("l2:check".into()), "复选", true, &self.focus)
                    .on_toggle(|_, _, _, _| {})
                    .into_element(palette, metrics, cx),
            )
            .child(
                RadioGroup::<Self>::new(
                    ElementId::Name("l2:radio".into()),
                    vec!["一".into(), "二".into()],
                    0,
                    &self.focus,
                )
                .on_select(|_, _, _, _| {})
                .into_element(palette, metrics, cx),
            )
            .child(
                Slider::<Self>::new(
                    ElementId::Name("l2:slider".into()),
                    0.5,
                    0.0,
                    1.0,
                    &self.focus,
                    self.drag.clone(),
                    |_, _, _, _| {},
                )
                .into_element(palette, metrics, cx),
            )
            .child(self.input.clone())
            .child(self.search.clone())
            .child(select)
            .child(menu)
            .child(tabs)
            .child(table)
            .child(tree)
            .child(scroll)
            .child(list)
            .child(tooltip)
            .child(popover)
            .child(floating)
            .child(dialog)
    }
}

#[gpui::test]
fn all_l2_components_mount(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(700.0), px(1000.0)), |_, cx| Host::new(cx));
    cx.run_until_parked();
    let bounds = window
        .update(cx, |_, window, _| window.bounds())
        .unwrap();
    assert!(f32::from(bounds.size.width) > 0.0);
}
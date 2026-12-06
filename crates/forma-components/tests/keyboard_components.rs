use forma_components::{
    Dialog, ListControl, ListItem, Menu, MenuEntry, RadioGroup, Select, Slider, Table, TableColumn,
    Tabs, TabsVariant, Tree, TreeRow,
};
use forma_interaction::ScrollModel;
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    Context, ElementId, FocusHandle, KeyDownEvent, Render, TestAppContext, Window, div, prelude::*,
    px, size,
};
use std::{cell::Cell, rc::Rc};

struct Host {
    select_open: bool,
    select_selected: Option<usize>,
    focus_select: FocusHandle,

    menu_active: Option<usize>,
    menu_activated: Option<usize>,
    focus_menu: FocusHandle,

    dialog_open: bool,
    focus_dialog: FocusHandle,

    list_selected: Option<usize>,
    list_key: Option<String>,
    focus_list: FocusHandle,

    table_selected: Option<usize>,
    focus_table: FocusHandle,

    tree_selected: Option<usize>,
    tree_expanded: bool,
    focus_tree: FocusHandle,

    tab: usize,
    focus_tabs: FocusHandle,

    slider_value: f32,
    slider_drag: Rc<Cell<bool>>,
    focus_slider: FocusHandle,

    radio: usize,
    focus_radio: FocusHandle,
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = ControlPalette::DARK;
        let metrics = ControlMetrics::DEFAULT;

        let select = Select::<Self>::new(
            ElementId::Name("kb2:select".into()),
            vec!["一".into(), "二".into(), "三".into()],
            self.select_selected,
            self.select_open,
            &self.focus_select,
        )
        .on_toggle(|this, _, cx| {
            this.select_open = !this.select_open;
            cx.notify();
        })
        .on_select(|this, index, _, cx| {
            this.select_selected = Some(index);
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let menu = Menu::<Self>::new(
            ElementId::Name("kb2:menu".into()),
            vec![
                MenuEntry::item("第一项"),
                MenuEntry::item("第二项"),
                MenuEntry::separator(),
            ],
            self.menu_active,
            &self.focus_menu,
        )
        .on_active(|this, index, _, cx| {
            this.menu_active = Some(index);
            cx.notify();
        })
        .on_activate(|this, index, _, cx| {
            this.menu_activated = Some(index);
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let dialog = Dialog::<Self>::new(
            ElementId::Name("kb2:dialog".into()),
            "对话框",
            &self.focus_dialog,
        )
        .body("Escape 关闭")
        .on_close(|this, _, cx| {
            this.dialog_open = false;
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let list = ListControl::<Self>::new(
            ElementId::Name("kb2:list".into()),
            vec![ListItem::new("甲"), ListItem::new("乙"), ListItem::new("丙")],
            ScrollModel::new(240.0, 240.0),
            &self.focus_list,
            |_, _, _, _| {},
            |this, index, _, cx| {
                this.list_selected = Some(index);
                cx.notify();
            },
            |this, event: &KeyDownEvent, _, cx| {
                this.list_key = Some(event.keystroke.key.to_string());
                cx.notify();
            },
            |_, _, _, _| {},
        )
        .size(240.0, 200.0)
        .selected(self.list_selected)
        .into_element(palette, metrics, cx);

        let table = Table::<Self>::new(
            ElementId::Name("kb2:table".into()),
            vec![TableColumn::new("名称", 120.0), TableColumn::new("值", 80.0)],
            vec![
                vec!["甲".into(), "1".into()],
                vec!["乙".into(), "2".into()],
                vec!["丙".into(), "3".into()],
            ],
            self.table_selected,
            &self.focus_table,
        )
        .on_select(|this, index, _, cx| {
            this.table_selected = Some(index);
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let tabs = Tabs::<Self>::new(
            ElementId::Name("kb2:tabs".into()),
            vec!["一".into(), "二".into(), "三".into()],
            self.tab,
            &self.focus_tabs,
            |this, index, _, cx| {
                this.tab = index;
                cx.notify();
            },
        )
        .variant(TabsVariant::Segmented)
        .into_element(palette, metrics, cx);

        let slider = Slider::<Self>::new(
            ElementId::Name("kb2:slider".into()),
            self.slider_value,
            0.0,
            100.0,
            &self.focus_slider,
            self.slider_drag.clone(),
            |this, value, _, cx| {
                this.slider_value = value;
                cx.notify();
            },
        )
        .step(1.0)
        .width(240.0)
        .into_element(palette, metrics, cx);

        let radio = RadioGroup::<Self>::new(
            ElementId::Name("kb2:radio".into()),
            vec!["甲".into(), "乙".into(), "丙".into()],
            self.radio,
            &self.focus_radio,
        )
        .on_select(|this, index, _, cx| {
            this.radio = index;
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        let tree = Tree::<Self>::new(
            ElementId::Name("kb2:tree".into()),
            vec![
                TreeRow::new("根", 0).expanded(self.tree_expanded),
                TreeRow::new("叶", 1).leaf(true),
            ],
            self.tree_selected,
            &self.focus_tree,
        )
        .on_select(|this, index, _, cx| {
            this.tree_selected = Some(index);
            cx.notify();
        })
        .on_toggle(|this, _, _, cx| {
            this.tree_expanded = !this.tree_expanded;
            cx.notify();
        })
        .into_element(palette, metrics, cx);

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(8.0))
            .size_full()
            .bg(gpui::rgb(0x0b0d10))
            .child(select)
            .child(menu)
            .child(list)
            .child(table)
            .child(tree)
            .child(tabs)
            .child(slider)
            .child(radio)
            .when(self.dialog_open, |root| root.child(dialog))
    }
}

#[gpui::test]
fn remaining_components_react_to_keyboard(cx: &mut TestAppContext) {
    let window = cx.open_window(size(px(640.0), px(760.0)), |_, cx| Host {
        select_open: true,
        select_selected: Some(1),
        focus_select: cx.focus_handle(),
        menu_active: Some(0),
        menu_activated: None,
        focus_menu: cx.focus_handle(),
        dialog_open: true,
        focus_dialog: cx.focus_handle(),
        list_selected: None,
        list_key: None,
        focus_list: cx.focus_handle(),
        table_selected: Some(0),
        focus_table: cx.focus_handle(),
        tree_selected: Some(0),
        tree_expanded: false,
        focus_tree: cx.focus_handle(),
        tab: 0,
        focus_tabs: cx.focus_handle(),
        slider_value: 40.0,
        slider_drag: Rc::new(Cell::new(false)),
        focus_slider: cx.focus_handle(),
        radio: 0,
        focus_radio: cx.focus_handle(),
    });
    cx.run_until_parked();

    window
        .update(cx, |host, window, cx| host.focus_select.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "down");
    assert_eq!(
        window.update(cx, |host, _, _| host.select_selected).unwrap(),
        Some(2)
    );
    cx.simulate_keystrokes(window.into(), "space");
    assert!(!window.update(cx, |host, _, _| host.select_open).unwrap());

    window
        .update(cx, |host, window, cx| host.focus_menu.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "down");
    assert_eq!(
        window.update(cx, |host, _, _| host.menu_active).unwrap(),
        Some(1)
    );
    cx.simulate_keystrokes(window.into(), "enter");
    assert_eq!(
        window.update(cx, |host, _, _| host.menu_activated).unwrap(),
        Some(1)
    );

    window
        .update(cx, |host, window, cx| host.focus_dialog.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "escape");
    assert!(!window.update(cx, |host, _, _| host.dialog_open).unwrap());

    window
        .update(cx, |host, window, cx| host.focus_list.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "down");
    assert_eq!(
        window.update(cx, |host, _, _| host.list_key.clone()).unwrap(),
        Some("down".to_string())
    );

    window
        .update(cx, |host, window, cx| host.focus_table.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "down");
    assert_eq!(
        window.update(cx, |host, _, _| host.table_selected).unwrap(),
        Some(1)
    );

    window
        .update(cx, |host, window, cx| host.focus_tree.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    assert!(window.update(cx, |host, _, _| host.tree_expanded).unwrap());
    cx.simulate_keystrokes(window.into(), "down");
    assert_eq!(
        window.update(cx, |host, _, _| host.tree_selected).unwrap(),
        Some(1)
    );

    window
        .update(cx, |host, window, cx| host.focus_tabs.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    assert_eq!(window.update(cx, |host, _, _| host.tab).unwrap(), 1);

    window
        .update(cx, |host, window, cx| host.focus_slider.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "right");
    assert_eq!(
        window.update(cx, |host, _, _| host.slider_value).unwrap(),
        41.0
    );

    window
        .update(cx, |host, window, cx| host.focus_radio.focus(window, cx))
        .unwrap();
    cx.simulate_keystrokes(window.into(), "down");
    assert_eq!(window.update(cx, |host, _, _| host.radio).unwrap(), 1);
}

//! Data page: ListControl / Table / Tree. Scroll offset, selection and expansion
//! all live here in the caller, exactly as `docs/library-usage.md` §3 requires.

use forma_ui::{
    ControlMetrics, ListControl, ListItem, MotionClock, ScrollModel, Table,
    TableColumn, Tree, TreeRow, VirtualList,
};
use gpui::{AnyElement, Context, ElementId, Window, prelude::*};

use crate::{Showcase, ui};

const LIST_W: f32 = 340.0;
const LIST_H: f32 = 320.0;
const ROW_H: f32 = 44.0;
const ROW_GAP: f32 = 4.0;
const ROWS: usize = 200;

const TABLE_COLUMNS: [(&str, f32); 3] = [("组件", 150.0), ("层", 70.0), ("键盘", 190.0)];
const TABLE_ROWS: [[&str; 3]; 8] = [
    ["Button", "L2", "Space / Enter"],
    ["Toggle", "L2", "Space / Enter"],
    ["RadioGroup", "L2", "方向键 / Home / End"],
    ["Slider", "L2", "方向键 / Home / End"],
    ["Select", "L2", "Space / Esc / 方向键"],
    ["Table", "L2", "方向键 / Home / End"],
    ["Tree", "L2", "左右展开 / 上下移动"],
    ["SpatialViewport", "L3", "点击 / 方向键 / Enter"],
];

/// `(label, depth, leaf)`. Depth-1 rows belong to the nearest preceding branch.
const NODES: [(&str, usize, bool); 10] = [
    ("crates", 0, false),
    ("forma-core", 1, true),
    ("forma-components", 1, true),
    ("forma-ui", 1, true),
    ("apps", 0, false),
    ("forma-showcase", 1, true),
    ("forma-studio", 1, true),
    ("docs", 0, false),
    ("library-usage.md", 1, true),
    ("design-usage.md", 1, true),
];

pub struct DataState {
    pub scroll: ScrollModel,
    pub clock: MotionClock,
    pub list_selected: Option<usize>,
    pub table_selected: Option<usize>,
    pub tree_selected: Option<usize>,
    pub expanded: [bool; 3],
}

impl DataState {
    pub fn new(_cx: &mut Context<Showcase>) -> Self {
        Self {
            scroll: ScrollModel::new(LIST_H, ROWS as f32 * (ROW_H + ROW_GAP)),
            clock: MotionClock::new(),
            list_selected: Some(0),
            table_selected: Some(0),
            tree_selected: Some(0),
            expanded: [true, false, false],
        }
    }

    /// Visible tree rows plus the source node id behind each row.
    fn visible_nodes(&self) -> Vec<(usize, TreeRow)> {
        let mut rows = Vec::new();
        let mut branch = 0usize;
        let mut open = true;
        for (id, (label, depth, leaf)) in NODES.iter().enumerate() {
            if *depth == 0 {
                open = self.expanded[branch];
                rows.push((id, TreeRow::new(*label, 0).expanded(open)));
                branch += 1;
            } else if open {
                rows.push((id, TreeRow::new(*label, *depth).leaf(*leaf)));
            }
        }
        rows
    }

    fn reveal(&mut self, index: usize) {
        let list = VirtualList::new(ROWS, ROW_H, ROW_GAP);
        self.scroll.scroll_to(list.scroll_to_item(index, LIST_H));
    }
}

impl Showcase {
    pub fn render_data(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.data
            .clock
            .tick(&mut self.data.scroll, window, |scroll, dt| scroll.step(dt));

        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let scroll = self.data.scroll;
        let list_selected = self.data.list_selected;
        let table_selected = self.data.table_selected;
        let tree_selected = self.data.tree_selected;
        let visible = self.data.visible_nodes();
        let tree_rows: Vec<TreeRow> = visible.iter().map(|(_, row)| row.clone()).collect();
        let node_ids: Vec<usize> = visible.iter().map(|(id, _)| *id).collect();

        let items: Vec<ListItem> = (0..ROWS)
            .map(|index| {
                ListItem::new(format!("材质样本 {:03}", index + 1))
                    .secondary(format!("折射 {:.2}", 0.02 + (index % 9) as f32 * 0.01))
                    .trailing(format!("{} ms", 2 + index % 5))
            })
            .collect();

        let list = ui::section(
            palette,
            metrics,
            "ListControl · 200 行虚拟滚动",
            "只构建可见行；滚轮、拖拽滚动条与方向键都写回调用方的 ScrollModel",
        )
        .child(
            ListControl::<Self>::new(
                ElementId::Name("showcase:data:list".into()),
                items,
                scroll,
                &self.bank.get("data.list", cx),
                |this, delta, _, cx| {
                    this.data.scroll.scroll_by(delta);
                    cx.notify();
                },
                |this, index, _, cx| {
                    this.data.list_selected = Some(index);
                    this.data.reveal(index);
                    this.say(format!("List::on_select · 第 {} 行", index + 1));
                    cx.notify();
                },
                |this, event, _, cx| {
                    let current = this.data.list_selected.unwrap_or(0);
                    let next = match event.keystroke.key.as_str() {
                        "up" => Some(current.saturating_sub(1)),
                        "down" => Some((current + 1).min(ROWS - 1)),
                        "home" => Some(0),
                        "end" => Some(ROWS - 1),
                        _ => None,
                    };
                    if let Some(index) = next {
                        this.data.list_selected = Some(index);
                        this.data.reveal(index);
                        this.say(format!("List 键盘 · 第 {} 行", index + 1));
                        cx.notify();
                    }
                },
                |this, offset, _, cx| {
                    this.data.scroll.scroll_to(offset);
                    cx.notify();
                },
            )
            .selected(list_selected)
            .size(LIST_W, LIST_H)
            .row_height(ROW_H, ROW_GAP)
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "offset {:.0} / {:.0} · 选中 {}",
                scroll.offset,
                scroll.max_offset(),
                list_selected.map(|i| format!("第 {} 行", i + 1)).unwrap_or("无".into()),
            ),
        ));

        let table = ui::section(
            palette,
            metrics,
            "Table · 行选择",
            "方向键与 Home / End 由组件提供，选中索引由调用方保存",
        )
        .child(
            Table::<Self>::new(
                ElementId::Name("showcase:data:table".into()),
                TABLE_COLUMNS
                    .iter()
                    .map(|(title, width)| TableColumn::new(*title, *width))
                    .collect(),
                TABLE_ROWS
                    .iter()
                    .map(|row| row.iter().map(|cell| cell.to_string()).collect())
                    .collect(),
                table_selected,
                &self.bank.get("data.table", cx),
            )
            .on_select(|this, row, _, cx| {
                this.data.table_selected = Some(row);
                this.say(format!("Table::on_select · {}", TABLE_ROWS[row][0]));
                cx.notify();
            })
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "选中 {}",
                table_selected
                    .map(|row| TABLE_ROWS[row][0])
                    .unwrap_or("无")
            ),
        ));

        let tree = ui::section(
            palette,
            metrics,
            "Tree · 展开与选中",
            "左右方向键展开/折叠，展开状态由调用方维护后重建可见行",
        )
        .child(
            Tree::<Self>::new(
                ElementId::Name("showcase:data:tree".into()),
                tree_rows,
                tree_selected,
                &self.bank.get("data.tree", cx),
            )
            .on_select(|this, index, _, cx| {
                this.data.tree_selected = Some(index);
                let label = this
                    .data
                    .visible_nodes()
                    .get(index)
                    .map(|(id, _)| NODES[*id].0)
                    .unwrap_or("未知");
                this.say(format!("Tree::on_select · {label}"));
                cx.notify();
            })
            .on_toggle(|this, index, _, cx| {
                let ids: Vec<usize> = this.data.visible_nodes().iter().map(|(id, _)| *id).collect();
                if let Some(id) = ids.get(index) {
                    let branch = NODES[..=*id].iter().filter(|(_, depth, _)| *depth == 0).count();
                    if branch > 0 && branch <= this.data.expanded.len() {
                        this.data.expanded[branch - 1] = !this.data.expanded[branch - 1];
                        this.say(format!("Tree::on_toggle · {}", NODES[*id].0));
                    }
                }
                cx.notify();
            })
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "可见 {} 行 · 选中 {}",
                node_ids.len(),
                tree_selected
                    .and_then(|index| node_ids.get(index))
                    .map(|id| NODES[*id].0)
                    .unwrap_or("无"),
            ),
        ));

        ui::row(16.0)
            .items_start()
            .child(ui::column(16.0).flex_none().child(list))
            .child(ui::column(16.0).flex_1().child(table).child(tree))
            .into_any_element()
    }
}
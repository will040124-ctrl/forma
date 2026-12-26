//! Data page: ListControl / Table / Tree. Scroll offset, selection and expansion
//! all live here in the caller, exactly as `docs/library-usage.md` §3 requires.

use forma_ui::{
    ControlMetrics, ListControl, ListItem, MotionClock, ScrollModel, Table, TableColumn, Tree,
    TreeRow, VirtualList,
};
use gpui::{AnyElement, Context, ElementId, Window, prelude::*};

use crate::{Showcase, ui};

const LIST_W: f32 = 340.0;
const LIST_H: f32 = 320.0;
const ROW_H: f32 = 44.0;
const ROW_GAP: f32 = 4.0;
const ROWS: usize = 200;

const TABLE_COLUMNS: [(&str, f32); 3] = [("控件", 105.0), ("用途", 104.0), ("键盘操作", 202.0)];
const TABLE_ROWS: [[&str; 3]; 8] = [
    ["按钮", "执行操作", "空格键或回车键"],
    ["开关", "打开或关闭", "空格键或回车键"],
    ["单选框", "选择一项", "方向键、Home、End"],
    ["滑块", "调整数值", "方向键、Home、End"],
    ["下拉框", "选择一项", "空格键、方向键、Esc"],
    ["表格", "选择一行", "方向键、Home、End"],
    ["树形目录", "展开与收起", "左右展开，上下移动"],
    ["空间视图", "浏览卡片", "方向键、回车键"],
];

/// `(label, depth, leaf)`. Depth-1 rows belong to the nearest preceding branch.
const NODES: [(&str, usize, bool); 10] = [
    ("播放列表", 0, false),
    ("最近播放", 1, true),
    ("我的收藏", 1, true),
    ("稍后再听", 1, true),
    ("本地音乐", 0, false),
    ("已下载", 1, true),
    ("已导入", 1, true),
    ("主题歌单", 0, false),
    ("清晨", 1, true),
    ("夜晚", 1, true),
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
            scroll: ScrollModel::new(
                LIST_H,
                VirtualList::new(ROWS, ROW_H, ROW_GAP).total_extent(),
            ),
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
        let top = list.offset_for(index);
        let bottom = top + ROW_H;
        // Keep a fully visible choice under the pointer. Only move enough
        // to bring a clipped row into view during keyboard navigation.
        if top < self.scroll.offset {
            self.scroll.scroll_to(top);
        } else if bottom > self.scroll.offset + self.scroll.viewport {
            self.scroll.scroll_to(bottom - self.scroll.viewport);
        }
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
            "样本列表",
            "滚动或拖动右侧滑块浏览 200 个样本。",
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
                    this.say(format!("已选第 {} 个样本", index + 1));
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
                        cx.stop_propagation();
                        this.data.list_selected = Some(index);
                        this.data.reveal(index);
                        this.say(format!("已选第 {} 个样本", index + 1));
                        cx.notify();
                    }
                },
                |this, ratio, _, cx| {
                    this.data
                        .scroll
                        .scroll_to(ratio * this.data.scroll.max_offset());
                    cx.notify();
                },
            )
            .selected(list_selected)
            .size(if self.bench_width(window) < 891. { (self.bench_width(window) - 2. * metrics.card_padding).max(180.) } else { LIST_W }, LIST_H)
            .row_height(ROW_H, ROW_GAP)
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "已滚动 {:.0}% · 选中{}",
                scroll.offset / scroll.max_offset().max(1.) * 100.,
                list_selected
                    .map(|i| format!("第 {} 行", i + 1))
                    .unwrap_or("无".into()),
            ),
        ));

        let table = ui::section(
            palette,
            metrics,
            "键盘速查",
            "用 ↑ ↓ 选择一行，Home 和 End 跳到首尾。",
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
                this.say(format!("已选择{}", TABLE_ROWS[row][0]));
                cx.notify();
            })
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "选中 {}",
                table_selected.map(|row| TABLE_ROWS[row][0]).unwrap_or("无")
            ),
        ));

        let tree = ui::section(
            palette,
            metrics,
            "树形目录",
            "用 → 展开、← 收起，↑ ↓ 移动选择。",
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
                this.say(format!("已选择{label}"));
                cx.notify();
            })
            .on_toggle(|this, index, _, cx| {
                let ids: Vec<usize> = this
                    .data
                    .visible_nodes()
                    .iter()
                    .map(|(id, _)| *id)
                    .collect();
                if let Some(id) = ids.get(index) {
                    let branch = NODES[..=*id]
                        .iter()
                        .filter(|(_, depth, _)| *depth == 0)
                        .count();
                    if branch > 0 && branch <= this.data.expanded.len() {
                        this.data.expanded[branch - 1] = !this.data.expanded[branch - 1];
                        let action = if this.data.expanded[branch - 1] {
                            "展开"
                        } else {
                            "收起"
                        };
                        this.say(format!("已{action}{}", NODES[*id].0));
                    }
                }
                cx.notify();
            })
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "共 {} 行 · 选中 {}",
                node_ids.len(),
                tree_selected
                    .and_then(|index| node_ids.get(index))
                    .map(|id| NODES[*id].0)
                    .unwrap_or("无"),
            ),
        ));

        let stacked = self.bench_width(window) < 891.;
        ui::row(16.0)
            .items_start().w_full()
            .when(stacked, |r| r.flex_col())
            .child(
                ui::column(16.0)
                    .w(gpui::px(LIST_W + 2. * metrics.card_padding))
                    .flex_none().when(stacked, |c| c.w_full())
                    .child(list),
            )
            .child(ui::column(16.0).flex_1().when(stacked, |c| c.flex_none().w_full()).child(table).child(tree))
            .into_any_element()
    }
}

//! Overview page: `SpatialStage` as the spatial entry point.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, ControlPalette, MorphRect, SemanticLevel, SpatialCanvas,
    SpatialItem, SpatialStage,
};
use gpui::{AnyElement, Context, ElementId, Entity, Window, div, prelude::*, px, rgb};

use crate::{Showcase, ui};

const STAGE_W: f32 = 1000.0;
const STAGE_H: f32 = 420.0;
const TILE_W: f32 = 200.0;
const TILE_H: f32 = 150.0;
const GAP_X: f32 = 24.0;
const GAP_Y: f32 = 24.0;
const COLS: usize = 4;

/// `(object id, label, note, page index)`. The page index is explicit: object
/// ids must not be reused as page numbers once the nav grows.
const ENTRIES: [(u64, &str, &str, usize); 8] = [
    (1, "基础控件", "按钮 · 开关 · 滑块", 1),
    (2, "矢量图标", "预置 · 多边形 · SVG", 2),
    (3, "状态反馈", "进度 · 占位 · 空态", 3),
    (4, "数据视图", "列表 · 表格 · 树", 4),
    (5, "浮层焦点", "弹层 · 退场 · 归还", 5),
    (6, "空间编排", "共享元素 · 弹性", 6),
    (7, "以太材质", "折射 · 扩散 · 吸光", 7),
    (8, "弹簧运动", "预设 · 重定向", 8),
];

pub struct OverviewState {
    pub stage: Entity<SpatialStage>,
    pub selected: Option<u64>,
}

fn level_name(level: SemanticLevel) -> &'static str {
    match level {
        SemanticLevel::Collection => "集合",
        SemanticLevel::Object => "对象",
        SemanticLevel::Detail => "详情",
        SemanticLevel::Focus => "专注",
    }
}

impl OverviewState {
    pub fn new(cx: &mut Context<Showcase>) -> Self {
        let weak = cx.weak_entity();
        let select_weak = weak.clone();
        let canvas = SpatialCanvas::new(
            [STAGE_W, STAGE_H],
            1.0,
            [STAGE_W * 0.5, STAGE_H * 0.5],
            0.45,
            3.2,
        );
        let rows = ENTRIES.len().div_ceil(COLS) as f32;
        let cols = COLS as f32;
        let start_x = (STAGE_W - (cols * TILE_W + (cols - 1.0) * GAP_X)) * 0.5;
        let start_y = (STAGE_H - (rows * TILE_H + (rows - 1.0) * GAP_Y)) * 0.5;
        let items: Vec<SpatialItem> = ENTRIES
            .iter()
            .enumerate()
            .map(|(index, (id, label, _, _))| {
                let col = (index % COLS) as f32;
                let row = (index / COLS) as f32;
                SpatialItem::new(
                    *id,
                    MorphRect::new(
                        start_x + col * (TILE_W + GAP_X),
                        start_y + row * (TILE_H + GAP_Y),
                        TILE_W,
                        TILE_H,
                    ),
                )
                .label(*label)
                .exponent(8.0)
            })
            .collect();

        let stage = cx.new(|cx| {
            SpatialStage::new(
                cx,
                ElementId::Name("showcase:overview:stage".into()),
                canvas,
                items,
                ControlPalette::DARK,
            )
            .size(STAGE_W, STAGE_H)
            .follow_selection(1.6)
            .selection_scale(1.06)
            .transparent_background(true)
            .on_select(move |cx, id| {
                let _ = select_weak.update(cx, |app, cx| {
                    app.overview.selected = Some(id);
                    if let Some((_, label, _, _)) = ENTRIES.iter().find(|(entry, _, _, _)| *entry == id) {
                        app.say(format!("已聚焦 {label} · 再次点击或按 Enter 进入"));
                    }
                    cx.notify();
                });
            })
            .on_activate(move |cx, id| {
                let target = ENTRIES
                    .iter()
                    .find(|(entry, _, _, _)| *entry == id)
                    .map(|(_, _, _, page)| *page);
                let _ = weak.update(cx, |app, cx| {
                    if let Some(page) = target {
                        app.goto(page, cx);
                    }
                });
            })
        });

        Self {
            stage,
            selected: None,
        }
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Showcase>) {
        self.stage
            .update(cx, |stage, cx| stage.set_palette(palette, cx));
    }
}

impl Showcase {
    pub fn render_overview(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let selected = self.overview.selected;
        let level = self.stage_level(cx);
        let zoom = self.stage_zoom(cx);

        let entry_label = selected
            .and_then(|id| ENTRIES.iter().find(|(entry, _, _, _)| *entry == id))
            .map(|(_, label, _, _)| *label);

        let stage_card = div()
            .w(px(STAGE_W + 32.0))
            .p(px(16.0))
            .rounded(px(metrics.card_radius))
            .bg(rgb(palette.surface))
            .child(self.overview.stage.clone());

        let next_step = ui::row(12.0)
            .child(
                Button::new(ElementId::Name("showcase:overview:enter".into()), "进入")
                    .variant(ButtonVariant::Primary)
                    .disabled(entry_label.is_none())
                    .focus(&self.bank.get("overview.enter", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(id) = this.overview.selected
                            && let Some((_, _, _, page)) =
                                ENTRIES.iter().find(|(entry, _, _, _)| *entry == id)
                        {
                            this.goto(*page, cx);
                        }
                    }))
                    .into_element(palette, metrics),
            )
            .child(ui::meta(
                palette,
                metrics,
                match entry_label {
                    Some(label) => format!("下一步：进入 {label}"),
                    None => "先点击一个对象聚焦，再进入".to_string(),
                },
            ));

        ui::column(16.0)
            .child(stage_card)
            .child(next_step)
            .child(ui::readout(
                palette,
                metrics,
                format!(
                    "相机 zoom {zoom:.2} · 语义层级 {}（阈值 0.7 / 1.2 / 2.0，滞回带 0.06）· 选中 {}",
                    level_name(level),
                    entry_label.unwrap_or("无"),
                ),
            ))
            .into_any_element()
    }

    fn stage_level(&self, cx: &mut Context<Self>) -> SemanticLevel {
        self.overview.stage.read(cx).level()
    }

    fn stage_zoom(&self, cx: &mut Context<Self>) -> f32 {
        self.overview.stage.read(cx).zoom()
    }
}
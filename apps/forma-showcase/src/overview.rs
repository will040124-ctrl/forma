//! Overview page: `SpatialStage` as the spatial entry point.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, ControlPalette, MorphRect, SemanticLevel, SpatialCanvas,
    SpatialItem, SpatialStage,
};
use gpui::{AnyElement, Context, ElementId, Entity, Window, div, prelude::*, px};

use crate::{Showcase, ui};

const STAGE_W: f32 = 880.0;
const STAGE_H: f32 = 420.0;
const TILE_W: f32 = 190.0;
const TILE_H: f32 = 150.0;
const GAP_X: f32 = 24.0;
const GAP_Y: f32 = 24.0;
const COLS: usize = 4;

/// `(object id, label, note, page index)`. The page index is explicit: object
/// ids must not be reused as page numbers once the nav grows.
const ENTRIES: [(u64, &str, &str, usize); 8] = [
    (1, "基础控件", "按钮 · 开关 · 滑块", 1),
    (2, "矢量图标", "线条 · 轮廓 · 填充", 2),
    (3, "状态反馈", "进度 · 占位 · 空态", 3),
    (4, "数据视图", "列表 · 表格 · 树", 4),
    (5, "浮层菜单", "对话框 · 菜单 · 浮窗", 5),
    (6, "空间编排", "卡片 · 弹性栏 · 滚动", 6),
    (7, "材质实验室", "折射 · 扩散 · 吸光", 7),
    (8, "弹簧动效", "速度 · 弹性 · 回弹", 8),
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
                    if let Some((_, label, _, _)) =
                        ENTRIES.iter().find(|(entry, _, _, _)| *entry == id)
                    {
                        app.say(format!("已选中“{label}”，再次点按或按回车键进入。"));
                    }
                    cx.notify();
                });
            })
            .on_activate(move |cx, id| {
                let Some(&(_, _, _, page)) = ENTRIES.iter().find(|entry| entry.0 == id) else {
                    return;
                };
                // SpatialStage's callback holds the window for dispatch.
                // Re-enter this view's own window once dispatch has returned.
                let host = weak.clone();
                cx.defer(move |cx| {
                    let _ = host.update_in(cx, |app, window, cx| {
                        if app.page == 0 {
                            app.enter_overview_page(page, window, cx);
                        }
                    });
                });
            })
        });

        Self {
            stage,
            selected: None,
        }
    }

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Showcase>) {
        self.stage
            .update(cx, |stage, cx| stage.set_reduced_motion(reduced, cx));
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Showcase>) {
        self.stage
            .update(cx, |stage, cx| stage.set_palette(palette, cx));
    }
}

impl Showcase {
    fn enter_overview_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.bench.enabled {
            self.open_bench(page, window, cx);
        } else {
            self.goto(page, cx);
        }
    }

    pub fn render_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let stage_width = (self.bench_width(window) - 32.).clamp(250., STAGE_W);
        let stage_height = STAGE_H * (stage_width / STAGE_W);
        self.overview.stage.update(cx, |stage, cx| stage.set_viewport(stage_width, stage_height, cx));
        let selected = self.overview.selected;
        let level = self.stage_level(cx);
        let zoom = self.stage_zoom(cx);

        let entry = selected
            .and_then(|id| ENTRIES.iter().find(|(entry, _, _, _)| *entry == id))
            .map(|(_, label, note, _)| (*label, *note));

        let stage_card = div()
            .w(px(stage_width + 32.0))
            .p(px(16.0))
            .relative()
            .child(forma_ui::control_panel(palette, metrics.card_radius))
            .child(self.overview.stage.clone());

        let next_step = ui::row(12.0)
            .child(
                Button::new(ElementId::Name("showcase:overview:enter".into()), "进入")
                    .variant(ButtonVariant::Primary)
                    .disabled(entry.is_none())
                    .focus(&self.bank.get("overview.enter", cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if let Some(id) = this.overview.selected
                            && let Some((_, _, _, page)) =
                                ENTRIES.iter().find(|(entry, _, _, _)| *entry == id)
                        {
                            this.enter_overview_page(*page, window, cx);
                        }
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
            )
            .child(ui::meta(
                palette,
                metrics,
                match entry {
                    Some((label, note)) => format!("{label}  ·  {note}"),
                    None => "选择卡片后再次点按，或按回车键进入。".to_string(),
                },
            ));

        ui::column(16.0)
            .child(stage_card)
            .child(next_step)
            .child(ui::readout(
                palette,
                metrics,
                format!(
                    "缩放 {:.0}%  ·  {}视图  ·  滚轮缩放，拖动平移",
                    zoom * 100.,
                    level_name(level),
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

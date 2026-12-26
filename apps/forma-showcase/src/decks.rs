//! Decks page: the stateful spatial components from `docs/library-usage.md` §4.
//! Each entity owns its layout, clock and focus; the app only mounts them.

use std::{cell::Cell, rc::Rc};

use forma_ui::{
    AdaptiveStage, ControlMetrics, ControlPalette, DetailDeck, DetailItem, ElasticBarItem,
    ElasticDeck, IdentityDeck, IdentityItem, MorphRect, ScrollDeck, Slider, TextDeck,
};
use gpui::{AnyElement, Context, ElementId, Entity, Window, div, prelude::*, px, rgb};

use crate::{Showcase, ui};

// Five identity cards need 280 + 4 × 120 + 4 × 16 logical pixels.
const STAGE_W: f32 = 864.;
const PANEL_W: f32 = 520.;

const DETAIL_LABELS: [&str; 4] = ["超椭圆", "弹簧", "相机", "光学"];
const IDENTITY_LABELS: [&str; 5] = ["几何", "排版", "运动", "材质", "空间"];
const ELASTIC_LABELS: [&str; 4] = ["音乐", "专辑", "歌单", "收藏"];
const TEXT_STEPS: [&str; 4] = ["晨光微亮", "远山渐近", "晚风入窗", "夜色如水"];

pub struct DecksState {
    pub detail: Entity<DetailDeck>,
    pub identity: Entity<IdentityDeck>,
    pub elastic: Entity<ElasticDeck>,
    pub adaptive: Entity<AdaptiveStage>,
    pub scroll: Entity<ScrollDeck>,
    pub text: Entity<TextDeck>,
    pub adaptive_width: f32,
    pub width_drag: Rc<Cell<bool>>,
    pub text_step: usize,
    pub identity_selected: Option<u64>,
    pub elastic_focus: Option<usize>,
    ink: Rc<Cell<u32>>,
    muted: Rc<Cell<u32>>,
    surface: Rc<Cell<u32>>,
}

impl DecksState {
    pub fn new(cx: &mut Context<Showcase>) -> Self {
        let palette = ControlPalette::DARK;
        let ink = Rc::new(Cell::new(palette.text));
        let muted = Rc::new(Cell::new(palette.text_muted));
        let surface = Rc::new(Cell::new(palette.surface));

        let detail_items: Vec<DetailItem> = DETAIL_LABELS
            .iter()
            .enumerate()
            .map(|(index, label)| {
                DetailItem::new(
                    index as u64,
                    *label,
                    MorphRect::new(16. + index as f32 * 212., 18., 196., 110.),
                )
            })
            .collect();
        let (detail_ink, detail_muted) = (ink.clone(), muted.clone());
        let detail = cx.new(|cx| {
            DetailDeck::new(
                cx,
                ElementId::Name("showcase:deck:detail".into()),
                detail_items,
                palette,
                move |id| {
                    let label = DETAIL_LABELS.get(id as usize).copied().unwrap_or("对象");
                    ui::column(6.0)
                        .p(px(16.0))
                        .child(
                            div()
                                .text_size(px(20.0))
                                .text_color(rgb(detail_ink.get()))
                                .child(format!("{label} · 详情")),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(rgb(detail_muted.get()))
                                .child("按 Esc 或点按“返回”收起详情。"),
                        )
                        .into_any_element()
                },
            )
            .size(STAGE_W, 168.)
        });

        let identity_items: Vec<IdentityItem> = IDENTITY_LABELS
            .iter()
            .enumerate()
            .map(|(index, label)| IdentityItem::new(index as u64, *label))
            .collect();
        let weak = cx.weak_entity();
        let identity = cx.new(|cx| {
            IdentityDeck::new(
                cx,
                ElementId::Name("showcase:deck:identity".into()),
                identity_items,
                Some(0),
                palette,
            )
            .size(STAGE_W, 180.)
            .on_select(move |cx, id| {
                let _ = weak.update(cx, |this: &mut Showcase, cx| {
                    this.decks.identity_selected = Some(id);
                    this.say(format!("聚焦 · {}", IDENTITY_LABELS[id as usize]));
                    cx.notify();
                });
            })
        });

        let elastic_items: Vec<ElasticBarItem> = ELASTIC_LABELS
            .iter()
            .map(|label| ElasticBarItem::new(*label, 80.0, 220.0, 1.0))
            .collect();
        let weak = cx.weak_entity();
        let elastic = cx.new(|cx| {
            ElasticDeck::new(
                cx,
                ElementId::Name("showcase:deck:elastic".into()),
                elastic_items,
                PANEL_W,
                palette,
            )
            .size(PANEL_W, 64.0)
            .show_detail(true)
            .on_select(move |cx, focus| {
                let _ = weak.update(cx, |this: &mut Showcase, cx| {
                    this.decks.elastic_focus = focus;
                    this.say(match focus {
                        Some(index) => format!("已选择{}", ELASTIC_LABELS[index]),
                        None => "已取消选择".to_string(),
                    });
                    cx.notify();
                });
            })
        });

        let (main_ink, main_muted, main_surface) = (ink.clone(), muted.clone(), surface.clone());
        let (side_ink, side_muted, side_surface) = (ink.clone(), muted.clone(), surface.clone());
        let adaptive = cx.new(|cx| {
            AdaptiveStage::new(
                cx,
                ElementId::Name("showcase:deck:adaptive".into()),
                PANEL_W,
                220.0,
                palette,
                move || {
                    ui::column(6.0)
                        .size_full()
                        .p(px(12.0))
                        .rounded(px(12.0))
                        .bg(rgb(main_surface.get()))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .text_color(rgb(main_ink.get()))
                                .child("主内容"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(main_muted.get()))
                                .child("缩小宽度，侧栏会自动收起。"),
                        )
                        .into_any_element()
                },
                move || {
                    ui::column(6.0)
                        .size_full()
                        .p(px(12.0))
                        .rounded(px(12.0))
                        .bg(rgb(side_surface.get()))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .text_color(rgb(side_ink.get()))
                                .child("侧栏"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(side_muted.get()))
                                .child("180 px"),
                        )
                        .into_any_element()
                },
            )
            .breakpoint(440.0)
            .side_width(180.0)
        });

        let (scroll_ink, scroll_muted) = (ink.clone(), muted.clone());
        let scroll = cx.new(|cx| {
            ScrollDeck::new(
                cx,
                ElementId::Name("showcase:deck:scroll".into()),
                220.0,
                18.0 * 32.0,
                palette,
                move || {
                    let mut list = ui::column(0.0);
                    for index in 0..18 {
                        list = list.child(
                            ui::row(8.0)
                                .h(px(32.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(rgb(scroll_ink.get()))
                                        .child(format!("曲目 {:02}", index + 1)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(rgb(scroll_muted.get()))
                                        .child(format!("{} px", index * 32)),
                                ),
                        );
                    }
                    list.into_any_element()
                },
            )
            .size(240.0, 220.0)
        });

        let text = cx.new(|cx| {
            TextDeck::new(cx, TEXT_STEPS[0], palette)
                .font_size(21.0)
                .size(240.0, 34.0)
        });

        Self {
            detail,
            identity,
            elastic,
            adaptive,
            scroll,
            text,
            adaptive_width: PANEL_W,
            width_drag: Rc::new(Cell::new(false)),
            text_step: 0,
            identity_selected: Some(0),
            elastic_focus: None,
            ink,
            muted,
            surface,
        }
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Showcase>) {
        self.ink.set(palette.text);
        self.muted.set(palette.text_muted);
        self.surface.set(palette.surface);
        self.detail
            .update(cx, |deck, cx| deck.set_palette(palette, cx));
        self.identity
            .update(cx, |deck, cx| deck.set_palette(palette, cx));
        self.elastic
            .update(cx, |deck, cx| deck.set_palette(palette, cx));
        self.adaptive
            .update(cx, |stage, cx| stage.set_palette(palette, cx));
        self.scroll
            .update(cx, |deck, cx| deck.set_palette(palette, cx));
        self.text
            .update(cx, |deck, cx| deck.set_palette(palette, cx));
    }

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Showcase>) {
        let reduced = reduced || cx.reduce_motion();
        self.detail
            .update(cx, |deck, cx| deck.set_reduced_motion(reduced, cx));
        self.identity
            .update(cx, |deck, cx| deck.set_reduced_motion(reduced, cx));
        self.elastic
            .update(cx, |deck, cx| deck.set_reduced_motion(reduced, cx));
        self.adaptive
            .update(cx, |stage, cx| stage.set_reduced_motion(reduced, cx));
        self.scroll
            .update(cx, |deck, cx| deck.set_reduced_motion(reduced, cx));
        self.text
            .update(cx, |deck, cx| deck.set_reduced(reduced, cx));
    }
}

impl Showcase {
    pub fn render_decks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let stage_width = (self.bench_width(window) - 2. * metrics.card_padding).clamp(PANEL_W, STAGE_W);
        self.decks.detail.update(cx, |deck, cx| deck.set_width(stage_width, cx));
        self.decks.identity.update(cx, |deck, cx| deck.set_width(stage_width, cx));
        let stacked = stage_width < 840.;
        let width = self.decks.adaptive_width;
        let width_drag = self.decks.width_drag.clone();
        let text_step = self.decks.text_step;
        let identity = self.decks.identity_selected;
        let elastic = self.decks.elastic_focus;
        let opened = self.decks.detail.read(cx).opened();
        let scroll_offset = self.decks.scroll.read(cx).scroll().offset;

        let detail = ui::section(
            palette,
            metrics,
            "卡片详情",
            "点按卡片打开详情。按 Esc 或点按“返回”收起。",
        )
        .child(div().child(self.decks.detail.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "当前展开 · {}",
                opened.map(|id| DETAIL_LABELS[id as usize]).unwrap_or("无")
            ),
        ));

        let identity_deck = ui::section(
            palette,
            metrics,
            "居中放大",
            "点按任一卡片，选中的卡片会移到中央，其余卡片向两侧让开。",
        )
        .child(div().child(self.decks.identity.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "当前选择 · {}",
                identity
                    .map(|id| IDENTITY_LABELS[id as usize])
                    .unwrap_or("无")
            ),
        ));

        let elastic_deck = ui::section(
            palette,
            metrics,
            "弹性导航",
            "用方向键切换焦点，按回车键选择。",
        )
        .child(div().child(self.decks.elastic.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "当前焦点 · {}",
                elastic.map(|index| ELASTIC_LABELS[index]).unwrap_or("无")
            ),
        ));

        let adaptive = ui::section(
            palette,
            metrics,
            "自适应侧栏",
            "拖动滑块，查看宽度低于 440 像素时的侧栏变化。",
        )
        .child(
            Slider::<Self>::new(
                ElementId::Name("showcase:deck:width".into()),
                width,
                280.0,
                PANEL_W,
                &self.bank.get("deck.width", cx),
                width_drag,
                |this, value, _, cx| {
                    this.decks.adaptive_width = value;
                    let stage = this.decks.adaptive.clone();
                    stage.update(cx, |stage, cx| stage.set_width(value, cx));
                    this.say(format!("内容宽度 · {value:.0} 像素"));
                    cx.notify();
                },
            )
            .step(4.0)
            .width(PANEL_W)
            .tactile()
            .reduced_motion(self.reduced)
            .show_value(true)
            .into_element(palette, metrics, cx),
        )
        .child(div().child(self.decks.adaptive.clone()));

        let scroll = ui::section(
            palette,
            metrics,
            "惯性滚动",
            "快速滚动列表，观察减速和回弹。",
        )
        .child(div().child(self.decks.scroll.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!("已滚动 {scroll_offset:.0} 像素"),
        ));

        let text = ui::section(palette, metrics, "文字切换", "点按“下一句”切换文字。")
            .child(div().child(self.decks.text.clone()))
            .child(
                forma_ui::Button::new(ElementId::Name("showcase:deck:text".into()), "下一句")
                    .variant(forma_ui::ButtonVariant::Secondary)
                    .focus(&self.bank.get("deck.text", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.decks.text_step = (this.decks.text_step + 1) % TEXT_STEPS.len();
                        let step = this.decks.text_step;
                        let deck = this.decks.text.clone();
                        deck.update(cx, |deck, cx| deck.set_text(TEXT_STEPS[step], cx));
                        this.say(format!("当前文字 · {}", TEXT_STEPS[step]));
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
            )
            .child(ui::readout(
                palette,
                metrics,
                format!(
                    "{}/{} · {}",
                    text_step + 1,
                    TEXT_STEPS.len(),
                    TEXT_STEPS[text_step]
                ),
            ));

        ui::column(16.)
            .w(px(stage_width + 2. * metrics.card_padding))
            .child(detail)
            .child(identity_deck)
            .child(
                ui::row(16.)
                    .items_start().when(stacked, |r| r.flex_col())
                    .child(
                        ui::column(16.)
                            .w(px(PANEL_W + 2. * metrics.card_padding))
                            .flex_none()
                            .child(elastic_deck)
                            .child(adaptive),
                    )
                    .child(ui::column(16.).flex_1().when(stacked, |c| c.flex_none().w_full()).child(scroll).child(text)),
            )
            .into_any_element()
    }
}

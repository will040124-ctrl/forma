//! Decks page: the stateful spatial components from `docs/library-usage.md` §4.
//! Each entity owns its layout, clock and focus; the app only mounts them.

use std::{cell::Cell, rc::Rc};

use forma_ui::{
    AdaptiveStage, ControlMetrics, ControlPalette, DetailDeck, DetailItem, ElasticBarItem,
    ElasticDeck, IdentityDeck, IdentityItem, MorphRect, ScrollDeck, Slider, TextDeck,
};
use gpui::{AnyElement, Context, ElementId, Entity, Window, div, prelude::*, px, rgb};

use crate::{Showcase, ui};

const LEFT_W: f32 = 700.0;
const RIGHT_W: f32 = 520.0;

const DETAIL_LABELS: [&str; 4] = ["超椭圆", "弹簧", "相机", "光学"];
const IDENTITY_LABELS: [&str; 5] = ["几何", "排版", "运动", "材质", "空间"];
const ELASTIC_LABELS: [&str; 4] = ["采集", "解算", "合成", "回读"];
const TEXT_STEPS: [&str; 4] = ["初始编排", "重新编排", "共享元素", "连续过渡"];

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
                    MorphRect::new(20.0 + index as f32 * 170.0, 20.0, 150.0, 110.0),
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
                                .child("卡片连续扩张为详情，兄弟项淡出；Escape 或返回还原几何"),
                        )
                        .into_any_element()
                },
            )
            .size(LEFT_W, 280.0)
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
            .size(LEFT_W, 240.0)
            .on_select(move |cx, id| {
                let _ = weak.update(cx, |this: &mut Showcase, cx| {
                    this.decks.identity_selected = Some(id);
                    this.say(format!(
                        "IdentityDeck::on_select · {}",
                        IDENTITY_LABELS[id as usize]
                    ));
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
                RIGHT_W,
                palette,
            )
            .size(RIGHT_W, 64.0)
            .show_detail(true)
            .on_select(move |cx, focus| {
                let _ = weak.update(cx, |this: &mut Showcase, cx| {
                    this.decks.elastic_focus = focus;
                    this.say(match focus {
                        Some(index) => format!("ElasticDeck::on_select · {}", ELASTIC_LABELS[index]),
                        None => "ElasticDeck · 焦点清空".to_string(),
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
                RIGHT_W,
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
                                .child("宽度越过断点时侧栏连续折叠，不是跳变"),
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
                                        .child(format!("惯性行 {:02}", index + 1)),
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
            TextDeck::new(
                cx,
                TEXT_STEPS[0],
                palette,
            )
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
            adaptive_width: RIGHT_W,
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
        self.text
            .update(cx, |deck, cx| deck.set_reduced(reduced, cx));
    }
}

impl Showcase {
    pub fn render_decks(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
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
            "DetailDeck · 共享元素进入详情",
            "点击卡片连续扩张，兄弟项淡出；Escape 或返回还原几何",
        )
        .child(div().child(self.decks.detail.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "opened {}",
                opened
                    .map(|id| DETAIL_LABELS[id as usize])
                    .unwrap_or("无")
            ),
        ));

        let identity_deck = ui::section(
            palette,
            metrics,
            "IdentityDeck · 选中扩张与重排",
            "稳定 id 的对象在选中时扩张，其余对象连续让位",
        )
        .child(div().child(self.decks.identity.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "selected {}",
                identity
                    .map(|id| IDENTITY_LABELS[id as usize])
                    .unwrap_or("无")
            ),
        ));

        let elastic_deck = ui::section(
            palette,
            metrics,
            "ElasticDeck · 焦点宽度动画",
            "焦点段变宽，其余段按最小宽度压缩；方向键与 Enter 同样生效",
        )
        .child(div().child(self.decks.elastic.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "focus {}",
                elastic
                    .map(|index| ELASTIC_LABELS[index])
                    .unwrap_or("无")
            ),
        ));

        let adaptive = ui::section(
            palette,
            metrics,
            "AdaptiveStage · 宽窄连续过渡",
            "拖动滑块改变可用宽度，越过 440 断点时侧栏连续折叠",
        )
        .child(
            Slider::<Self>::new(
                ElementId::Name("showcase:deck:width".into()),
                width,
                280.0,
                RIGHT_W,
                &self.bank.get("deck.width", cx),
                width_drag,
                |this, value, _, cx| {
                    this.decks.adaptive_width = value;
                    let stage = this.decks.adaptive.clone();
                    stage.update(cx, |stage, cx| stage.set_width(value, cx));
                    this.say(format!("AdaptiveStage::set_width · {value:.0} px"));
                    cx.notify();
                },
            )
            .step(4.0)
            .width(RIGHT_W - 32.0)
            .show_value(true)
            .into_element(palette, metrics, cx),
        )
        .child(div().child(self.decks.adaptive.clone()));

        let scroll = ui::section(
            palette,
            metrics,
            "ScrollDeck · 惯性滚动",
            "滚轮释放后速度继续积分，回弹由 ScrollModel 负责",
        )
        .child(div().child(self.decks.scroll.clone()))
        .child(ui::readout(
            palette,
            metrics,
            format!("offset {scroll_offset:.0}"),
        ));

        let text = ui::section(
            palette,
            metrics,
            "TextDeck · 文字过渡",
            "固定行盒内交叉淡化，读取 reduce_motion",
        )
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
                    this.say(format!("TextDeck::set_text · {}", TEXT_STEPS[step]));
                    cx.notify();
                }))
                .into_element(palette, metrics),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!("{}/{} · {}", text_step + 1, TEXT_STEPS.len(), TEXT_STEPS[text_step]),
        ));

        ui::row(16.0)
            .items_start()
            .child(
                ui::column(16.0)
                    .flex_none()
                    .child(detail)
                    .child(identity_deck),
            )
            .child(
                ui::column(16.0)
                    .flex_1()
                    .child(elastic_deck)
                    .child(adaptive)
                    .child(ui::row(16.0).items_start().child(scroll).child(text)),
            )
            .into_any_element()
    }
}
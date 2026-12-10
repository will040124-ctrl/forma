//! Icons page: the preset transport set, custom geometry, raw SVG, and how both
//! inside-control and standalone rendering behave.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, Icon, IconButton, IconKind, IconSource, tokens,
};
use gpui::{AnyElement, Context, ElementId, Window, div, prelude::*, px, rgb};

use crate::{Showcase, ui};

const KINDS: [IconKind; 4] = [IconKind::Prev, IconKind::Play, IconKind::Pause, IconKind::Next];
const SIZES: [(&str, f32); 3] = [
    ("14", tokens::icon_size::SMALL),
    ("16", tokens::icon_size::MEDIUM),
    ("18", tokens::icon_size::LARGE),
];
const ALPHAS: [f32; 5] = [1.0, 0.75, 0.5, 0.3, 0.15];

/// A triangular mark, used to prove custom polygons follow the same paint path.
fn custom_polygons() -> Vec<Vec<[f32; 2]>> {
    vec![vec![[0.5, 0.12], [0.88, 0.86], [0.12, 0.86]]]
}

fn svg_bytes() -> Vec<u8> {
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"6\"/></svg>".to_vec()
}

pub struct IconsState {
    pub last: String,
}

impl IconsState {
    pub fn new(_cx: &mut Context<Showcase>) -> Self {
        Self {
            last: "点击任意图标按钮，这里回报它携带的语义标签".to_string(),
        }
    }
}

impl Showcase {
    pub fn render_icons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let last = self.icons.last.clone();

        // Preset set at the three icon-box sizes.
        let mut grid = ui::column(10.0);
        for (label, size) in SIZES {
            let mut row = ui::row(16.0).child(
                div()
                    .w(px(44.0))
                    .text_size(px(metrics.meta_size))
                    .text_color(rgb(palette.text_muted))
                    .child(size_label(label)),
            );
            for kind in KINDS {
                row = row.child(
                    div()
                        .w(px(56.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(Icon::builtin(kind, size, palette.text).into_element())
                        .child(
                            div()
                                .text_size(px(metrics.meta_size))
                                .text_color(rgb(palette.text_muted))
                                .child(kind.label_zh()),
                        ),
                );
            }
            grid = grid.child(row);
        }

        let presets = ui::section(
            palette,
            metrics,
            "预置图标集 · IconKind",
            "播放 / 暂停 / 上一首 / 下一首，归一化多边形按 14 / 16 / 18 三档绘制",
        )
        .child(grid);

        let mut source_buttons = ui::row(10.0).children(
            [IconKind::Prev, IconKind::Play, IconKind::Pause, IconKind::Next]
                .into_iter()
                .enumerate()
                .map(|(index, kind)| {
                    IconButton::transport(
                        ElementId::Name(format!("showcase:ico:transport:{index}").into()),
                        kind,
                    )
                    .focus(&self.bank.get(format!("ico.transport.{index}"), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.icons.last = format!("IconKind::{:?} · {}", kind, kind.label_zh());
                        this.say(this.icons.last.clone());
                        cx.notify();
                    }))
                    .into_element(palette, metrics)
                    .into_any_element()
                }),
        );

        source_buttons = source_buttons
            .child(
                IconButton::with_icon(
                    ElementId::Name("showcase:ico:polygon".into()),
                    "自定义多边形",
                    IconSource::polygons(custom_polygons()),
                )
                .focus(&self.bank.get("ico.polygon", cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.icons.last = "IconSource::Polygons · 自定义归一化路径".to_string();
                    this.say(this.icons.last.clone());
                    cx.notify();
                }))
                .into_element(palette, metrics)
                .into_any_element(),
            )
            .child(
                IconButton::with_icon(
                    ElementId::Name("showcase:ico:svg".into()),
                    "SVG 字节",
                    IconSource::svg(svg_bytes()),
                )
                .focus(&self.bank.get("ico.svg", cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.icons.last =
                        "IconSource::Svg · 按原样渲染，GPUI 无法重新着色".to_string();
                    this.say(this.icons.last.clone());
                    cx.notify();
                }))
                .into_element(palette, metrics)
                .into_any_element(),
            )
            .child(
                Button::new(ElementId::Name("showcase:ico:inbutton".into()), "带图标的按钮")
                    .variant(ButtonVariant::Primary)
                    .with_icon(IconSource::Builtin(IconKind::Play), tokens::icon_size::MEDIUM)
                    .focus(&self.bank.get("ico.inbutton", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.icons.last = "Button::with_icon · 图标跟随变体文字色".to_string();
                        this.say(this.icons.last.clone());
                        cx.notify();
                    }))
                    .into_element(palette, metrics)
                    .into_any_element(),
            );

        let sources = ui::section(
            palette,
            metrics,
            "三种图标来源",
            "Builtin / Polygons 走 PathBuilder 可着色；Svg 走 gpui::svg().data()",
        )
        .child(source_buttons)
        .child(ui::readout(palette, metrics, last));

        let mut alpha_row = ui::row(18.0);
        for alpha in ALPHAS {
            alpha_row = alpha_row.child(
                ui::column(4.0)
                    .items_center()
                    .child(
                        Icon::builtin(IconKind::Next, tokens::icon_size::LARGE, palette.text)
                            .alpha(alpha)
                            .into_element(),
                    )
                    .child(
                        div()
                            .text_size(px(metrics.meta_size))
                            .text_color(rgb(palette.text_muted))
                            .child(format!("{:.2}", alpha)),
                    ),
            );
        }

        let alpha_section = ui::section(
            palette,
            metrics,
            "颜色与 alpha",
            "颜色是 0xRRGGBB 令牌，alpha 单独给，不让一个 u32 承载两种含义",
        )
        .child(alpha_row);

        let notes = ui::section(
            palette,
            metrics,
            "边界",
            "规范禁止用表情符号当图标",
        )
        .child(ui::body(
            palette,
            metrics,
            "Svg 源不跟着控件颜色走；需要随变体着色时用 Builtin 或 Polygons。",
        ));

        ui::column(16.0)
            .w(px(760.0))
            .child(presets)
            .child(sources)
            .child(alpha_section)
            .child(notes)
            .into_any_element()
    }
}

fn size_label(label: &str) -> String {
    format!("{label} px")
}
//! Icons page: the preset transport set, custom geometry, an SVG mask, and how
//! inside-control and standalone rendering behave.

use forma_ui::{
    Button, ButtonVariant, ControlMetrics, Icon, IconButton, IconKind, IconSource, ReliefMotion, tokens,
};
use gpui::{AnyElement, Context, ElementId, Window, div, prelude::*, px, rgb};

use crate::{Showcase, ui};

const KINDS: [IconKind; 4] = [
    IconKind::Prev,
    IconKind::Play,
    IconKind::Pause,
    IconKind::Next,
];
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

// Open ear cups keep the headband legible in a 14 dp square.
const HEADPHONES: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
    <path d="M3.35 16v-4.2a8.65 8.65 0 0 1 17.3 0V16" fill="none" stroke="black" stroke-width="2.15"/>
    <path d="M2.28 15.75Q2.28 12 6 12h.6q1.85 0 1.85 1.85v5.1q0 1.85-1.85 1.85H6q-3.72 0-3.72-3.75Z
             M21.72 15.75Q21.72 12 18 12h-.6q-1.85 0-1.85 1.85v5.1q0 1.85 1.85 1.85h.6q3.72 0 3.72-3.75Z"/>
</svg>"#;

pub struct IconsState {
    pub last: String,
}

impl IconsState {
    pub fn new(_cx: &mut Context<Showcase>) -> Self {
        Self {
            last: "点按图标查看名称".to_string(),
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
                        .child(Icon::builtin(kind, size, palette.text)
                            .relief(ReliefMotion::default(), palette)
                            .into_element())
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
            "播放图标",
            "对比同一组图标在三种尺寸下的细节。",
        )
        .child(grid);

        let mut source_buttons = ui::row(10.0).children(
            [
                IconKind::Prev,
                IconKind::Play,
                IconKind::Pause,
                IconKind::Next,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, kind)| {
                IconButton::transport(
                    ElementId::Name(format!("showcase:ico:transport:{index}").into()),
                    kind,
                )
                .focus(&self.bank.get(format!("ico.transport.{index}"), cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.icons.last = format!("已点按{}", kind.label_zh());
                    this.say(this.icons.last.clone());
                    cx.notify();
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .into_any_element()
            }),
        );

        source_buttons = source_buttons
            .child(
                IconButton::with_icon(
                    ElementId::Name("showcase:ico:polygon".into()),
                    "三角形",
                    IconSource::polygons(custom_polygons()),
                )
                .focus(&self.bank.get("ico.polygon", cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.icons.last = "已点按三角形".to_string();
                    this.say(this.icons.last.clone());
                    cx.notify();
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .into_any_element(),
            )
            .child(
                IconButton::with_icon(
                    ElementId::Name("showcase:ico:svg".into()),
                    "耳机",
                    IconSource::svg(HEADPHONES),
                )
                .focus(&self.bank.get("ico.svg", cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.icons.last = "已点按耳机".to_string();
                    this.say(this.icons.last.clone());
                    cx.notify();
                }))
                .into_animated_element(palette, metrics, self.reduced)
                .into_any_element(),
            )
            .child(
                Button::new(ElementId::Name("showcase:ico:inbutton".into()), "播放")
                    .variant(ButtonVariant::Primary)
                    .leading_icon(
                        IconSource::Builtin(IconKind::Play),
                        tokens::icon_size::MEDIUM,
                    )
                    .focus(&self.bank.get("ico.inbutton", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.icons.last = "已点按带文字的播放按钮".to_string();
                        this.say(this.icons.last.clone());
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics, self.reduced)
                    .into_any_element(),
            );

        let sources = ui::section(
            palette,
            metrics,
            "图标按钮",
            "按住耳机或播放图标，观察边缘的光影变化。",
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
                            .relief(ReliefMotion::default(), palette)
                            .into_element(),
                    )
                    .child(
                        div()
                            .text_size(px(metrics.meta_size))
                            .text_color(rgb(palette.text_muted))
                            .child(format!("{:.0}%", alpha * 100.)),
                    ),
            );
        }

        let alpha_section = ui::section(
            palette,
            metrics,
            "不透明度",
            "从左到右依次降低，图标逐渐淡出。",
        )
        .child(alpha_row);

        let notes = ui::section(
            palette,
            metrics,
            "跟随主题",
            "切换浅色和深色主题，观察图标的颜色变化。",
        )
        .child(ui::body(
            palette,
            metrics,
            "耳机采用单色 SVG，和播放图标、三角形一样会随主题换色。",
        ));

        ui::column(16.0)
            .w_full().max_w(px(900.))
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

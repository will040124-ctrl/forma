//! Controls page: every L2 control from `docs/library-usage.md` §3, wired to
//! caller-owned state with both mouse and keyboard paths.

use std::{cell::Cell, rc::Rc};

use forma_ui::{
    Button, ButtonVariant, Checkbox, ControlMetrics, ControlPalette, IconButton, IconSource,
    RadioGroup, SearchInput, Select, Slider, Tabs, TextInput, Toggle,
};
use gpui::{AnyElement, Context, ElementId, Entity, Window, div, prelude::*, px};

use crate::{Showcase, ui};

/// Plus mark in the unit box used by [`IconSource::Polygons`].
fn plus_polygon() -> Vec<[f32; 2]> {
    vec![
        [0.42, 0.12], [0.58, 0.12], [0.58, 0.42], [0.88, 0.42],
        [0.88, 0.58], [0.58, 0.58], [0.58, 0.88], [0.42, 0.88],
        [0.42, 0.58], [0.12, 0.58], [0.12, 0.42], [0.42, 0.42],
    ]
}

const DENSITIES: [&str; 3] = ["紧凑", "标准", "宽松"];
const TARGETS: [&str; 4] = ["本地场景", "自有窗口", "离屏 GPU", "CPU 回退"];

pub struct ControlsState {
    pub enabled: bool,
    pub checked: bool,
    pub density: usize,
    pub gain: f32,
    pub gain_drag: Rc<Cell<bool>>,
    pub level: f32,
    pub level_drag: Rc<Cell<bool>>,
    pub tab: usize,
    pub select_open: bool,
    pub target: Option<usize>,
    pub text: String,
    pub query: String,
    pub clicks: u32,
    pub input: Entity<TextInput>,
    pub search: Entity<SearchInput>,
}

impl ControlsState {
    pub fn new(cx: &mut Context<Showcase>) -> Self {
        let host = cx.entity();
        let input = cx.new(|cx| {
            TextInput::new(
                ElementId::Name("showcase:ctl:input".into()),
                "输入中文，试试输入法",
                ControlPalette::DARK,
                cx,
            )
            .width(300.0)
        });
        input.update(cx, |input, _| {
            input.bind_change(host.clone(), |this: &mut Showcase, text, _, cx| {
                this.controls.text = text.to_string();
                this.say(format!("TextInput 回调 · {text}"));
                cx.notify();
            });
        });

        let search = cx.new(|cx| {
            SearchInput::new(
                ElementId::Name("showcase:ctl:search".into()),
                "搜索组件",
                ControlPalette::DARK,
                cx,
            )
        });
        search.update(cx, |search, _| {
            search.bind_change(host, |this: &mut Showcase, text, _, cx| {
                this.controls.query = text.to_string();
                this.say(format!("SearchInput 回调 · {text}"));
                cx.notify();
            });
        });

        Self {
            enabled: true,
            checked: false,
            density: 1,
            gain: 62.0,
            gain_drag: Rc::new(Cell::new(false)),
            level: 0.45,
            level_drag: Rc::new(Cell::new(false)),
            tab: 0,
            select_open: false,
            target: Some(0),
            text: String::new(),
            query: String::new(),
            clicks: 0,
            input,
            search,
        }
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Showcase>) {
        self.input
            .update(cx, |input, cx| input.set_palette(palette, cx));
        self.search
            .update(cx, |search, cx| search.set_palette(palette, cx));
    }
}

impl Showcase {
    pub fn render_controls(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;
        let state = &self.controls;
        let enabled = state.enabled;
        let checked = state.checked;
        let density = state.density;
        let gain = state.gain;
        let gain_drag = state.gain_drag.clone();
        let gain_drag_fill = state.gain_drag.clone();
        let level = state.level;
        let level_drag = state.level_drag.clone();
        let tab = state.tab;
        let select_open = state.select_open;
        let target = state.target;
        let clicks = state.clicks;
        let input = state.input.clone();
        let search = state.search.clone();

        let buttons = ui::section(
            palette,
            metrics,
            "Button / IconButton",
            "鼠标点击与键盘 Space / Enter 走同一条 GPUI 原生 Click 路径",
        )
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:ctl:run".into()), "执行")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.bank.get("ctl.run", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.controls.clicks += 1;
                            let n = this.controls.clicks;
                            this.say(format!("Button::on_click 第 {n} 次"));
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:secondary".into()), "次操作")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("ctl.secondary", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.say("Secondary · 低一级的强调");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:ghost".into()), "低强调")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("ctl.ghost", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.say("Ghost · 最低强调");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:disabled".into()), "禁用")
                        .disabled(true)
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:error".into()), "错误态")
                        .error(true)
                        .into_element(palette, metrics),
                )
                .child(
                    IconButton::with_icon(
                        ElementId::Name("showcase:ctl:icon".into()),
                        "新建",
                        IconSource::polygons(vec![plus_polygon()]),
                    )
                    .focus(&self.bank.get("ctl.icon", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.say("IconButton::with_icon · 矢量图标，仍走 Button 的焦点与键盘");
                        cx.notify();
                    }))
                    .into_element(palette, metrics),
                ),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!("on_click 计数 {clicks} · 禁用按钮不进入 Tab 顺序"),
        ));

        let choices = ui::section(
            palette,
            metrics,
            "Toggle / Checkbox / RadioGroup",
            "二态即时生效；单选组用方向键与 Home / End",
        )
        .child(
            ui::row(24.0)
                .child(ui::field(
                    palette,
                    metrics,
                    "Toggle",
                    Toggle::<Self>::new(
                        ElementId::Name("showcase:ctl:toggle".into()),
                        enabled,
                        &self.bank.get("ctl.toggle", cx),
                    )
                    .on_toggle(|this, on, _, cx| {
                        this.controls.enabled = on;
                        this.say(format!("Toggle::on_toggle · {on}"));
                        cx.notify();
                    })
                    .into_element(palette, metrics, cx),
                ))
                .child(ui::field(
                    palette,
                    metrics,
                    "Checkbox",
                    Checkbox::<Self>::new(
                        ElementId::Name("showcase:ctl:check".into()),
                        "启用背板捕获",
                        checked,
                        &self.bank.get("ctl.check", cx),
                    )
                    .on_toggle(|this, on, _, cx| {
                        this.controls.checked = on;
                        this.say(format!("Checkbox::on_toggle · {on}"));
                        cx.notify();
                    })
                    .into_element(palette, metrics, cx),
                )),
        )
        .child(
            ui::field(
                palette,
                metrics,
                "RadioGroup",
                RadioGroup::<Self>::new(
                    ElementId::Name("showcase:ctl:radio".into()),
                    DENSITIES.iter().map(|s| s.to_string()).collect(),
                    density,
                    &self.bank.get("ctl.radio", cx),
                )
                .horizontal(true)
                .on_select(|this, index, _, cx| {
                    this.controls.density = index;
                    this.say(format!("RadioGroup::on_select · {}", DENSITIES[index]));
                    cx.notify();
                })
                .into_element(palette, metrics, cx),
            ),
        );

        let numbers = ui::section(
            palette,
            metrics,
            "Slider / Tabs",
            "滑块支持方向键步进与 Home / End；标签页用左右方向键",
        )
        .child(ui::field(
            palette,
            metrics,
            "Slider · 0–100，步进 1",
            Slider::<Self>::new(
                ElementId::Name("showcase:ctl:slider".into()),
                gain,
                0.0,
                100.0,
                &self.bank.get("ctl.slider", cx),
                gain_drag,
                |this, value, _, cx| {
                    this.controls.gain = value;
                    this.say(format!("Slider::on_change · {value:.0}"));
                    cx.notify();
                },
            )
            .step(1.0)
            .width(320.0)
            .show_value(true)
            .into_element(palette, metrics, cx),
        ))
        .child(ui::field(
            palette,
            metrics,
            "Slider::fill(true) · 取父宽，不手算像素",
            div().w(px(320.0)).child(
                Slider::<Self>::new(
                    ElementId::Name("showcase:ctl:slider:fill".into()),
                    gain,
                    0.0,
                    100.0,
                    &self.bank.get("ctl.slider.fill", cx),
                    gain_drag_fill,
                    |this, value, _, cx| {
                        this.controls.gain = value;
                        this.say(format!("Slider::fill · {value:.0}"));
                        cx.notify();
                    },
                )
                .fill(true)
                .step(1.0)
                .into_element(palette, metrics, cx),
            ),
        ))
        .child(ui::field(
            palette,
            metrics,
            "Slider::vertical(true) · 值向上增长",
            Slider::<Self>::new(
                ElementId::Name("showcase:ctl:slider:vert".into()),
                level,
                0.0,
                1.0,
                &self.bank.get("ctl.slider.vert", cx),
                level_drag,
                |this, value, _, cx| {
                    this.controls.level = value;
                    this.say(format!("Slider::vertical · {value:.2}"));
                    cx.notify();
                },
            )
            .vertical(true)
            .length(120.0)
            .step(0.01)
            .show_value(true)
            .into_element(palette, metrics, cx),
        ))
        .child(ui::field(
            palette,
            metrics,
            "Tabs",
            Tabs::<Self>::new(
                ElementId::Name("showcase:ctl:tabs".into()),
                vec!["材质".into(), "运动".into(), "空间".into()],
                tab,
                &self.bank.get("ctl.tabs", cx),
                |this, index, _, cx| {
                    this.controls.tab = index;
                    this.say(format!("Tabs::on_select · 第 {} 页", index + 1));
                    cx.notify();
                },
            )
            .into_element(palette, metrics, cx),
        ));

        let text = ui::section(
            palette,
            metrics,
            "TextInput / SearchInput",
            "自带编辑、选区、退格与系统输入法桥接；错误态必须同时有边框和文案",
        )
        .child(ui::field(palette, metrics, "TextInput", div().child(input)))
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:ctl:validate".into()), "校验为空")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("ctl.validate", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let empty = this.controls.text.trim().is_empty();
                            let input = this.controls.input.clone();
                            if empty {
                                input.update(cx, |input, cx| {
                                    input.set_error_message("名称不能为空", cx)
                                });
                                this.say("TextInput · error_message 已显示");
                            } else {
                                input.update(cx, |input, cx| input.set_error(false, cx));
                                this.say("TextInput · 校验通过");
                            }
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:clear".into()), "清空")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("ctl.clear", cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let input = this.controls.input.clone();
                            input.update(cx, |input, cx| {
                                input.set_error(false, cx);
                                input.clear(window, cx);
                            });
                            this.say("TextInput::clear");
                            cx.notify();
                        }))
                        .into_element(palette, metrics),
                ),
        )
        .child(ui::field(
            palette,
            metrics,
            "SearchInput",
            div().child(search),
        ));

        let select = ui::section(
            palette,
            metrics,
            "Select",
            "开合状态由调用方持有；Space / Enter 展开，Escape 收起，方向键移动",
        )
        .child(ui::field(
            palette,
            metrics,
            "采样来源",
            Select::<Self>::new(
                ElementId::Name("showcase:ctl:select".into()),
                TARGETS.iter().map(|s| s.to_string()).collect(),
                target,
                select_open,
                &self.bank.get("ctl.select", cx),
            )
            .width(240.0)
            .on_toggle(|this, _, cx| {
                this.controls.select_open = !this.controls.select_open;
                this.say(if this.controls.select_open {
                    "Select · 展开"
                } else {
                    "Select · 收起"
                });
                cx.notify();
            })
            .on_select(|this, index, _, cx| {
                this.controls.target = Some(index);
                this.controls.select_open = false;
                this.say(format!("Select::on_select · {}", TARGETS[index]));
                cx.notify();
            })
            .into_element(palette, metrics, cx),
        ))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "当前状态 · Toggle {enabled} / Checkbox {checked} / 密度 {} / 增益 {gain:.0} / 采样 {}",
                DENSITIES[density],
                target.map(|i| TARGETS[i]).unwrap_or("未选"),
            ),
        ));

        ui::row(16.0)
            .items_start()
            .child(
                ui::column(16.0)
                    .w(px(640.0))
                    .flex_none()
                    .child(buttons)
                    .child(choices)
                    .child(select),
            )
            .child(
                ui::column(16.0)
                    .flex_1()
                    .child(numbers)
                    .child(text),
            )
            .into_any_element()
    }
}
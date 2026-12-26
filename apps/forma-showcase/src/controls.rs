//! Controls page: every L2 control from `docs/library-usage.md` §3, wired to
//! caller-owned state with both mouse and keyboard paths.

use std::{cell::Cell, rc::Rc};

use forma_ui::{
    Button, ButtonVariant, Checkbox, ControlMetrics, ControlPalette, IconButton, IconKind,
    IconSource, RadioGroup, SearchInput, Select, Slider, TabLeading, Tabs, TabsVariant, TextInput,
    Toggle,
};
use gpui::{AnyElement, Context, ElementId, Entity, Window, div, prelude::*, px};

use crate::{Showcase, ui};

#[cfg(all(windows, test))]
mod native;

const DENSITIES: [&str; 3] = ["紧凑", "标准", "宽松"];
const TARGETS: [&str; 4] = ["示例场景", "当前窗口", "显卡绘制", "软件绘制"];
const SIDEBAR: [(&str, IconKind); 4] = [
    ("音频输出", IconKind::VolumeHigh),
    ("声音调校", IconKind::Sliders),
    ("外观材质", IconKind::Appearance),
    ("演出歌词", IconKind::Lyrics),
];

pub struct ControlsState {
    pub enabled: bool,
    pub checked: bool,
    pub density: usize,
    pub gain: f32,
    pub gain_drag: Rc<Cell<bool>>,
    pub level: f32,
    pub level_drag: Rc<Cell<bool>>,
    pub tab: usize,
    sidebar: usize,
    #[cfg(all(windows, test))]
    sidebar_bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    pub select_open: bool,
    pub select_highlight: Option<usize>,
    pub target: Option<usize>,
    pub text: String,
    pub query: String,
    pub clicks: u32,
    pub input: Entity<TextInput>,
    pub search: Entity<SearchInput>,
}

impl ControlsState {
    pub(super) fn set_select_open(&mut self, open: bool) {
        self.select_open = open;
        self.select_highlight = None;
    }

    pub fn new(cx: &mut Context<Showcase>) -> Self {
        let host = cx.entity();
        let input = cx.new(|cx| {
            TextInput::new(
                ElementId::Name("showcase:ctl:input".into()),
                "输入名称",
                ControlPalette::DARK,
                cx,
            )
            .width(300.0)
        });
        input.update(cx, |input, _| {
            input.bind_change(host.clone(), |this: &mut Showcase, text, _, cx| {
                this.controls.text = text.to_string();
                this.say(format!("名称 · {text}"));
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
                this.say(format!("搜索 · {text}"));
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
            sidebar: 0,
            #[cfg(all(windows, test))]
            sidebar_bounds: Default::default(),
            select_open: false,
            select_highlight: None,
            target: Some(0),
            text: String::new(),
            query: String::new(),
            clicks: 0,
            input,
            search,
        }
    }

    pub fn set_reduced(&mut self, reduced: bool, cx: &mut Context<Showcase>) {
        let reduced = reduced || cx.reduce_motion();
        let surface = forma_ui::SurfaceMaterial::CeramicMatte;
        self.input
            .update(cx, |input, cx| input.set_surface(surface, reduced, cx));
        self.search
            .update(cx, |search, cx| search.set_surface(surface, reduced, cx));
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Showcase>) {
        self.input
            .update(cx, |input, cx| input.set_palette(palette, cx));
        self.search
            .update(cx, |search, cx| search.set_palette(palette, cx));
    }
}

impl Showcase {
    fn porcelain_demo(
        &self,
        palette: ControlPalette,
        metrics: ControlMetrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let active = self.controls.sidebar;
        let tabs = Tabs::<Self>::new(
            "showcase:ctl:sidebar".into(),
            SIDEBAR.iter().map(|(name, _)| (*name).to_owned()).collect(),
            active,
            &self.bank.get("ctl.sidebar", cx),
            |this, index, _, cx| {
                this.controls.sidebar = index;
                this.say(format!("设置 · {}", SIDEBAR[index].0));
                cx.notify();
            },
        )
        .porcelain_selector()
        .leading(
            SIDEBAR
                .into_iter()
                .map(|(_, kind)| Some(TabLeading::Icon(IconSource::builtin(kind))))
                .collect(),
        )
        .section_headings(vec![(0, "播放".into()), (2, "界面".into())])
        .reduced_motion(self.reduced)
        .into_element(palette, metrics, cx)
        .aria_label("设置导航");
        let sidebar = div().w(px(200.)).flex_none().child(tabs);
        #[cfg(all(windows, test))]
        let sidebar = {
            let bounds = self.controls.sidebar_bounds.clone();
            sidebar.on_children_prepainted(move |rects, _, _| bounds.set(rects[0]))
        };

        let light = Toggle::<Self>::new(
            "showcase:ctl:light".into(),
            self.light,
            &self.bank.get("ctl.light", cx),
        )
        .on_toggle(|this, on, _, cx| {
            if on != this.light {
                this.toggle_theme(cx);
            }
        });
        let reduced = Toggle::<Self>::new(
            "showcase:ctl:reduced".into(),
            self.reduced,
            &self.bank.get("ctl.reduced", cx),
        )
        .on_toggle(|this, on, _, cx| {
            if on != this.reduced {
                this.toggle_reduced(cx);
            }
        });
        let mut setting = |label: &'static str, switch: Toggle<Self>| {
            ui::row(12.)
                .justify_between()
                .child(ui::body(palette, metrics, label))
                .child(
                    switch
                        .label(label)
                        .reduced_motion(self.reduced)
                        .into_element(palette, metrics, cx),
                )
        };
        ui::section(
            palette,
            metrics,
            "侧边选择器",
            "拖动滑钮或点按文字，也可以用 ↑ ↓ 切换。",
        )
        .child(
            ui::row(32.).child(sidebar).child(
                ui::column(12.)
                    .flex_1()
                    .child(ui::meta(
                        palette,
                        metrics,
                        format!("当前选择 · {}", SIDEBAR[active].0),
                    ))
                    .child(setting("浅色主题", light))
                    .child(setting("减少动效", reduced)),
            ),
        )
    }

    pub fn render_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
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
        let select_highlight = state.select_highlight;
        let target = state.target;
        let clicks = state.clicks;
        let input = state.input.clone();
        let search = state.search.clone();

        let buttons = ui::section(
            palette,
            metrics,
            "按钮",
            "点按按钮，或用空格键、回车键触发。按住拖出可以取消。",
        )
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:ctl:run".into()), "计数")
                        .variant(ButtonVariant::Primary)
                        .focus(&self.bank.get("ctl.run", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.controls.clicks += 1;
                            let n = this.controls.clicks;
                            this.say(format!("已点按 {n} 次"));
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:secondary".into()), "次要按钮")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("ctl.secondary", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.say("已点按次要按钮");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:ghost".into()), "文字按钮")
                        .variant(ButtonVariant::Ghost)
                        .focus(&self.bank.get("ctl.ghost", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.say("已点按文字按钮");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:disabled".into()), "已禁用")
                        .disabled(true)
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    Button::new(ElementId::Name("showcase:ctl:error".into()), "错误提示")
                        .error(true)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.say("请检查输入的名称");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                )
                .child(
                    IconButton::with_icon(
                        ElementId::Name("showcase:ctl:icon".into()),
                        "新建",
                        IconSource::builtin(IconKind::Plus),
                    )
                    .focus(&self.bank.get("ctl.icon", cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.say("已点按新建图标");
                        cx.notify();
                    }))
                    .into_animated_element(palette, metrics, self.reduced),
                ),
        )
        .child(ui::readout(
            palette,
            metrics,
            format!("已计数 {clicks} 次。按 Tab 会跳过禁用按钮。"),
        ));

        let choices = ui::section(
            palette,
            metrics,
            "开关与选择",
            "开关和复选框可独立切换。用方向键选择间距。",
        )
        .child(
            ui::row(24.0)
                .child(ui::field(
                    palette,
                    metrics,
                    "开关",
                    Toggle::<Self>::new(
                        ElementId::Name("showcase:ctl:toggle".into()),
                        enabled,
                        &self.bank.get("ctl.toggle", cx),
                    )
                    .label("开关")
                    .on_toggle(|this, on, _, cx| {
                        this.controls.enabled = on;
                        this.say(if on {
                            "开关已打开"
                        } else {
                            "开关已关闭"
                        });
                        cx.notify();
                    })
                    .reduced_motion(self.reduced)
                    .into_element(palette, metrics, cx),
                ))
                .child(ui::field(
                    palette,
                    metrics,
                    "复选框",
                    Checkbox::<Self>::new(
                        ElementId::Name("showcase:ctl:check".into()),
                        "采集背景",
                        checked,
                        &self.bank.get("ctl.check", cx),
                    )
                    .on_toggle(|this, on, _, cx| {
                        this.controls.checked = on;
                        this.say(if on {
                            "已勾选采集背景"
                        } else {
                            "已取消采集背景"
                        });
                        cx.notify();
                    })
                    .reduced_motion(self.reduced)
                    .into_element(palette, metrics, cx),
                )),
        )
        .child(ui::field(
            palette,
            metrics,
            "间距",
            RadioGroup::<Self>::new(
                ElementId::Name("showcase:ctl:radio".into()),
                DENSITIES.iter().map(|s| s.to_string()).collect(),
                density,
                &self.bank.get("ctl.radio", cx),
            )
            .horizontal(true)
            .on_select(|this, index, _, cx| {
                this.controls.density = index;
                this.say(format!("间距 · {}", DENSITIES[index]));
                cx.notify();
            })
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        ));

        let numbers = ui::section(
            palette,
            metrics,
            "滑块与标签页",
            "方向键微调数值，Home 和 End 跳到两端。",
        )
        .child(ui::field(
            palette,
            metrics,
            "增益 · 0 至 100",
            Slider::<Self>::new(
                ElementId::Name("showcase:ctl:slider".into()),
                gain,
                0.0,
                100.0,
                &self.bank.get("ctl.slider", cx),
                gain_drag,
                |this, value, _, cx| {
                    this.controls.gain = value;
                    this.say(format!("增益 · {value:.0}"));
                    cx.notify();
                },
            )
            .step(1.0)
            .width(320.0)
            .tactile()
            .show_value(true)
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        ))
        .child(ui::field(
            palette,
            metrics,
            "联动增益 · 随窗口伸缩",
            div().w_full().child(
                Slider::<Self>::new(
                    ElementId::Name("showcase:ctl:slider:fill".into()),
                    gain,
                    0.0,
                    100.0,
                    &self.bank.get("ctl.slider.fill", cx),
                    gain_drag_fill,
                    |this, value, _, cx| {
                        this.controls.gain = value;
                        this.say(format!("增益 · {value:.0}"));
                        cx.notify();
                    },
                )
                .fill(true)
                .tactile()
                .step(1.0)
                .reduced_motion(self.reduced)
                .into_element(palette, metrics, cx),
            ),
        ))
        .child(ui::field(
            palette,
            metrics,
            "电平 · 向上调高",
            Slider::<Self>::new(
                ElementId::Name("showcase:ctl:slider:vert".into()),
                level,
                0.0,
                1.0,
                &self.bank.get("ctl.slider.vert", cx),
                level_drag,
                |this, value, _, cx| {
                    this.controls.level = value;
                    this.say(format!("电平 · {value:.2}"));
                    cx.notify();
                },
            )
            .vertical(true)
            .length(120.0)
            .step(0.01)
            .show_value(true)
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        ))
        .child(ui::field(
            palette,
            metrics,
            "标签页",
            Tabs::<Self>::new(
                ElementId::Name("showcase:ctl:tabs".into()),
                vec!["材质".into(), "运动".into(), "空间".into()],
                tab,
                &self.bank.get("ctl.tabs", cx),
                |this, index, _, cx| {
                    this.controls.tab = index;
                    this.say(format!("当前标签 · {}", ["材质", "运动", "空间"][index]));
                    cx.notify();
                },
            )
            .variant(TabsVariant::Navigation)
            .show_marker(false)
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        ));

        let text = ui::section(
            palette,
            metrics,
            "输入与搜索",
            "留空后点按“检查名称”，查看错误提示。",
        )
        .child(ui::field(palette, metrics, "名称", div().child(input)))
        .child(
            ui::row(8.0)
                .child(
                    Button::new(ElementId::Name("showcase:ctl:validate".into()), "检查名称")
                        .variant(ButtonVariant::Secondary)
                        .focus(&self.bank.get("ctl.validate", cx))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let empty = this.controls.text.trim().is_empty();
                            let input = this.controls.input.clone();
                            if empty {
                                input.update(cx, |input, cx| {
                                    input.set_error_message("名称不能为空", cx)
                                });
                                this.say("名称不能为空");
                            } else {
                                input.update(cx, |input, cx| input.set_error(false, cx));
                                this.say("名称可用");
                            }
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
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
                            this.say("名称已清空");
                            cx.notify();
                        }))
                        .into_animated_element(palette, metrics, self.reduced),
                ),
        )
        .child(ui::field(palette, metrics, "搜索", div().child(search)));

        let select = ui::section(
            palette,
            metrics,
            "下拉选择",
            "空格展开，↑ ↓ 预选，回车确认，Esc 取消。",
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
                this.controls.set_select_open(!this.controls.select_open);
                this.say(if this.controls.select_open {
                    "已展开采样来源"
                } else {
                    "已收起采样来源"
                });
                cx.notify();
            })
            .on_highlight(select_highlight, |this, index, _, cx| {
                this.controls.select_highlight = Some(index);
                cx.notify();
            })
            .on_select(|this, index, _, cx| {
                this.controls.target = Some(index);
                this.controls.set_select_open(false);
                this.say(format!("采样来源 · {}", TARGETS[index]));
                cx.notify();
            })
            .reduced_motion(self.reduced)
            .into_element(palette, metrics, cx),
        ))
        .child(ui::readout(
            palette,
            metrics,
            format!(
                "开关{} · {}采集背景 · {}间距 · 增益 {gain:.0} · {}",
                if enabled { "已开" } else { "已关" },
                if checked { "已勾选" } else { "未勾选" },
                DENSITIES[density],
                target.map(|i| TARGETS[i]).unwrap_or("未选"),
            ),
        ));

        let stacked = self.bench_width(window) < 891.;
        ui::row(16.0)
            .items_start().w_full()
            .when(stacked, |r| r.flex_col())
            .child(
                ui::column(16.0)
                    .w(px(552.0))
                    .flex_none().when(stacked, |c| c.w_full())
                    .child(self.porcelain_demo(palette, metrics, cx))
                    .child(buttons)
                    .child(choices)
                    .child(select),
            )
            .child(ui::column(16.0).flex_1().when(stacked, |c| c.flex_none().w_full()).child(numbers).child(text))
            .into_any_element()
    }
}

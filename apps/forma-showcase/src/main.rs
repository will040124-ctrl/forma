//! Forma Showcase: a native capability tour built only on the public `forma-ui`
//! API documented in `docs/library-usage.md`. Caller owns the state; the
//! library owns geometry, motion, optics and keyboard semantics.

mod controls;
mod data;
mod decks;
mod icons;
mod material;
mod motion;
mod overlay;
mod overview;
mod status;
mod ui;

use forma_ui::{ControlMetrics, ControlPalette, FocusBank};
use gpui::{
    AnyElement, Bounds, Context, ElementId, FocusHandle, Render, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, prelude::*, px, rgb,
    rgba, size,
};
use gpui_platform::application;

pub struct Page {
    pub label: &'static str,
    pub title: &'static str,
    pub note: &'static str,
}

pub const PAGES: [Page; 9] = [
    Page {
        label: "概览",
        title: "空间概览",
        note: "SpatialStage · 滚轮缩放、拖拽平移、第一次点击聚焦、第二次点击或 Enter 进入",
    },
    Page {
        label: "控件",
        title: "基础控件",
        note: "Button / Toggle / Checkbox / RadioGroup / Slider（固定·填充·竖向）/ Tabs / TextInput / SearchInput / Select",
    },
    Page {
        label: "图标",
        title: "矢量图标",
        note: "IconKind 预置集 · 自定义多边形 · SVG 字节 · 随控件的颜色与 alpha",
    },
    Page {
        label: "状态",
        title: "状态与反馈",
        note: "ProgressBar（确定·缓冲·不定态）· 静态 Skeleton · EmptyState · Toast",
    },
    Page {
        label: "数据",
        title: "数据视图",
        note: "ListControl 虚拟滚动 · Table 行选择 · Tree 展开，滚动与选中状态由调用方持有",
    },
    Page {
        label: "浮层",
        title: "浮层与焦点",
        note: "Dialog / Popover / Menu 接 OverlayState：退场动画结束后自动把焦点还给触发者",
    },
    Page {
        label: "编排",
        title: "空间编排",
        note: "DetailDeck / IdentityDeck / ElasticDeck / AdaptiveStage / ScrollDeck / TextDeck 自持时钟",
    },
    Page {
        label: "材质",
        title: "以太材质",
        note: "MaterialSurface 采样本应用自绘场景；BackdropPipeline 走隐藏—捕获—恢复的真实背板链路",
    },
    Page {
        label: "运动",
        title: "弹簧运动",
        note: "MotionPreset 五档 · MotionClock 推进调用方弹簧 · 重定向保留速度 · 减少动效直接落到目标",
    },
];

pub struct Showcase {
    pub page: usize,
    pub light: bool,
    pub transparent_desktop: bool,
    pub transparent_applied: bool,
    pub reduced: bool,
    pub bank: FocusBank,
    pub nav_focus: FocusHandle,
    pub status: String,
    pub overview: overview::OverviewState,
    pub controls: controls::ControlsState,
    pub icons: icons::IconsState,
    pub feedback: status::StatusState,
    pub data: data::DataState,
    pub overlay: overlay::OverlayPage,
    pub decks: decks::DecksState,
    pub material: material::MaterialPage,
    pub motion: motion::MotionPage,
}

impl Showcase {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            page: requested_page(),
            light: false,
            transparent_desktop: false,
            transparent_applied: false,
            reduced: cx.reduce_motion(),
            bank: FocusBank::new(),
            nav_focus: cx.focus_handle(),
            status: "点击任意控件，这里显示它的真实回调结果".to_string(),
            overview: overview::OverviewState::new(cx),
            controls: controls::ControlsState::new(cx),
            icons: icons::IconsState::new(cx),
            feedback: status::StatusState::new(cx),
            data: data::DataState::new(cx),
            overlay: overlay::OverlayPage::new(cx),
            decks: decks::DecksState::new(cx),
            material: material::MaterialPage::new(cx),
            motion: motion::MotionPage::new(cx),
        };
        this.apply_reduced(cx);
        this
    }

    pub fn palette(&self) -> ControlPalette {
        if self.light {
            ControlPalette::LIGHT
        } else {
            ControlPalette::DARK
        }
    }

    pub fn say(&mut self, message: impl Into<String>) {
        self.status = message.into();
    }

    pub fn goto(&mut self, page: usize, cx: &mut Context<Self>) {
        if page < PAGES.len() && self.page != page {
            self.page = page;
            self.say(format!("切换到 {} · {}", PAGES[page].label, PAGES[page].title));
            cx.notify();
        }
    }

    /// Entities keep their own palette copy, so a theme switch has to be pushed.
    fn apply_palette(&mut self, cx: &mut Context<Self>) {
        let palette = self.palette();
        self.overview.set_palette(palette, cx);
        self.controls.set_palette(palette, cx);
        self.decks.set_palette(palette, cx);
        self.material.set_palette(palette, cx);
        cx.notify();
    }

    fn apply_reduced(&mut self, cx: &mut Context<Self>) {
        let reduced = self.reduced;
        self.overlay.set_reduced(reduced, cx);
        self.decks.set_reduced(reduced, cx);
        self.feedback.set_reduced(reduced, cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.light = !self.light;
        self.apply_palette(cx);
        self.say(if self.light {
            "主题 · ControlPalette::LIGHT"
        } else {
            "主题 · ControlPalette::DARK"
        });
    }

    fn toggle_reduced(&mut self, cx: &mut Context<Self>) {
        self.reduced = !self.reduced;
        self.apply_reduced(cx);
        self.say(if self.reduced {
            "减少动效 · 开：弹簧直接落到目标"
        } else {
            "减少动效 · 关：恢复物理解算"
        });
    }

    fn page_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.page {
            0 => self.render_overview(window, cx),
            1 => self.render_controls(window, cx),
            2 => self.render_icons(window, cx),
            3 => self.render_status(window, cx),
            4 => self.render_data(window, cx),
            5 => self.render_overlay(window, cx),
            6 => self.render_decks(window, cx),
            7 => self.render_material(window, cx),
            _ => self.render_motion(window, cx),
        }
    }
}

impl Render for Showcase {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.transparent_applied != self.transparent_desktop {
            window.set_background_appearance(if self.transparent_desktop {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            });
            self.transparent_applied = self.transparent_desktop;
        }
        let palette = self.palette();
        let metrics = ControlMetrics::DEFAULT;

        let header = ui::row(12.0)
            .h(px(56.0))
            .flex_none()
            .px(px(22.0))
            .border_b_1()
            .border_color(if self.transparent_desktop {
                rgba(0xffffff22)
            } else {
                rgb(palette.border).into()
            })
            .child(
                ui::row(10.0)
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text))
                            .child("FORMA · 光学材质实验室"),
                    )
                    .child(ui::meta(
                        palette,
                        metrics,
                        "6 套物理光学材质同屏对比 · 鼠标滑过实时响应光学反射与薄膜干涉",
                    )),
            )
            .child(div().flex_1())
            .child(
                forma_ui::Button::new(
                    ElementId::Name("showcase:desktop".into()),
                    if self.transparent_desktop {
                        "背景：透出桌面"
                    } else {
                        "背景：艺术壁纸"
                    },
                )
                .variant(if self.transparent_desktop {
                    forma_ui::ButtonVariant::Primary
                } else {
                    forma_ui::ButtonVariant::Secondary
                })
                .focus(&self.bank.get("shell.desktop", cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.transparent_desktop = !this.transparent_desktop;
                    cx.notify();
                }))
                .into_element(palette, metrics),
            )
            .child(
                forma_ui::Button::new(
                    ElementId::Name("showcase:theme".into()),
                    if self.light { "切换深色" } else { "切换浅色" },
                )
                .variant(forma_ui::ButtonVariant::Ghost)
                .focus(&self.bank.get("shell.theme", cx))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx)))
                .into_element(palette, metrics),
            );

        let body = div()
            .id("showcase:material-lab:body")
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(self.render_material(window, cx));

        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col();
        if !self.transparent_desktop {
            root = root.bg(rgb(palette.canvas));
        }
        root.child(header).child(body)
    }
}

/// `--page=N` opens a specific page; defaults to Material Lab (7).
fn requested_page() -> usize {
    std::env::args()
        .skip_while(|arg| arg != "--page")
        .nth(1)
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|page| *page < PAGES.len())
        .unwrap_or(7)
}

fn main() {
    application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1320.0), px(860.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.0), px(640.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Forma · 光学材质实验室".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(Showcase::new),
        )
        .expect("open Forma Material Lab");
    });
}
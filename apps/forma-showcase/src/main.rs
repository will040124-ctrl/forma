//! Forma Showcase: a native capability tour built only on the public `forma-ui`
//! API documented in `docs/library-usage.md`. Caller owns the state; the
//! library owns geometry, motion, optics and keyboard semantics.

#![cfg_attr(all(windows, not(debug_assertions), not(test)), windows_subsystem = "windows")]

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
mod workbench;

use forma_ui::{ControlPalette, FocusBank};
use gpui::{
    AnyElement, Bounds, Context, FocusHandle, Render, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;

const MATERIAL_PAGE: usize = 7;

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
        title: "材质实验室",
        note: "五种材质、陶瓷控件与浮动播放栏",
    },
    Page {
        label: "运动",
        title: "弹簧运动",
        note: "MotionPreset 五档 · MotionClock 推进调用方弹簧 · 重定向保留速度 · 减少动效直接落到目标",
    },
];

pub struct Showcase {
    pub page: usize,
    bench: workbench::Bench,
    pub light: bool,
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
        let controls = workbench::requested();
        let mut this = Self {
            page: if controls { workbench::AUDIO } else { requested_page() },
            bench: workbench::Bench::new(controls),
            light: controls,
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
        if controls { this.apply_palette(cx); }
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
            self.controls.set_select_open(false);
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
        cx.notify();
    }

    fn apply_reduced(&mut self, cx: &mut Context<Self>) {
        let reduced = self.reduced;
        self.overview.set_reduced(reduced, cx);
        self.controls.set_reduced(reduced, cx);
        self.overlay.set_reduced(reduced, cx);
        self.decks.set_reduced(reduced, cx);
        self.feedback.set_reduced(reduced, cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.light = !self.light;
        self.apply_palette(cx);
        self.say(if self.light {
            "已切换至暖白"
        } else {
            "已切换至石墨"
        });
    }

    fn toggle_reduced(&mut self, cx: &mut Context<Self>) {
        self.reduced = !self.reduced;
        self.apply_reduced(cx);
        self.say(if self.reduced {
            "已开启减少动效"
        } else {
            "已恢复动效"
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
            MATERIAL_PAGE => self.render_material(window, cx),
            _ => self.render_motion(window, cx),
        }
    }
}

impl Render for Showcase {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desktop = self.page == MATERIAL_PAGE && self.material.desktop();
        if self.transparent_applied != desktop {
            window.set_background_appearance(if desktop {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            });
            self.transparent_applied = desktop;
        }

        if window.focused(cx).is_none() {
            self.nav_focus.focus(window, cx);
        }
        let mut root = div()
            .id("showcase:root")
            .track_focus(&self.nav_focus)
            .relative()
            .size_full()
            .when(!desktop, |d| d.bg(rgb(self.palette().canvas)))
            .on_key_down(|event, window, cx| {
                let key = &event.keystroke;
                let mods = &key.modifiers;
                if key.key == "tab" && !mods.alt && !mods.control && !mods.platform {
                    cx.stop_propagation();
                    window.prevent_default();
                    if mods.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
            });
        if self.page == MATERIAL_PAGE {
            root = root.child(self.render_material(window, cx));
        } else if self.bench.enabled {
            root = root.child(self.render_bench(window, cx));
        } else {
            root = root.child(
                div()
                    .id("showcase:body")
                    .size_full()
                    .overflow_y_scroll()
                    .child(self.page_body(window, cx)),
            );
        }
        if self.page == 5 {
            root = root.children(self.overlay_layer(window, cx));
        }
        root
    }
}

/// `--page N` opens a specific page. The lab is the default.
fn requested_page() -> usize {
    std::env::args()
        .skip_while(|arg| arg != "--page")
        .nth(1)
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|page| *page < PAGES.len())
        .unwrap_or(MATERIAL_PAGE)
}

fn main() {
    application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1320.0), px(860.0)), cx);
        let lab = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.0), px(640.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(if workbench::requested() { "Forma · 控件库" } else { "Forma · 光学材质实验室" }.into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(Showcase::new),
        )
        .expect("open Forma Material Lab");
        cx.on_window_closed(move |cx, id| {
            if id == lab.window_id() {
                cx.quit();
            }
        }).detach();
    });
}

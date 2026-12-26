//! One interactive catalogue of the same controls that ship in the player.
//! All tuning is local to this view. No output device, library or settings file is opened.

mod audio;
#[cfg(all(windows, test))]
mod native;
mod transport;

use crate::{MATERIAL_PAGE, PAGES, Showcase, ui};
use forma_ui::{ControlMetrics, IconKind, IconSource, TabLeading, Tabs, TabsVariant, Toggle};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, Role, Window, div, prelude::*, px, rgb,
};
use std::{cell::Cell, rc::Rc};

pub(super) const AUDIO: usize = PAGES.len();
const TRANSPORT: usize = AUDIO + 1;
const PANE: [(usize, &str, IconKind); 11] = [
    (AUDIO, "音响面板", IconKind::Sliders),
    (TRANSPORT, "播放控件", IconKind::Play),
    (1, "基础控件", IconKind::Settings),
    (4, "数据视图", IconKind::Queue),
    (5, "浮层菜单", IconKind::Layers),
    (3, "状态反馈", IconKind::WaveScan),
    (2, "矢量图标", IconKind::Compass),
    (8, "弹簧动效", IconKind::Refresh),
    (0, "空间概览", IconKind::MusicMap),
    (6, "空间编排", IconKind::Scene),
    (MATERIAL_PAGE, "材质实验室", IconKind::Appearance),
];

pub(super) fn requested() -> bool {
    std::env::args().any(|arg| arg == "--controls")
}

pub(super) struct Bench {
    pub enabled: bool,
    sound: audio::Sound,
    transport: transport::Transport,
    #[cfg(all(windows, test))]
    hits: native::HitMap,
    drag: [Rc<Cell<bool>>; 4],
}

impl Bench {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            #[cfg(all(windows, test))]
            hits: Default::default(),
            sound: audio::Sound::default(),
            transport: Default::default(),
            drag: std::array::from_fn(|_| Rc::default()),
        }
    }
}

// Use the same dimensions for pointer hit targets and layout. Even the
// spatial scenes resize their viewport instead of scaling painted pixels.
fn insets(width: f32) -> (f32, f32) {
    let t = ((width - 1060.) / 180.).clamp(0., 1.);
    (22. + 18. * t, 12. + 24. * t)
}

impl Showcase {
    pub(super) fn bench_width(&self, window: &Window) -> f32 {
        let width = f32::from(window.viewport_size().width);
        if !self.bench.enabled {
            return width;
        }
        let (padding, gap) = insets(width);
        (width - padding * 2. - gap - 176. - 24.).max(250.)
    }

    pub(super) fn open_bench(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == page || !PANE.iter().any(|&(key, ..)| key == page) {
            return;
        }
        for drag in &self.bench.drag {
            drag.set(false);
        }
        if self.page == TRANSPORT {
            self.bench.transport.leave();
        }
        self.controls.set_select_open(false);
        self.page = page;
        self.status.clear();
        if page == MATERIAL_PAGE {
            self.bank.get("mat.return", cx).focus(window, cx);
        } else {
            self.bank.get("bench.nav", cx).focus(window, cx);
        }
        cx.notify();
    }

    fn bench_sidebar(&self, selected: usize, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let tabs = Tabs::new(
            "bench:nav".into(),
            PANE.iter().map(|&(_, name, _)| name.to_owned()).collect(),
            selected,
            &self.bank.get("bench.nav", cx),
            |this: &mut Self, index, window, cx| {
                if let Some(&(page, ..)) = PANE.get(index) {
                    this.open_bench(page, window, cx);
                }
            },
        )
        .porcelain_selector()
        .leading(
            PANE.iter()
                .map(|&(_, _, kind)| Some(TabLeading::Icon(IconSource::builtin(kind))))
                .collect(),
        )
        .section_headings(vec![
            (0, "操作".into()),
            (3, "界面".into()),
            (7, "设计".into()),
        ])
        .reduced_motion(self.reduced)
        .into_element(p, ControlMetrics::DEFAULT, cx)
        .aria_label("控件分类");
        ui::column(24.)
            .flex_none()
            .w(px(176.))
            .h_full()
            .child(
                ui::row(10.)
                    .h(px(42.))
                    .pl(px(5.))
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                            .child("Forma"),
                    )
                    .child(ui::meta(p, ControlMetrics::DEFAULT, "控件库").pt(px(6.))),
            )
            .child(
                div()
                    .id("bench:nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(tabs),
            )
    }

    fn bench_header(&self, name: &'static str, cx: &mut Context<Self>) -> Div {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let theme = Tabs::new(
            "bench:theme".into(),
            vec!["暖白".into(), "石墨".into()],
            usize::from(!self.light),
            &self.bank.get("bench.theme", cx),
            |this: &mut Self, i, _, cx| {
                if this.light != (i == 0) {
                    this.toggle_theme(cx);
                }
            },
        )
        .variant(TabsVariant::Segmented)
        .key_size(72., 36.)
        .reduced_motion(self.reduced)
        .into_element(p, m, cx)
        .aria_label("界面主题");
        let motion = Toggle::<Self>::new(
            "bench:motion".into(),
            self.reduced,
            &self.bank.get("bench.motion", cx),
        )
        .label("减少动效")
        .on_toggle(|this, on, _, cx| {
            if this.reduced != on {
                this.toggle_reduced(cx);
            }
        })
        .reduced_motion(self.reduced)
        .into_element(p, m, cx);
        let header = ui::row(24.)
            .h(px(42.))
            .flex_none()
            .px(px(12.))
            .child(
                ui::heading(p, name)
                    .id("bench:title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .text_size(px(25.))
                    .font_weight(FontWeight::MEDIUM),
            )
            .child(div().flex_1())
            .child(ui::row(10.).child(ui::body(p, m, "减少动效")).child(motion))
            .child(theme);
        #[cfg(all(windows, test))]
        let header = self.bench.hits.store(header, &[(2, 12), (3, 13)]);
        header
    }

    pub(super) fn render_bench(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = PANE
            .iter()
            .position(|v| v.0 == self.page)
            .unwrap_or_default();
        let (padding, gap) = insets(f32::from(window.viewport_size().width));
        let compact =
            self.bench_width(window) < 840. || f32::from(window.viewport_size().height) < 746.;
        let sidebar = self.bench_sidebar(selected, cx);
        let header = self.bench_header(PANE[selected].1, cx);
        let audio = self.page == AUDIO || self.page == TRANSPORT;
        let body = if self.page == TRANSPORT {
            self.transport_panel(window, compact, cx).into_any_element()
        } else if audio {
            self.sound_panel(compact, cx).into_any_element()
        } else {
            self.page_body(window, cx)
        };
        let port = div()
            .id(ElementId::named_usize("bench:page", self.page))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .child(
                div()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(28.))
                    .w_full()
                    .child(body),
            );
        let content = ui::column(16.)
            .h_full()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(port)
            .when(!audio && !self.status.is_empty(), |d| {
                d.child(
                    ui::meta(self.palette(), ControlMetrics::DEFAULT, self.status.clone())
                        .px(px(14.))
                        .flex_none(),
                )
            });
        ui::row(gap)
            .size_full()
            .items_start()
            .px(px(padding))
            .pt(px(if compact { 24. } else { 36. }))
            .pb(px(20.))
            .child(sidebar)
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_demo_has_one_entry() {
        let mut ids = super::PANE.map(|(i, ..)| i);
        ids.sort_unstable();
        assert_eq!(ids, std::array::from_fn(|i| i));
    }
}

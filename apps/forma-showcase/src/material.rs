//! The material lab uses the same public controls as HiFi. The samples,
//! controls and dock read the same scene at two levels of diffusion.

mod controls;
mod landscape;
#[cfg(all(windows, test))]
mod native;

use std::{cell::Cell, rc::Rc};

use forma_ui::{
    ControlFeedback, ControlMetrics, ControlPalette, GlassBackdropFrame, GlassSheet, GlassTier,
    Icon, IconKind, SectionCard, SurfaceMaterial, SurfaceMaterialConfig,
};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, KeyDownEvent, MouseButton, Role, Stateful,
    Toggled, Window, div, prelude::*, px, rgb, rgba,
};

use crate::{Showcase, ui};

const FINISHES: [SurfaceMaterial; SurfaceMaterial::CHOICES.len()] = SurfaceMaterial::CHOICES;
const BACKGROUNDS: [&str; 3] = ["晨雾", "暮色", "桌面"];
const SAMPLE_RADIUS: f32 = 15.;

pub struct MaterialPage {
    pub selected_family: SurfaceMaterial,
    pub opacity_scale: f32,
    pub optics_intensity: f32,
    background: usize,
    scenes: [landscape::Scene; 2],
    opacity_drag: Rc<Cell<bool>>,
    optics_drag: Rc<Cell<bool>>,
    interval_drag: Rc<Cell<bool>>,
    interval: f32,
    carousel: Option<gpui::Task<()>>,
    #[cfg(all(windows, test))]
    hits: native::HitMap,
}

impl MaterialPage {
    pub fn new(cx: &mut Context<Showcase>) -> Self {
        Self {
            selected_family: SurfaceMaterial::DichroicOpal,
            opacity_scale: 1.,
            optics_intensity: 1.,
            background: 1,
            scenes: [landscape::scene(false, cx), landscape::scene(true, cx)],
            opacity_drag: Rc::default(),
            optics_drag: Rc::default(),
            interval_drag: Rc::default(),
            interval: 5.,
            carousel: None,
            #[cfg(all(windows, test))]
            hits: native::HitMap::default(),
        }
    }

    pub fn desktop(&self) -> bool {
        self.background == self.scenes.len()
    }

    fn frame(&self) -> Option<&GlassBackdropFrame> {
        self.scenes.get(self.background).map(|scene| &scene.stage)
    }

    fn diffuse(&self) -> Option<&GlassBackdropFrame> {
        self.scenes.get(self.background).map(|scene| &scene.diffuse)
    }

    fn index(&self) -> usize {
        FINISHES
            .iter()
            .position(|&m| self.selected_family == m)
            .unwrap_or(0)
    }

    fn config(&self, family: SurfaceMaterial, reduced: bool) -> SurfaceMaterialConfig {
        SurfaceMaterialConfig::new(family)
            .with_opacity_scale(self.opacity_scale)
            .with_optics_intensity(self.optics_intensity)
            .with_reduced_motion(reduced)
    }
}

#[derive(Clone, Copy)]
enum Choice {
    Finish,
    Background,
}

impl Choice {
    fn id(self, index: usize) -> String {
        match self {
            Self::Finish => format!("lab:pick:{}", FINISHES[index].id()),
            Self::Background => format!("lab:scene:{index}"),
        }
    }

    fn len(self) -> usize {
        match self {
            Self::Finish => FINISHES.len(),
            Self::Background => BACKGROUNDS.len(),
        }
    }

    fn active(self, page: &MaterialPage) -> usize {
        match self {
            Self::Finish => page.index(),
            Self::Background => page.background,
        }
    }

    fn select(self, host: &mut Showcase, index: usize, cx: &mut Context<Showcase>) {
        match self {
            Self::Finish => {
                host.material.carousel = None;
                host.material.selected_family = FINISHES[index];
            }
            Self::Background => host.material.background = index,
        }
        cx.notify();
    }
}

impl Showcase {
    // Both rows are roving radio groups, with exactly one keyboard stop per row.
    fn radio(
        &self,
        group: Choice,
        index: usize,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = index == group.active(&self.material);
        let id = group.id(index);
        let focus = self.bank.get(&id, cx).tab_stop(selected);
        let ring = self.palette().focus_ring;
        div()
            .id(ElementId::Name(id.into()))
            .relative()
            .role(Role::RadioButton)
            .aria_label(label)
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .track_focus(&focus)
            .border_1()
            .border_color(rgba(0))
            .focus_visible(move |d| d.border_color(rgb(ring)))
            .cursor_pointer()
            .block_mouse_except_scroll()
            .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
            .on_click(cx.listener(move |s, _, _, cx| group.select(s, index, cx)))
            .capture_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                let key = &event.keystroke;
                let mods = &key.modifiers;
                if mods.alt || mods.control || mods.shift || mods.platform {
                    return;
                }
                let count = group.len();
                let next = match key.key.as_str() {
                    "left" | "up" => (index + count - 1) % count,
                    "right" | "down" => (index + 1) % count,
                    "home" => 0,
                    "end" => count - 1,
                    "space" | "enter" => index,
                    _ => return,
                };
                cx.stop_propagation();
                w.prevent_default();
                if !event.is_held {
                    group.select(s, next, cx);
                    s.bank.get(group.id(next), cx).focus(w, cx);
                }
            }))
    }

    fn samples(&self, p: ControlPalette, height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut row = div().w_full().flex_none().flex().gap(px(10.));
        for (index, family) in FINISHES.into_iter().enumerate() {
            let chosen = family == self.material.selected_family;
            let sample = GlassSheet::new(
                ElementId::Name(format!("lab:mat:{}", family.id()).into()),
                GlassTier::Card,
            )
            .material_config(self.material.config(family, self.reduced))
            .backdrop(self.material.frame())
            .radius(SAMPLE_RADIUS)
            .reduced_motion(self.reduced);
            let swatch = div().w_full().h(px(height));
            let caption = ui::row(4.)
                .pl(px(19.))
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(rgb(if chosen { p.text } else { p.glass_text_muted() }))
                .font_weight(FontWeight::MEDIUM)
                .child(family.name_zh())
                .child(div().size(px(15.)).when(chosen, |d| {
                    d.child(Icon::builtin(IconKind::Check, 15., p.accent).into_element())
                }));
            row = row.child(
                self.radio(Choice::Finish, index, family.name_zh(), cx)
                    .flex_1()
                    .min_w_0()
                    .rounded(px(SAMPLE_RADIUS + 4.))
                    .p(px(3.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .sample_feedback(p, chosen, self.reduced, swatch, sample)
                    .child(caption),
            );
        }
        #[cfg(all(windows, test))]
        let row = self.material.hits.measure(row);
        row.id("lab:materials")
            .role(Role::RadioGroup)
            .aria_label("材质")
    }

    pub fn render_material(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette();
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 72.).clamp(840., 1096.);
        let scale = ((f32::from(viewport.height) - 640.) / 220.).clamp(0., 1.);
        let padding = 24. + 10. * scale;
        let gap = 20. + 10. * scale;
        let sample_height = 108. + 52. * scale;
        let panel = GlassSheet::new("lab:panel".into(), GlassTier::Sheet)
            .material_config(
                self.material
                    .config(self.material.selected_family, self.reduced)
                    .with_readability(0.91),
            )
            .radius(25.)
            .backdrop(self.material.diffuse())
            .reduced_motion(self.reduced);
        let surface = SectionCard::new("lab:surface".into(), "")
            .sheet(panel)
            .row(self.lab_header(p, cx))
            .row(self.samples(p, sample_height, cx))
            .row(self.lab_console(p, width - 2. * padding, cx))
            .into_element(p, ControlMetrics::DEFAULT)
            .aria_label("材质实验室")
            .w(px(width))
            .flex_none()
            .gap(px(gap))
            .p(px(padding));
        let field = div()
            .id("showcase:material-lab:body")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .child(
                ui::column(gap + 6.)
                    .w_full()
                    .h_full()
                    .min_h(px(554.))
                    .items_center()
                    .justify_center()
                    .child(surface)
                    .child(div().w(px(width)).flex_none().child(self.lab_dock(p, cx))),
            );
        div()
            .relative()
            .size_full()
            .children(self.material.frame().map(landscape::background))
            .child(field)
            .into_any_element()
    }
}

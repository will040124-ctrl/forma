use forma_gpui::GlassBackdropFrame;
use forma_material::{GlassTier, SurfaceMaterial, SurfaceMaterialConfig};
use forma_theme::ControlPalette;
use gpui::{
    AnimationExt, AnyElement, Bounds, DefiniteLength, ElementId, Length, Pixels, Role,
    SpringAnimation, SpringConfig, div, prelude::*, px, rgb, rgba,
};

use crate::{
    GlassSheet,
    support::{spring_playback, sub_id},
};

pub struct FloatingDock {
    id: ElementId,
    identity: AnyElement,
    transport: AnyElement,
    tools: AnyElement,
    backdrop: Option<GlassBackdropFrame>,
    stage: Option<Bounds<Pixels>>,
    material: Option<SurfaceMaterialConfig>,
    collapsed: bool,
    reduced_motion: bool,
    progress: f32,
}

impl FloatingDock {
    pub fn new(
        id: ElementId,
        identity: impl IntoElement,
        transport: impl IntoElement,
        tools: impl IntoElement,
    ) -> Self {
        Self {
            id,
            identity: identity.into_any_element(),
            transport: transport.into_any_element(),
            tools: tools.into_any_element(),
            backdrop: None,
            stage: None,
            material: None,
            collapsed: false,
            reduced_motion: false,
            progress: 0.0,
        }
    }

    pub fn material(mut self, material: SurfaceMaterial) -> Self {
        self.material = Some(SurfaceMaterialConfig::new(material));
        self
    }

    pub fn material_config(mut self, config: SurfaceMaterialConfig) -> Self {
        self.material = Some(config);
        self
    }

    pub fn backdrop(mut self, backdrop: Option<&GlassBackdropFrame>) -> Self {
        self.backdrop = backdrop.cloned();
        self
    }

    pub fn stage_bounds(mut self, bounds: Bounds<Pixels>) -> Self {
        self.stage = Some(bounds);
        self
    }

    pub fn idle_collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    pub fn into_element(self, palette: ControlPalette) -> impl IntoElement {
        let id = self.id;
        let collapsed = self.collapsed;
        let playback = spring_playback(self.reduced_motion);
        let mut plate = GlassSheet::new(sub_id(&id, "plate"), GlassTier::Dock)
            .label("播放控制")
            .animate(false)
            .padding(9.0)
            .backdrop(self.backdrop.as_ref());
        if let Some(material) = self.material {
            plate = plate.material_config(material);
        }
        if let Some(stage) = self.stage {
            plate = plate.stage_bounds(stage);
        }

        let mut controls = div()
            .flex()
            .items_center()
            .gap(px(14.0))
            .w_full()
            .min_h(px(53.0));
        if !collapsed {
            controls = controls
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w_0()
                        .child(self.identity),
                )
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .min_w_0()
                        .flex_1()
                        .child(self.transport),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .items_center()
                        .min_w_0()
                        .flex_1()
                        .child(self.tools),
                );
        }
        let shell = div()
            .relative()
            .w_full()
            .max_w(px(920.0))
            .child(plate.into_element(controls, palette))
            .with_spring(
                sub_id(&id, "hide"),
                SpringAnimation::new(SpringConfig::new(310.0, 29.0, 1.0))
                    .to(if collapsed { 1.0 } else { 0.0 })
                    .playback(playback),
                |shell, value| {
                    shell
                        .top(px(56.0 * value))
                        .opacity((1.0 - value).clamp(0.0, 1.0))
                },
            );
        let mut root = div()
            .id(id.clone())
            .role(Role::Toolbar)
            .aria_label("播控栏")
            .relative()
            .w_full()
            .flex()
            .justify_center()
            .px(px(12.0))
            .child(shell);
        if collapsed {
            let line = div()
                .w(px(150.0))
                .h(px(2.5))
                .rounded_full()
                .bg(rgba(palette.elevation().well_hover))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(palette.accent))
                        .w(Length::Definite(DefiniteLength::Fraction(self.progress))),
                );
            let line = line.opacity(0.88).into_any_element();
            root = root.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(-18.0))
                    .flex()
                    .justify_center()
                    .child(line),
            );
        }
        root
    }
}

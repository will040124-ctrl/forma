use std::rc::Rc;

use forma_gpui::{
    GlassBackdropFrame, MaterialSurface, paint_glass_plate, paint_glass_region,
    paint_surface_material, paint_surface_material_region,
};
use forma_material::{
    GlassTier, InteractionSpecs, MaterialSpec, SurfaceMaterial, SurfaceMaterialConfig,
};
use forma_theme::{ControlMetrics, ControlPalette, RadiusScale};
use gpui::{
    AnimationExt, AnyElement, Bounds, Context, ElementId, Entity, FocusHandle, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Render, Role, SpringAnimation, SpringConfig, Window,
    canvas, div, point, prelude::*, px, rgb, rgba, size,
};

use crate::support::{spring_playback, sub_id};

pub struct GlassSheet {
    id: ElementId,
    tier: GlassTier,
    material: Option<SurfaceMaterialConfig>,
    frame: Option<GlassBackdropFrame>,
    stage: Option<Bounds<Pixels>>,
    padding: f32,
    radius: f32,
    open: bool,
    motion: bool,
    reduced_motion: bool,
    label: String,
}

impl GlassSheet {
    pub fn new(id: ElementId, tier: GlassTier) -> Self {
        let radius = match tier {
            GlassTier::UltraThin => RadiusScale::PILL,
            GlassTier::Dock => RadiusScale::DOCK,
            GlassTier::Sheet | GlassTier::Popover => RadiusScale::SHEET,
            GlassTier::Card => RadiusScale::TILE,
        };
        Self {
            id,
            tier,
            material: None,
            frame: None,
            stage: None,
            padding: 12.0,
            radius,
            open: true,
            motion: true,
            reduced_motion: false,
            label: String::new(),
        }
    }

    /// Opt into one of Forma's physical optical material families.
    pub fn material(mut self, material: SurfaceMaterial) -> Self {
        self.material = Some(SurfaceMaterialConfig::new(material));
        self
    }

    /// Opt into a tuned physical optical material configuration.
    pub fn material_config(mut self, config: SurfaceMaterialConfig) -> Self {
        self.material = Some(config);
        self
    }

    pub fn backdrop(mut self, frame: Option<&GlassBackdropFrame>) -> Self {
        self.frame = frame.cloned();
        self
    }

    pub fn stage_bounds(mut self, bounds: Bounds<Pixels>) -> Self {
        self.stage = Some(bounds);
        self
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius.max(0.0);
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn animate(mut self, animate: bool) -> Self {
        self.motion = animate;
        self
    }

    pub fn reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced_motion = reduced;
        self
    }

    /// Keep refraction, the contact patch and the two bevels synchronized
    /// with the depth measured for the whole choice (including its caption).
    pub(crate) fn paint_sample(
        self,
        window: &mut Window,
        bounds: Bounds<Pixels>,
        palette: ControlPalette,
        response: crate::feedback::Response,
    ) {
        let material = self.material.unwrap_or_default();
        let config = material
            .with_reduced_motion(material.reduced_motion || self.reduced_motion || response.reduced)
            .with_sample(response.choice_depth, response.hover);
        if let Some(stage) = self.stage {
            paint_surface_material_region(window, bounds, stage, self.radius, config, palette, self.frame.as_ref());
        } else {
            paint_surface_material(window, bounds, self.radius, config, palette, self.frame.as_ref());
        }
    }

    /// Preserve contrast at the letters without raising the glass opacity.
    /// A real desktop can be the opposite of the app's current theme.
    pub fn ink_shadow(
        config: SurfaceMaterialConfig,
        palette: ControlPalette,
        sampled: bool,
    ) -> Option<gpui::Hsla> {
        config.glass?;
        let coverage = ((0.65 - config.body_opacity?) / 0.43).clamp(0., 1.);
        let strength = coverage * if sampled { 0.19 } else { 0.34 };
        let tint = if palette.is_dark() { 0x090d15 } else { 0xfffefa };
        (strength > 0.).then(|| gpui::Hsla::from(rgb(tint)).opacity(strength))
    }

    /// Paint under an existing panel whose shell already owns layout and motion.
    pub fn background(self, palette: ControlPalette) -> impl IntoElement {
        let material = self.material;
        let reduced = self.reduced_motion;
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                if let Some(config) = material {
                    let config = config.with_reduced_motion(reduced || config.reduced_motion || cx.reduce_motion());
                    if let Some(stage) = self.stage {
                        paint_surface_material_region(
                            window,
                            bounds,
                            stage,
                            self.radius,
                            config,
                            palette,
                            self.frame.as_ref(),
                        );
                    } else {
                        paint_surface_material(
                            window,
                            bounds,
                            self.radius,
                            config,
                            palette,
                            self.frame.as_ref(),
                        );
                    }
                } else if let Some(stage) = self.stage {
                    paint_glass_region(window, bounds, stage, self.radius, self.tier, palette, self.frame.as_ref());
                } else {
                    paint_glass_plate(window, bounds, self.radius, self.tier, palette, self.frame.as_ref());
                }
            },
        ).absolute().inset_0()
    }

    pub fn into_element(
        self,
        content: impl IntoElement,
        palette: ControlPalette,
    ) -> impl IntoElement {
        let id = self.id;
        let tier = self.tier;
        let material = self.material;
        let reduced = self.reduced_motion;
        let radius = self.radius;
        let frame = self.frame;
        let stage = self.stage;
        let content = content.into_any_element();
        div()
            .id(id.clone())
            .relative()
            .w_full()
            .role(Role::Group)
            .aria_label(self.label)
            .text_color(rgb(palette.text))
            .when_some(
                material.and_then(|config| Self::ink_shadow(config, palette, frame.is_some())),
                |mut pane, ink| {
                    pane.text_style().glyph_shadow = Some(ink);
                    pane
                },
            )
            .child(
                div().relative().w_full().p(px(self.padding)).with_spring(
                    sub_id(&id, "phase"),
                    SpringAnimation::new(SpringConfig::new(360.0, 30.0, 1.0))
                        .to(if self.open { 1.0 } else { 0.0 })
                        .from(0.0)
                        .with_epsilon(0.002)
                        .playback(spring_playback(self.reduced_motion || !self.motion)),
                    move |body, progress| {
                        let phase = progress.clamp(0.0, 1.0);
                        body.top(px(10.0 * (1.0 - phase)))
                            .opacity(phase)
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, (), window, cx| {
                                        let inset = (1.0 - phase) * 0.02;
                                        let dx = bounds.size.width * inset;
                                        let dy = bounds.size.height * inset;
                                        let bounds = Bounds {
                                            origin: bounds.origin + point(dx, dy),
                                            size: size(
                                                bounds.size.width - dx * 2.0,
                                                bounds.size.height - dy * 2.0,
                                            ),
                                        };
                                        if let Some(config) = material {
                                            let config = config.with_reduced_motion(
                                                reduced || config.reduced_motion || cx.reduce_motion());
                                            if let Some(stage) = stage {
                                                paint_surface_material_region(
                                                    window,
                                                    bounds,
                                                    stage,
                                                    radius,
                                                    config,
                                                    palette,
                                                    frame.as_ref(),
                                                );
                                            } else {
                                                paint_surface_material(
                                                    window,
                                                    bounds,
                                                    radius,
                                                    config,
                                                    palette,
                                                    frame.as_ref(),
                                                );
                                            }
                                        } else if let Some(stage) = stage {
                                            paint_glass_region(
                                                window,
                                                bounds,
                                                stage,
                                                radius,
                                                tier,
                                                palette,
                                                frame.as_ref(),
                                            );
                                        } else {
                                            paint_glass_plate(
                                                window,
                                                bounds,
                                                radius,
                                                tier,
                                                palette,
                                                frame.as_ref(),
                                            );
                                        }
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            )
                            .child(content)
                    },
                ),
            )
    }
}

/// Material-backed floating panel with hover/press optical states and a spring
/// lift. The caller owns the `MaterialSurface` (scene + rect) and the content;
/// the surface only changes optical targets on interaction.
pub struct FloatingSurface {
    id: ElementId,
    width: f32,
    height: f32,
    padding: f32,
    focus: FocusHandle,
    palette: ControlPalette,
    material: Entity<MaterialSurface>,
    base: MaterialSpec,
    hover: MaterialSpec,
    press: MaterialSpec,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_spec: Option<MaterialSpec>,
    reduced_motion: bool,
    content: Option<Rc<dyn Fn() -> AnyElement>>,
}

impl FloatingSurface {
    pub fn new(
        id: ElementId,
        width: f32,
        height: f32,
        material: Entity<MaterialSurface>,
        base: MaterialSpec,
        hover: MaterialSpec,
        press: MaterialSpec,
        focus: &FocusHandle,
        palette: ControlPalette,
        cx: &mut Context<Self>,
    ) -> Self {
        let surface = Self {
            id,
            width: width.max(1.0),
            height: height.max(1.0),
            padding: 16.0,
            focus: focus.clone(),
            palette,
            material: material.clone(),
            base,
            hover,
            press,
            hovered: false,
            pressed: false,
            focused: false,
            focus_spec: None,
            reduced_motion: false,
            content: None,
        };
        material.update(cx, |material, cx| material.set_spec(base, cx));
        surface
    }

    pub fn from_interaction(
        id: ElementId,
        width: f32,
        height: f32,
        material: Entity<MaterialSurface>,
        specs: InteractionSpecs,
        focus: &FocusHandle,
        palette: ControlPalette,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut surface = Self::new(
            id,
            width,
            height,
            material,
            specs.idle,
            specs.hover,
            specs.press,
            focus,
            palette,
            cx,
        );
        surface.focus_spec = Some(specs.focus);
        surface
    }

    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = padding.max(0.0);
        self
    }

    /// Content factory. It is called on every render, so hover/press updates
    /// never consume the caller's children.
    pub fn content(mut self, content: impl Fn() -> AnyElement + 'static) -> Self {
        self.content = Some(Rc::new(content));
        self
    }

    pub fn set_palette(&mut self, palette: ControlPalette, cx: &mut Context<Self>) {
        self.palette = palette;
        cx.notify();
    }

    pub fn set_reduced_motion(&mut self, reduced: bool, cx: &mut Context<Self>) {
        self.reduced_motion = reduced;
        self.material
            .update(cx, |material, _| material.set_reduced_motion(reduced));
    }

    fn target_spec(&self) -> MaterialSpec {
        if self.pressed {
            self.press
        } else if self.focused {
            self.focus_spec.unwrap_or(self.hover)
        } else if self.hovered {
            self.hover
        } else {
            self.base
        }
    }

    fn animate_to_target(&mut self, cx: &mut Context<Self>) {
        let spec = self.target_spec();
        self.material
            .update(cx, |material, cx| material.animate_spec(spec, cx));
        cx.notify();
    }
}

impl Render for FloatingSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        if focused != self.focused {
            self.focused = focused;
            let spec = self.target_spec();
            self.material
                .update(cx, |material, cx| material.animate_spec(spec, cx));
        }
        let palette = self.palette;
        let metrics = ControlMetrics::DEFAULT;
        let material = self.material.clone();
        let lift_target = if self.pressed {
            1.0
        } else if self.hovered {
            2.0
        } else {
            0.0
        };
        let mut panel = div()
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .rounded(px(metrics.card_radius))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(move |style| style.border_color(rgb(palette.focus_ring)))
            .track_focus(&self.focus)
            .cursor_pointer()
            .id(sub_id(&self.id, "panel"))
            .role(Role::Group)
            .aria_label("材质浮层")
            .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                if this.hovered != *hovered {
                    this.hovered = *hovered;
                    this.animate_to_target(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    if !this.pressed {
                        this.pressed = true;
                        this.animate_to_target(cx);
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                    if this.pressed {
                        this.pressed = false;
                        this.animate_to_target(cx);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                    if this.pressed {
                        this.pressed = false;
                        this.animate_to_target(cx);
                    }
                }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .child(material),
            );

        let mut content = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(self.padding))
            .size_full();
        if let Some(content_factory) = &self.content {
            content = content.child(content_factory());
        }
        panel = panel.child(content);

        let lift = panel.with_spring(
            sub_id(&self.id, "lift"),
            SpringAnimation::new(SpringConfig::new(420.0, 34.0, 1.0))
                .to(lift_target)
                .with_epsilon(0.15),
            move |panel: gpui::Stateful<gpui::Div>, lift: f32| panel.top(px(-lift)),
        );

        div()
            .relative()
            .w(px(self.width))
            .h(px(self.height))
            .child(lift)
    }
}

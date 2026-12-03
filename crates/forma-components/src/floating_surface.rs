use std::rc::Rc;

use forma_gpui::MaterialSurface;
use forma_material::{InteractionSpecs, MaterialSpec};
use forma_theme::{ControlMetrics, ControlPalette};
use gpui::{
    AnimationExt, AnyElement, Context, ElementId, Entity, FocusHandle, MouseButton, MouseDownEvent,
    MouseUpEvent, Render, Role, SpringAnimation, SpringConfig, Window, div, prelude::*, px, rgb, rgba,
};

use crate::support::sub_id;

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
            .on_hover(cx.listener(
                move |this, hovered: &bool, _window, cx| {
                    if this.hovered != *hovered {
                        this.hovered = *hovered;
                        this.animate_to_target(cx);
                    }
                },
            ))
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

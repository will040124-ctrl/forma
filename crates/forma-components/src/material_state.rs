use forma_gpui::MaterialSurface;
use forma_material::{InteractionSpecs, MaterialSpec};
use gpui::{AnyElement, App, Context, Entity, div, prelude::*, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialSurfaceState {
    Idle,
    Hover,
    Press,
    Focus,
}

/// Shared handle for a material-backed floating layer and its optical states.
/// Components animate the surface through this handle on hover/press/focus.
#[derive(Clone)]
pub struct MaterialState {
    entity: Entity<MaterialSurface>,
    specs: InteractionSpecs,
    opacity: f32,
}

impl MaterialState {
    pub fn new(entity: Entity<MaterialSurface>, specs: InteractionSpecs) -> Self {
        Self {
            entity,
            specs,
            opacity: 1.0,
        }
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    pub fn entity(&self) -> Entity<MaterialSurface> {
        self.entity.clone()
    }

    /// Geometry exponent of the backing surface. Spatial items must match it
    /// so the material mask and the item outline share one shape.
    pub fn exponent(&self, cx: &App) -> f32 {
        self.entity.read(cx).exponent()
    }

    pub fn opacity_value(&self) -> f32 {
        self.opacity
    }

    pub fn spec(&self, state: MaterialSurfaceState) -> MaterialSpec {
        match state {
            MaterialSurfaceState::Idle => self.specs.idle,
            MaterialSurfaceState::Hover => self.specs.hover,
            MaterialSurfaceState::Press => self.specs.press,
            MaterialSurfaceState::Focus => self.specs.focus,
        }
    }

    /// Absolute background layer for a floating panel.
    pub fn layer(&self, _radius: f32) -> AnyElement {
        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .opacity(self.opacity)
            .child(self.entity.clone())
            .into_any_element()
    }

    pub fn animate_app(&self, state: MaterialSurfaceState, cx: &mut App) {
        let quality = self.entity.read(cx).spec().quality;
        let spec = MaterialSpec::new(self.spec(state).params, quality);
        self.entity
            .update(cx, |material, cx| material.animate_spec(spec, cx));
    }

    /// Animates to the state while preserving the material's current quality.
    pub fn animate<T: 'static>(&self, state: MaterialSurfaceState, cx: &mut Context<T>) {
        let quality = self.entity.read(cx).spec().quality;
        let spec = MaterialSpec::new(self.spec(state).params, quality);
        self.entity
            .update(cx, |material, cx| material.animate_spec(spec, cx));
    }
}

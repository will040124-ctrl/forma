use std::{collections::HashMap, time::Duration};

use forma_material::{InteractionSpecs, MaterialSpec, SurfaceRect};
use gpui::{AppContext, Context, Window};

use forma_gpui::Backdrop;

use crate::material_state::MaterialState;

struct CacheEntry {
    generation: u64,
    rect: SurfaceRect,
    spec: MaterialSpec,
    exponent: f32,
    specs: InteractionSpecs,
    state: MaterialState,
}

/// Hide-capture-show controller for backdrop-sampling glass.
///
/// The app renders glass only while [`glass_visible`](Self::glass_visible) is
/// true. `request_capture` hides glass, waits one frame, captures the clean
/// scene, then restores glass and invalidates cached materials.
pub struct BackdropPipeline {
    backdrop: Option<Backdrop>,
    generation: u64,
    glass_visible: bool,
    capturing: bool,
    cpu_only: bool,
    cache: HashMap<u64, CacheEntry>,
}

impl BackdropPipeline {
    pub fn new() -> Self {
        Self {
            backdrop: None,
            generation: 0,
            glass_visible: true,
            capturing: false,
            cpu_only: false,
            cache: HashMap::new(),
        }
    }

    pub fn glass_visible(&self) -> bool {
        self.glass_visible
    }

    pub fn with_cpu_only(mut self) -> Self {
        self.cpu_only = true;
        self
    }

    pub fn is_capturing(&self) -> bool {
        self.capturing
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn backdrop(&self) -> Option<&Backdrop> {
        self.backdrop.as_ref()
    }

    /// Requests a clean-frame capture. Callers must skip rendering glass while
    /// `glass_visible()` is false; the pipeline restores it after capture.
    pub fn request_capture(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.capturing {
            return;
        }
        self.capturing = true;
        self.glass_visible = false;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(64))
                .await;
            this.update_in(cx, |this, window, cx| {
                if let Ok(backdrop) = Backdrop::capture(window) {
                    this.backdrop = Some(backdrop);
                    this.generation = this.generation.wrapping_add(1);
                    this.cache.clear();
                }
                this.glass_visible = true;
                this.capturing = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Returns a cached material for a floating slot, sampling the captured
    /// backdrop at the slot's logical window rect. `None` until the first
    /// capture completes.
    pub fn material_state(
        &mut self,
        slot: u64,
        rect: SurfaceRect,
        spec: MaterialSpec,
        exponent: f32,
        specs: InteractionSpecs,
        cx: &mut Context<Self>,
    ) -> Option<MaterialState> {
        let backdrop = self.backdrop.as_ref()?;
        if let Some(entry) = self.cache.get(&slot) {
            if entry.generation == self.generation
                && entry.rect == rect
                && entry.spec == spec
                && (entry.exponent - exponent).abs() < 0.001
                && entry.specs == specs
            {
                return Some(entry.state.clone());
            }
        }
        let data = backdrop.material_surface(rect, spec, exponent)?;
        let surface = cx.new(|cx| {
            cx.on_release(|surface: &mut forma_gpui::MaterialSurface, app| {
                if let Some(image) = surface.image() {
                    app.drop_image(image, None);
                }
            }).detach();
            let surface = data.into_surface();
            if self.cpu_only { surface.with_cpu_only() } else { surface }
        });
        let state = MaterialState::new(surface, specs);
        self.cache.insert(
            slot,
            CacheEntry {
                generation: self.generation,
                rect,
                spec,
                exponent,
                specs,
                state: state.clone(),
            },
        );
        Some(state)
    }

    /// Drops cached surfaces without discarding the current backdrop.
    pub fn invalidate(&mut self) {
        self.cache.clear();
    }

    pub fn clear(&mut self) {
        self.backdrop = None;
        self.cache.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

impl Default for BackdropPipeline {
    fn default() -> Self {
        Self::new()
    }
}

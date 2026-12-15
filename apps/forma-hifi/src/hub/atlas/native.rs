//! Direct rendering in the same target as the other GPUI canvas layers.
use super::{Sheet, chart::View};
use forma_gpu::atlas::{AtlasParams, AtlasPass};
use gpui::{Bounds, DirectXSurface, PaintSurface, Pixels, ScaledPixels, Window};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

#[derive(Default)]
pub(super) struct Renderer {
    pipeline: RefCell<Option<AtlasPass>>,
    pub failed: Cell<bool>,
    #[cfg(test)]
    pub draws: Cell<usize>,
}

struct Pass {
    renderer: Rc<Renderer>,
    params: AtlasParams,
}
impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MusicAtlas")
    }
}

fn rect(r: Bounds<ScaledPixels>) -> [f32; 4] {
    [r.origin.x.0, r.origin.y.0, r.size.width.0, r.size.height.0]
}
impl DirectXSurface for Pass {
    fn draw(
        &self,
        d: &ID3D11Device,
        c: &ID3D11DeviceContext,
        target: [u32; 2],
        surface: &PaintSurface,
    ) {
        let mut params = self.params;
        params.rect = rect(surface.bounds);
        params.crop = rect(surface.content_mask.bounds);
        params.screen[..3].copy_from_slice(&[target[0] as f32, target[1] as f32, surface.opacity]);
        if params.rect[2] < 1. || params.rect[3] < 1. || surface.opacity <= 0.001 {
            return;
        }
        let mut pipeline = self.renderer.pipeline.borrow_mut();
        if pipeline.as_ref().is_none_or(|p| !p.belongs_to(d)) {
            *pipeline = AtlasPass::new(d);
        }
        if let Some(p) = pipeline.as_ref() {
            p.draw(c, &params);
            #[cfg(test)]
            self.renderer.draws.set(self.renderer.draws.get() + 1);
        } else {
            self.renderer.failed.set(true);
        }
    }
}

impl Renderer {
    pub fn paint(
        self: &Rc<Self>,
        win: &mut Window,
        area: Bounds<Pixels>,
        sheet: &Sheet,
        v: View,
        detail: [f32; 4],
        radius: f32,
        hover: [f32; 8],
    ) {
        if self.failed.get() {
            return;
        }
        if self.pipeline.borrow().is_none() {
            // Ensure a failed device initialization schedules the fallback.
            win.request_animation_frame();
        }
        let shore = &sheet.coast;
        let mut tones = shore.tones;
        for (tone, strength) in tones.iter_mut().zip(hover) {
            tone[3] = strength;
        }
        let params = AtlasParams {
            screen: [0., 0., 0., radius * win.scale_factor()],
            camera: [v.center[0], v.center[1], v.zoom, shore.count as f32],
            regions: shore.regions,
            tones,
            hills: shore.hills,
            detail,
            ..Default::default()
        };
        win.paint_directx_surface(
            area,
            Rc::new(Pass {
                renderer: self.clone(),
                params,
            }),
        );
    }
}

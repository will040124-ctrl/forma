use std::{
    sync::Arc,
    time::Instant,
};

use gpui::{Context, Corners, Render, RenderImage, Window, canvas, prelude::*, px};
use forma_core::color::{LinearRgba, srgb_u8_to_linear};
use forma_material::{
    AetherParams, AetherRenderer, MaterialCache, MaterialKey, MaterialSpec, SurfaceRect,
    blend_params,
};
use forma_motion::{MotionPreset, MotionValue};

fn raster_to_image(
    rgba: &[u8],
    width: usize,
    height: usize,
    inset: usize,
    card_base: Option<(LinearRgba, f32)>,
) -> Arc<RenderImage> {
    let inset = inset.min(width.saturating_sub(1) / 2).min(height.saturating_sub(1) / 2);
    let (inner_width, inner_height) = (width - 2 * inset, height - 2 * inset);
    let mut bgra = Vec::with_capacity(inner_width * inner_height * 4);
    for row in rgba.chunks_exact(width * 4).skip(inset).take(inner_height) {
        for c in row[inset * 4..(inset + inner_width) * 4].chunks_exact(4) {
            let [r, g, b, a] = if let Some((base, mix)) = card_base {
                let light = LinearRgba::new(
                    srgb_u8_to_linear(c[0]),
                    srgb_u8_to_linear(c[1]),
                    srgb_u8_to_linear(c[2]),
                    1.0,
                );
                base.lerp(light, mix * (c[3] as f32 / 255.0)).to_srgb8()
            } else {
                [c[0], c[1], c[2], c[3]]
            };
            bgra.extend_from_slice(&[b, g, r, a]);
        }
    }
    let buffer = image::RgbaImage::from_raw(inner_width as u32, inner_height as u32, bgra)
        .expect("material layer size mismatch");
    let frame = image::Frame::new(buffer);
    let frames: smallvec::SmallVec<[image::Frame; 1]> = vec![frame].into();
    Arc::new(RenderImage::new(frames))
}

/// Bakes an opaque card texture on the calling thread without opening a
/// second graphics device. Small static materials can run this on a worker
/// and keep only the returned image.
pub fn bake_card_material(
    scene: &[u8],
    width: usize,
    height: usize,
    spec: MaterialSpec,
    inset: usize,
    background: u32,
    mix: f32,
) -> Arc<RenderImage> {
    let mut renderer = AetherRenderer::new(width, height, scene);
    let rect = SurfaceRect::new(0.0, 0.0, width as f32, height as f32);
    let (w, h, output) = renderer.render(rect, 16.0, &spec.params, spec.quality);
    let background = LinearRgba::from_srgb_hex(background, 1.0);
    raster_to_image(output, w, h, inset, Some((background, mix.clamp(0.0, 1.0))))
}

/// Paints a baked material using the assigned card bounds, independent of the
/// source image's intrinsic layout size.
pub fn baked_card_element(
    image: Arc<RenderImage>,
    width: f32,
    height: f32,
    radius: f32,
) -> impl gpui::IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let _ = window.paint_image(bounds, bounds, Corners::all(px(radius)), image, 0, false);
        },
    )
    .w(px(width))
    .h(px(height))
}

struct BlendState {
    from: AetherParams,
    to: MaterialSpec,
    progress: MotionValue,
    last: Instant,
}

/// Stateful Aether material surface.
///
/// Owns a scene (Forma-controlled RGBA), cache and an optional material
/// transition. The optics run on the GPU when a wgpu adapter is available and
/// fall back to the CPU renderer otherwise. Results are read back into RGBA8
/// for GPUI; this is not an injection into GPUI's internal render pass.
pub struct MaterialSurface {
    scene: Vec<u8>,
    scene_width: usize,
    scene_height: usize,
    renderer: AetherRenderer,
    spec: MaterialSpec,
    exponent: f32,
    rect: SurfaceRect,
    cache: MaterialCache,
    key: Option<MaterialKey>,
    image: Option<Arc<RenderImage>>,
    dirty: bool,
    blend: Option<BlendState>,
    reduced: bool,
    image_corner_radius: f32,
    image_texture_inset: usize,
    card_base: Option<(LinearRgba, f32)>,
    allow_gpu: bool,
}

impl MaterialSurface {
    pub fn new(
        scene: Vec<u8>,
        scene_width: usize,
        scene_height: usize,
        spec: MaterialSpec,
        exponent: f32,
        rect: SurfaceRect,
    ) -> Self {
        let renderer = AetherRenderer::new(scene_width, scene_height, &scene);
        Self {
            scene,
            scene_width,
            scene_height,
            renderer,
            spec,
            exponent,
            rect,
            cache: MaterialCache::new(8),
            key: None,
            image: None,
            dirty: true,
            blend: None,
            reduced: false,
            image_corner_radius: 0.0,
            image_texture_inset: 0,
            card_base: None,
            allow_gpu: true,
        }
    }

    pub fn image(&self) -> Option<Arc<RenderImage>> {
        self.image.clone()
    }

    /// Clips the composited image at the display size, independently of its
    /// optical mask and raster resolution.
    pub fn with_image_corner_radius(mut self, radius: f32) -> Self {
        self.image_corner_radius = radius.max(0.0);
        self
    }

    /// Displays the interior of an overscanned material texture. This lets the
    /// image's display clip supply the edge of a card without a second contour
    /// from the underlying optical mask.
    pub fn with_image_texture_inset(mut self, inset: usize) -> Self {
        self.image_texture_inset = inset;
        self.dirty = true;
        self.image = None;
        self
    }

    /// Composites the material over a theme color in linear light. The result
    /// is one opaque card image whose visible shape comes from the display clip.
    pub fn with_card_base(mut self, rgb: u32, material_mix: f32) -> Self {
        self.card_base = Some((LinearRgba::from_srgb_hex(rgb, 1.0), material_mix.clamp(0.0, 1.0)));
        self.dirty = true;
        self.image = None;
        self
    }

    pub fn with_cpu_only(mut self) -> Self {
        self.allow_gpu = false;
        self
    }

    pub fn spec(&self) -> MaterialSpec {
        self.spec
    }

    pub fn exponent(&self) -> f32 {
        self.exponent
    }

    pub fn set_scene(&mut self, scene: Vec<u8>, width: usize, height: usize) {
        self.scene = scene;
        self.scene_width = width;
        self.scene_height = height;
        self.renderer = AetherRenderer::new(width, height, &self.scene);
        self.cache = MaterialCache::new(8);
        self.key = None;
        self.dirty = true;
    }

    pub fn set_rect(&mut self, rect: SurfaceRect, cx: &mut Context<Self>) {
        self.rect = rect;
        self.dirty = true;
        cx.notify();
    }

    pub fn set_exponent(&mut self, exponent: f32, cx: &mut Context<Self>) {
        self.exponent = exponent;
        self.dirty = true;
        cx.notify();
    }

    pub fn set_spec(&mut self, spec: MaterialSpec, cx: &mut Context<Self>) {
        self.blend = None;
        self.spec = spec;
        self.dirty = true;
        cx.notify();
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced = reduced;
    }

    /// Animates the material parameters toward `spec` using a spring. The
    /// surface requests animation frames until the transition settles.
    pub fn animate_spec(&mut self, spec: MaterialSpec, cx: &mut Context<Self>) {
        if self.reduced {
            self.set_spec(spec, cx);
            return;
        }
        let mut progress = MotionValue::new(0.0, MotionPreset::Focus);
        progress.retarget(1.0);
        self.blend = Some(BlendState {
            from: self.spec.params,
            to: spec,
            progress,
            last: Instant::now(),
        });
        cx.notify();
    }

    fn ensure(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let width = self.rect.width.round().max(1.0) as usize;
        let height = self.rect.height.round().max(1.0) as usize;
        let key = MaterialKey::new(
            width,
            height,
            self.exponent,
            &self.spec.params,
            self.spec.quality,
        );
        if self.key == Some(key) && self.image.is_some() {
            return;
        }
        if let Some((pixels, w, h)) = self.cache.get(&key) {
            self.image = Some(raster_to_image(pixels, w, h, self.image_texture_inset, self.card_base));
            self.key = Some(key);
            return;
        }
        let gpu = self.allow_gpu.then(forma_gpu::GpuAether::shared).flatten().and_then(|gpu| {
            gpu.render(
                &self.scene,
                self.scene_width as u32,
                self.scene_height as u32,
                self.rect,
                self.exponent,
                &self.spec.params,
                self.spec.quality,
            )
        });
        let (w, h, pixels) = match gpu {
            Some((w, h, pixels)) => (w as usize, h as usize, pixels),
            None => {
                let (w, h, pixels) = self.renderer.render(
                    self.rect,
                    self.exponent,
                    &self.spec.params,
                    self.spec.quality,
                );
                (w, h, pixels.to_vec())
            }
        };
        self.cache.insert(key, pixels.clone(), w, h);
        self.image = Some(raster_to_image(&pixels, w, h, self.image_texture_inset, self.card_base));
        self.key = Some(key);
    }

    fn step_blend(&mut self, window: &mut Window) {
        let Some(mut blend) = self.blend.take() else {
            return;
        };
        let now = Instant::now();
        let dt = now
            .duration_since(blend.last)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        blend.last = now;
        let active = blend.progress.step(dt.max(1.0 / 240.0));
        let t = blend.progress.value().clamp(0.0, 1.0);
        self.spec = MaterialSpec::new(
            blend_params(&blend.from, &blend.to.params, t),
            blend.to.quality,
        );
        self.dirty = true;
        if active {
            window.request_animation_frame();
            self.blend = Some(blend);
        } else {
            self.spec = blend.to;
        }
    }
}

impl Render for MaterialSurface {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.step_blend(window);
        self.ensure();
        let image = self.image.clone();
        let radius = Corners::all(px(self.image_corner_radius));
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                if let Some(image) = image {
                    let _ = window.paint_image(bounds, bounds, radius, image, 0, false);
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::raster_to_image;

    #[test]
    fn material_inset_keeps_only_the_interior_pixels() {
        let mut source = [0; 4 * 4 * 4];
        source[20..28].copy_from_slice(&[10, 20, 30, 255, 11, 21, 31, 255]);
        source[36..44].copy_from_slice(&[12, 22, 32, 255, 13, 23, 33, 255]);
        let image = raster_to_image(&source, 4, 4, 1, None);
        assert_eq!(
            image.as_bytes(0).unwrap(),
            &[30, 20, 10, 255, 31, 21, 11, 255, 32, 22, 12, 255, 33, 23, 13, 255],
        );
    }

    #[test]
    fn card_base_keeps_transparent_and_dark_material_readable() {
        let light = super::LinearRgba::from_srgb_hex(0xf8f7f2, 1.0);
        let image = raster_to_image(&[0, 0, 0, 0, 0, 0, 0, 255], 2, 1, 0, Some((light, 0.26)));
        let pixels = image.as_bytes(0).unwrap();
        assert_eq!(&pixels[..4], &[242, 247, 248, 255]);
        assert!(pixels[4..7].iter().all(|channel| *channel > 200));
        assert_eq!(pixels[7], 255);
    }
}

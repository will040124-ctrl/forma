//! Offscreen GPU Aether pass.
//!
//! This is a real compute-shader implementation of the CPU optics model. The
//! result is read back into RGBA8 so GPUI can display it today; it is not an
//! injection into GPUI's internal D3D11 render pass.

#[cfg(not(windows))]
use std::sync::OnceLock;

#[cfg(not(windows))]
use bytemuck::{Pod, Zeroable};
#[cfg(not(windows))]
use forma_material::{AetherParams, AetherQuality, SurfaceRect};

pub mod backdrop;
#[cfg(windows)]
mod d3d11;
mod kawase;
mod nebbia;
pub use backdrop::{
    CinemaBokehUniforms, FlutedGlassUniforms, GpuBackdrop, LatentUniforms, LiquidChromeUniforms,
};
pub use kawase::BlurredBackdrop;
pub use nebbia::{NebbiaCover, NebbiaDrop, NebbiaMode, NebbiaSettings, NebbiaWipe};

#[cfg(windows)]
pub use d3d11::{GpuAether, atlas, night, oil_stage, reels, surface};
#[cfg(all(windows, test))]
pub(crate) use d3d11::GpuContext;

#[cfg(not(windows))]
pub(crate) struct GpuContext {
    pub(crate) info: String,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
}

#[cfg(not(windows))]
impl GpuContext {
    fn new() -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        let info = format!("{:?} / {:?}", adapter.get_info().backend, adapter.get_info().name);
        Some(Self { info, device, queue })
    }

    pub(crate) fn shared() -> Option<&'static Self> {
        if std::env::var_os("FORMA_CPU_MATERIAL").is_some() {
            return None;
        }
        static CTX: OnceLock<Option<GpuContext>> = OnceLock::new();
        CTX.get_or_init(GpuContext::new).as_ref()
    }
}

#[cfg(not(windows))]
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    rect: [f32; 4],
    p0: [f32; 4],
    p1: [f32; 4],
    tint: [f32; 4],
    meta: [f32; 4],
}

#[cfg(not(windows))]
pub struct GpuAether {
    info: String,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

#[cfg(not(windows))]
impl GpuAether {
    /// Creates a compute device. Returns `None` when no adapter is available;
    /// callers must fall back to the CPU renderer.
    pub fn new() -> Option<Self> {
        let ctx = GpuContext::shared()?;
        let device = ctx.device.clone();
        let queue = ctx.queue.clone();

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forma-aether"),
            source: wgpu::ShaderSource::Wgsl(include_str!("aether.wgsl").into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("forma-aether-bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("forma-aether-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("forma-aether-pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        Some(Self {
            info: ctx.info.clone(),
            device,
            queue,
            pipeline,
            bind_group_layout,
        })
    }

    pub fn adapter_info(&self) -> &str {
        &self.info
    }

    /// Shared lazily initialized device. A missing adapter is cached too, so
    /// the CPU fallback is not retried every frame.
    pub fn shared() -> Option<&'static Self> {
        if std::env::var_os("FORMA_CPU_MATERIAL").is_some() {
            return None;
        }
        static GPU: OnceLock<Option<GpuAether>> = OnceLock::new();
        GPU.get_or_init(GpuAether::new).as_ref()
    }

    /// Runs the pass over a `scene` of `scene_w * scene_h` RGBA8 pixels and
    /// returns the rect-sized RGBA8 material.
    pub fn render(
        &self,
        scene: &[u8],
        scene_w: u32,
        scene_h: u32,
        rect: SurfaceRect,
        exponent: f32,
        params: &AetherParams,
        quality: AetherQuality,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let out_w = rect.width.round().max(1.0) as u32;
        let out_h = rect.height.round().max(1.0) as u32;
        if out_w == 0 || out_h == 0 || scene.len() < (scene_w * scene_h * 4) as usize {
            return None;
        }
        let params = params.clamped();
        let uniforms = Uniforms {
            rect: [rect.x, rect.y, out_w as f32, out_h as f32],
            p0: [
                params.transmission,
                params.refraction,
                params.diffusion,
                params.absorption,
            ],
            p1: [
                params.optical_depth,
                params.light_scattering,
                exponent,
                match quality {
                    AetherQuality::Lite => 0.0,
                    AetherQuality::Standard => 1.0,
                    AetherQuality::Ultra => 2.0,
                },
            ],
            tint: [params.tint[0], params.tint[1], params.tint[2], params.light_position[0]],
            meta: [params.light_position[1], 0.0, scene_w as f32, scene_h as f32],
        };

        let scene_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forma-aether-scene"),
            size: wgpu::Extent3d {
                width: scene_w,
                height: scene_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &scene_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            scene,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(scene_w * 4),
                rows_per_image: Some(scene_h),
            },
            wgpu::Extent3d {
                width: scene_w,
                height: scene_h,
                depth_or_array_layers: 1,
            },
        );

        let out_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forma-aether-out"),
            size: wgpu::Extent3d {
                width: out_w,
                height: out_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let scene_view = scene_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let out_view = out_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let uniform_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forma-aether-uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forma-aether-bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&out_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });

        let padded_row = ((out_w * 4).div_ceil(256)) * 256;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forma-aether-readback"),
            size: (padded_row * out_h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forma-aether-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("forma-aether-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(out_w.div_ceil(8), out_h.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &out_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(out_h),
                },
            },
            wgpu::Extent3d {
                width: out_w,
                height: out_h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .ok()?;
        rx.recv().ok()?.ok()?;

        let mapped = slice.get_mapped_range().ok()?;
        let mut pixels = vec![0u8; (out_w * out_h * 4) as usize];
        for y in 0..out_h as usize {
            let src = &mapped[y * padded_row as usize..y * padded_row as usize + out_w as usize * 4];
            let dst = &mut pixels[y * out_w as usize * 4..(y + 1) * out_w as usize * 4];
            dst.copy_from_slice(src);
        }
        drop(mapped);
        readback.unmap();

        Some((out_w, out_h, pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use forma_material::{AetherParams, AetherQuality, SurfaceRect};

    fn scene(w: usize, h: usize) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let on = (x / 16 + y / 16) % 2 == 0;
                px[i] = if on { 230 } else { 25 };
                px[i + 1] = if on { 120 } else { 60 };
                px[i + 2] = if on { 40 } else { 180 };
                px[i + 3] = 255;
            }
        }
        px
    }

    #[test]
    fn quality_tiers_differ() {
        let Some(gpu) = GpuAether::shared() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let bg = scene(96, 96);
        let rect = SurfaceRect::new(8.0, 8.0, 80.0, 80.0);
        let mut params = AetherParams::default();
        params.diffusion = 0.6;
        params.light_scattering = 0.5;
        let lite = gpu
            .render(&bg, 96, 96, rect, 4.0, &params, AetherQuality::Lite)
            .unwrap()
            .2;
        let standard = gpu
            .render(&bg, 96, 96, rect, 4.0, &params, AetherQuality::Standard)
            .unwrap()
            .2;
        let ultra = gpu
            .render(&bg, 96, 96, rect, 4.0, &params, AetherQuality::Ultra)
            .unwrap()
            .2;
        assert_ne!(lite, standard, "diffusion tier must change pixels");
        assert_ne!(standard, ultra, "scattering tier must change pixels");
    }

    #[test]
    fn gpu_pass_masks_and_shades() {
        let Some(gpu) = GpuAether::shared() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        eprintln!("forma-gpu adapter: {}", gpu.adapter_info());
        let bg = scene(96, 96);
        let rect = SurfaceRect::new(8.0, 8.0, 80.0, 80.0);
        let params = AetherParams::default();
        let (w, h, px) = gpu
            .render(&bg, 96, 96, rect, 4.0, &params, AetherQuality::Standard)
            .expect("gpu render");
        assert_eq!((w, h), (80, 80));
        assert_eq!(px[3], 0, "corner must be outside the superellipse");
        let center = ((40 * 80 + 40) * 4) as usize;
        assert_eq!(px[center + 3], 255, "center must be inside");
        assert_ne!(&px[center..center + 3], &[0, 0, 0]);
    }
}

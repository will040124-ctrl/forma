//! Offscreen GPU backdrop compute pipelines:
//! - `Latent` (6-spot domain-warped mesh fluid + film grain + optional 4x4 Bayer dither)
//! - `FlutedGlass` (architectural ribbed glass refraction + vertical diffusion over cover art)

#[cfg(not(windows))]
use std::sync::{Arc, Mutex, OnceLock};

use bytemuck::{Pod, Zeroable};

#[cfg(not(windows))]
use crate::GpuContext;
#[cfg(not(windows))]
use crate::kawase::{BlurredBackdrop, KawaseBlur};
#[cfg(not(windows))]
use crate::nebbia::{NebbiaCover, NebbiaRenderer, NebbiaSettings};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LatentUniforms {
    pub resolution: [f32; 2],
    pub mesh_time: f32,
    pub dither_time: f32,
    pub distortion: f32,
    pub swirl: f32,
    pub dither_size: f32,
    pub dither_opacity: f32,
    pub show_dither: f32,
    pub overlay: f32,
    pub mesh_scale: f32,
    pub dither_scale: f32,
    pub saturate: f32,
    pub brightness: f32,
    pub vignette: f32,
    pub _pad0: f32,
    pub dither_back: [f32; 4],
    pub dither_front: [f32; 4],
    pub overlay_color: [f32; 4],
    pub mesh: [[f32; 4]; 6],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct FlutedGlassUniforms {
    pub out_size: [f32; 2],
    pub cover_size: [f32; 2],
    pub ridges: f32,
    pub distortion: f32,
    pub blur_radius: f32,
    pub overlay: f32,
    pub grain: f32,
    pub light_mode: f32,
    pub _pad0: f32,
    pub _pad1: f32,
    pub overlay_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct CinemaBokehUniforms {
    pub resolution: [f32; 2],
    pub time: f32,
    pub bass: f32,
    pub onset: f32,
    pub vocal: f32,
    pub light_mode: f32,
    pub overlay: f32,
    pub overlay_color: [f32; 4],
    pub palette: [[f32; 4]; 6],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LiquidChromeUniforms {
    pub resolution: [f32; 2],
    pub time: f32,
    pub bass: f32,
    pub mid: f32,
    pub vocal: f32,
    pub light_mode: f32,
    pub overlay: f32,
    pub overlay_color: [f32; 4],
    pub palette: [[f32; 4]; 6],
}

#[cfg(windows)]
pub use crate::d3d11::GpuBackdrop;

#[cfg(not(windows))]
pub(crate) struct CachedTarget {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) padded_row: u32,
    pub(crate) out_texture: wgpu::Texture,
    pub(crate) out_view: wgpu::TextureView,
    pub(crate) readback: wgpu::Buffer,
}

#[cfg(not(windows))]
impl CachedTarget {
    pub(crate) fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let out_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forma-backdrop-out"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let padded_row = ((width * 4).div_ceil(256)) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forma-backdrop-readback"),
            size: (padded_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            width,
            height,
            padded_row,
            out_texture,
            out_view,
            readback,
        }
    }
}

#[cfg(not(windows))]
pub struct GpuBackdrop {
    device: wgpu::Device,
    queue: wgpu::Queue,
    latent_pipeline: wgpu::ComputePipeline,
    latent_bind_layout: wgpu::BindGroupLayout,
    latent_uniforms: wgpu::Buffer,
    fluted_pipeline: wgpu::ComputePipeline,
    fluted_bind_layout: wgpu::BindGroupLayout,
    fluted_uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    target: Mutex<Option<CachedTarget>>,
    kawase: OnceLock<KawaseBlur>,
    nebbia: OnceLock<NebbiaRenderer>,
}

#[cfg(not(windows))]
impl GpuBackdrop {
    pub fn new() -> Option<Self> {
        let ctx = GpuContext::shared()?;
        let device = ctx.device.clone();
        let queue = ctx.queue.clone();

        let latent_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forma-latent-backdrop"),
            source: wgpu::ShaderSource::Wgsl(include_str!("latent_backdrop.wgsl").into()),
        });
        let latent_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("forma-latent-bindings"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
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
        let latent_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("forma-latent-layout"),
                bind_group_layouts: &[Some(&latent_bind_layout)],
                immediate_size: 0,
            });
        let latent_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("forma-latent-pipeline"),
            layout: Some(&latent_pipeline_layout),
            module: &latent_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let latent_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forma-latent-uniforms"),
            size: std::mem::size_of::<LatentUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let fluted_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forma-fluted-glass"),
            source: wgpu::ShaderSource::Wgsl(include_str!("fluted_glass.wgsl").into()),
        });
        let fluted_bind_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("forma-fluted-bindings"),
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
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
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
        let fluted_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("forma-fluted-layout"),
                bind_group_layouts: &[Some(&fluted_bind_layout)],
                immediate_size: 0,
            });
        let fluted_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("forma-fluted-pipeline"),
            layout: Some(&fluted_pipeline_layout),
            module: &fluted_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let fluted_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("forma-fluted-uniforms"),
            size: std::mem::size_of::<FlutedGlassUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("forma-backdrop-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Some(Self {
            device,
            queue,
            latent_pipeline,
            latent_bind_layout,
            latent_uniforms,
            fluted_pipeline,
            fluted_bind_layout,
            fluted_uniforms,
            sampler,
            target: Mutex::new(None),
            kawase: OnceLock::new(),
            nebbia: OnceLock::new(),
        })
    }

    pub fn shared() -> Option<&'static Self> {
        if std::env::var_os("FORMA_CPU_MATERIAL").is_some() {
            return None;
        }
        static BACKDROP: OnceLock<Option<GpuBackdrop>> = OnceLock::new();
        BACKDROP.get_or_init(GpuBackdrop::new).as_ref()
    }

    /// Filters an L0 frame to quarter resolution. A stamp must identify the
    /// same pixels for a given input size across callers using this instance.
    pub fn blur_rgba(&self, rgba: &[u8], width: u32, height: u32, stamp: u64) -> Option<Arc<BlurredBackdrop>> {
        self.kawase
            .get_or_init(|| KawaseBlur::new(&self.device))
            .render(&self.device, &self.queue, rgba, width, height, stamp)
    }

    pub fn render_nebbia(
        &self,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
    ) -> Option<Vec<u8>> {
        self.render_nebbia_wiped(width, height, settings, cover, None)
    }

    pub fn render_nebbia_wiped(
        &self,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
        _wipe: Option<crate::NebbiaWipe<'_>>,
    ) -> Option<Vec<u8>> {
        self.nebbia.get_or_init(|| NebbiaRenderer::new(&self.device))
            .render(&self.device, &self.queue, width, height, settings, cover)
    }

    /// Renders a `Latent` fluid backdrop at `(width, height)` into RGBA8 bytes.
    /// Reuses the cached storage texture and readback buffer when size matches.
    pub fn render_latent(
        &self,
        width: u32,
        height: u32,
        uniforms: &LatentUniforms,
    ) -> Option<Vec<u8>> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut guard = self.target.lock().ok()?;
        let recreate = guard
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height);
        if recreate {
            *guard = Some(CachedTarget::new(&self.device, width, height));
        }
        let target = guard.as_ref()?;

        self.queue
            .write_buffer(&self.latent_uniforms, 0, bytemuck::bytes_of(uniforms));
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forma-latent-bg"),
            layout: &self.latent_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&target.out_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.latent_uniforms.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forma-latent-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("forma-latent-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.latent_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.out_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        read_target_rgba(&self.device, target)
    }

    /// Renders a static `FlutedGlass` architectural refraction pass over `cover_rgba`
    /// (`cover_w * cover_h * 4`) at `(out_w, out_h)` into RGBA8 bytes.
    pub fn render_fluted_glass(
        &self,
        cover_rgba: &[u8],
        cover_w: u32,
        cover_h: u32,
        out_w: u32,
        out_h: u32,
        uniforms: &FlutedGlassUniforms,
    ) -> Option<Vec<u8>> {
        if cover_w == 0
            || cover_h == 0
            || out_w == 0
            || out_h == 0
            || cover_rgba.len() < (cover_w * cover_h * 4) as usize
        {
            return None;
        }
        let mut guard = self.target.lock().ok()?;
        let recreate = guard
            .as_ref()
            .is_none_or(|t| t.width != out_w || t.height != out_h);
        if recreate {
            *guard = Some(CachedTarget::new(&self.device, out_w, out_h));
        }
        let target = guard.as_ref()?;

        let cover_texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forma-fluted-cover"),
            size: wgpu::Extent3d {
                width: cover_w,
                height: cover_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &cover_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &cover_rgba[..(cover_w * cover_h * 4) as usize],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(cover_w * 4),
                rows_per_image: Some(cover_h),
            },
            wgpu::Extent3d {
                width: cover_w,
                height: cover_h,
                depth_or_array_layers: 1,
            },
        );
        let cover_view = cover_texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.queue
            .write_buffer(&self.fluted_uniforms, 0, bytemuck::bytes_of(uniforms));
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forma-fluted-bg"),
            layout: &self.fluted_bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&cover_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&target.out_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.fluted_uniforms.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forma-fluted-encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("forma-fluted-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.fluted_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(out_w.div_ceil(8), out_h.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.out_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.padded_row),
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

        read_target_rgba(&self.device, target)
    }

    pub fn try_get() -> Option<&'static Self> {
        Self::shared()
    }

    pub fn release_nebbia(&self) {}

    pub fn release_stage_target(&self) {
        if let Ok(mut target) = self.target.lock() {
            *target = None;
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn read_target_rgba(device: &wgpu::Device, target: &CachedTarget) -> Option<Vec<u8>> {
        let slice = target.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .ok()?;
        rx.recv().ok()?.ok()?;

        let mapped = slice.get_mapped_range().ok()?;
        let row_bytes = target.width as usize * 4;
        let mut pixels = vec![0u8; row_bytes * target.height as usize];
        for y in 0..target.height as usize {
            let src = &mapped[y * target.padded_row as usize..y * target.padded_row as usize + row_bytes];
            let dst = &mut pixels[y * row_bytes..(y + 1) * row_bytes];
            dst.copy_from_slice(src);
        }
        drop(mapped);
        target.readback.unmap();
        Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GpuContext;

    #[test]
    fn nebbia_produces_opaque_color_and_responds_to_time_and_scene() {
        use crate::{NebbiaCover, NebbiaMode, NebbiaSettings};

        let Some(gpu) = GpuBackdrop::new() else {
            eprintln!("No GPU adapter; skipped Nebbia dispatch");
            return;
        };
        let settings = NebbiaSettings::default();
        let night = gpu.render_nebbia(96, 60, settings, None).unwrap();
        assert_eq!(night.len(), 96 * 60 * 4);
        assert!(night.chunks_exact(4).all(|pixel| pixel[3] == 255));
        assert!(night.chunks_exact(4).any(|pixel| pixel[..3] != night[..3]));
        let later = gpu.render_nebbia(96, 60, NebbiaSettings { seconds: 1.8, bass: 0.8, ..settings }, None).unwrap();
        assert_ne!(night, later);
        let rgba = [185, 59, 22, 255].repeat(16 * 16);
        let cover = NebbiaCover { width: 16, height: 16, rgba: &rgba, stamp: 0 };
        let cover_scene = gpu.render_nebbia(96, 60, NebbiaSettings { mode: NebbiaMode::CoverBokeh, ..settings }, Some(cover)).unwrap();
        assert_ne!(cover_scene, night);
        assert!(cover_scene.chunks_exact(4).all(|pixel| pixel[3] == 255));

        let mut wipe_mask = vec![0u8; 96 * 60];
        for y in 20..40 {
            for x in 30..66 {
                wipe_mask[y * 96 + x] = 255;
            }
        }
        let wipe = crate::NebbiaWipe {
            width: 96,
            height: 60,
            mask: &wipe_mask,
            extra_drops: &[crate::NebbiaDrop {
                shape: [0.5, 0.5, 0.02, 1.2],
                trail: [0.35, 1.2, 0.0, 0.5],
            }],
            spotlight: [0.5, 0.5, 0.25, 0.85],
        };
        let wiped = gpu.render_nebbia_wiped(96, 60, settings, None, Some(wipe)).unwrap();
        assert_ne!(wiped, night);
        assert!(wiped.chunks_exact(4).all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn kawase_smooths_checkerboard_and_reuses_matching_stamp() {
        let Some(gpu) = GpuBackdrop::new() else {
            eprintln!("No GPU adapter; skipped Dual-Kawase dispatch");
            return;
        };
        eprintln!("Dual-Kawase on {}", GpuContext::shared().unwrap().info);
        let (width, height) = (129, 97);
        let checker: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| {
                let v = if (x / 4 + y / 4) % 2 == 0 { 0 } else { 255 };
                [v, v, v, 255]
            }))
            .collect();
        let blurred = gpu.blur_rgba(&checker, width, height, 1).unwrap();
        assert_eq!((blurred.width, blurred.height), (33, 25));
        let variance = |pixels: &[u8]| {
            pixels.chunks_exact(4)
                .map(|pixel| (f32::from(pixel[0]) - 127.5).powi(2))
                .sum::<f32>() / (pixels.len() / 4) as f32
        };
        assert!(variance(&blurred.rgba) < variance(&checker) * 0.04);
        let dark = [0, 0, 0, 255].repeat((width * height) as usize);
        let cached = gpu.blur_rgba(&dark, width, height, 1).unwrap();
        assert!(std::sync::Arc::ptr_eq(&cached, &blurred));
        let next = gpu.blur_rgba(&dark, width, height, 2).unwrap();
        assert!(next.rgba.chunks_exact(4).all(|pixel| pixel == [0, 0, 0, 255]));
        assert!(gpu.blur_rgba(&[], width, height, 3).is_none());
    }

    #[test]
    fn latent_pipeline_renders_and_dither_changes_pixels() {
        let Some(gpu) = GpuBackdrop::shared() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let mut u = LatentUniforms {
            resolution: [160.0, 90.0],
            mesh_time: 1.5,
            dither_time: 2.0,
            distortion: 0.7,
            swirl: 0.5,
            dither_size: 4.0,
            dither_opacity: 0.25,
            show_dither: 0.0,
            overlay: 0.12,
            mesh_scale: 1.03,
            dither_scale: 1.02,
            saturate: 1.15,
            brightness: 1.0,
            vignette: 0.25,
            _pad0: 0.0,
            dither_back: [0.05, 0.08, 0.14, 1.0],
            dither_front: [0.9, 0.5, 0.2, 1.0],
            overlay_color: [0.08, 0.1, 0.14, 1.0],
            mesh: [
                [0.9, 0.25, 0.2, 1.0],
                [0.2, 0.65, 0.9, 1.0],
                [0.95, 0.78, 0.25, 1.0],
                [0.4, 0.2, 0.85, 1.0],
                [0.08, 0.1, 0.14, 1.0],
                [0.2, 0.8, 0.7, 1.0],
            ],
        };
        let smooth = gpu.render_latent(160, 90, &u).expect("latent smooth");
        assert_eq!(smooth.len(), 160 * 90 * 4);
        assert_eq!(smooth[3], 255);
        assert!(smooth.chunks_exact(4).any(|p| p[0] != p[1] || p[1] != p[2]));

        u.show_dither = 1.0;
        let dithered = gpu.render_latent(160, 90, &u).expect("latent dither");
        assert_ne!(smooth, dithered, "enabling Bayer dither must alter output");
    }

    #[test]
    fn fluted_glass_pipeline_renders_valid_rgba() {
        let Some(gpu) = GpuBackdrop::shared() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let mut cover = vec![0u8; 64 * 64 * 4];
        for y in 0..64 {
            for x in 0..64 {
                let i = (y * 64 + x) * 4;
                cover[i] = ((x * 4) % 256) as u8;
                cover[i + 1] = ((y * 4) % 256) as u8;
                cover[i + 2] = 180;
                cover[i + 3] = 255;
            }
        }
        let u = FlutedGlassUniforms {
            out_size: [160.0, 90.0],
            cover_size: [64.0, 64.0],
            ridges: 28.0,
            distortion: 0.45,
            blur_radius: 0.02,
            overlay: 0.2,
            grain: 0.03,
            light_mode: 0.0,
            _pad0: 0.0,
            _pad1: 0.0,
            overlay_color: [0.06, 0.07, 0.1, 1.0],
        };
        let out = gpu
            .render_fluted_glass(&cover, 64, 64, 160, 90, &u)
            .expect("fluted glass");
        assert_eq!(out.len(), 160 * 90 * 4);
        assert!(out.chunks_exact(4).all(|p| p[3] == 255));
        assert!(out.chunks_exact(4).any(|p| p[0] > 10 && p[2] > 20));
    }

    #[cfg(windows)]
    #[test]
    fn cinema_bokeh_and_liquid_chrome_render_opaque_dynamic_frames() {
        let Some(gpu) = GpuBackdrop::shared() else {
            eprintln!("no GPU adapter; skipping");
            return;
        };
        let pal = [
            [0.85, 0.28, 0.22, 1.0],
            [0.24, 0.56, 0.88, 1.0],
            [0.95, 0.72, 0.30, 1.0],
            [0.14, 0.22, 0.36, 1.0],
            [0.64, 0.26, 0.74, 1.0],
            [0.28, 0.82, 0.72, 1.0],
        ];
        let mut bokeh = CinemaBokehUniforms {
            resolution: [160.0, 90.0],
            time: 1.2,
            bass: 0.4,
            onset: 0.6,
            vocal: 0.5,
            light_mode: 0.0,
            overlay: 0.14,
            overlay_color: [0.06, 0.07, 0.1, 1.0],
            palette: pal,
        };
        let b0 = gpu.render_cinema_bokeh(160, 90, &bokeh).expect("cinema bokeh");
        assert_eq!(b0.len(), 160 * 90 * 4);
        assert!(b0.chunks_exact(4).all(|p| p[3] == 255));
        assert!(b0.chunks_exact(4).any(|p| p[..3] != b0[..3]));
        bokeh.time = 3.8;
        let b1 = gpu.render_cinema_bokeh(160, 90, &bokeh).expect("cinema bokeh t2");
        assert_ne!(b0, b1);

        let mut chrome = LiquidChromeUniforms {
            resolution: [160.0, 90.0],
            time: 1.0,
            bass: 0.5,
            mid: 0.4,
            vocal: 0.6,
            light_mode: 0.0,
            overlay: 0.12,
            overlay_color: [0.06, 0.07, 0.1, 1.0],
            palette: pal,
        };
        let c0 = gpu.render_liquid_chrome(160, 90, &chrome).expect("liquid chrome");
        assert_eq!(c0.len(), 160 * 90 * 4);
        assert!(c0.chunks_exact(4).all(|p| p[3] == 255));
        assert!(c0.chunks_exact(4).any(|p| p[..3] != c0[..3]));
        chrome.time = 3.5;
        let c1 = gpu.render_liquid_chrome(160, 90, &chrome).expect("liquid chrome t2");
        assert_ne!(c0, c1);
    }
}

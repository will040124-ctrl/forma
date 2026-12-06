#[cfg(not(windows))]
use std::sync::{Arc, Mutex};

#[cfg(not(windows))]
use crate::backdrop::{CachedTarget, read_target_rgba};

/// A shared quarter-resolution copy of the stage in row-major RGBA8.
#[derive(Debug)]
pub struct BlurredBackdrop {
    pub width: u32,
    pub height: u32,
    pub stamp: u64,
    pub rgba: Vec<u8>,
}

#[cfg(not(windows))]
pub(crate) struct KawaseBlur {
    down: wgpu::ComputePipeline,
    up: wgpu::ComputePipeline,
    sampler: wgpu::Sampler,
    cache: Mutex<Option<Pyramid>>,
}

#[cfg(not(windows))]
struct Pyramid {
    input: wgpu::Texture,
    size: wgpu::Extent3d,
    steps: [(wgpu::BindGroup, wgpu::Extent3d); 4],
    target: CachedTarget,
    frame: Option<Arc<BlurredBackdrop>>,
}

#[cfg(not(windows))]
fn extent(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

#[cfg(not(windows))]
fn texture(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("forma-kawase-level"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
        view_formats: &[],
    })
}

#[cfg(not(windows))]
impl KawaseBlur {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forma-dual-kawase"),
            source: wgpu::ShaderSource::Wgsl(include_str!("dual_kawase.wgsl").into()),
        });
        let pipeline = |entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: None,
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("forma-kawase-linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            down: pipeline("down"),
            up: pipeline("up"),
            sampler,
            cache: Mutex::new(None),
        }
    }

    fn pyramid(&self, device: &wgpu::Device, size: wgpu::Extent3d) -> Pyramid {
        let input = texture(device, size, wgpu::TextureUsages::COPY_DST);
        let input_view = input.create_view(&Default::default());
        let sizes =
            [2, 4, 8].map(|scale| extent(size.width.div_ceil(scale), size.height.div_ceil(scale)));
        let levels = sizes.map(|size| texture(device, size, wgpu::TextureUsages::STORAGE_BINDING));
        let [half, quarter, eighth] = levels
            .each_ref()
            .map(|level| level.create_view(&Default::default()));
        let target = CachedTarget::new(device, sizes[1].width, sizes[1].height);
        let down = self.down.get_bind_group_layout(0);
        let up = self.up.get_bind_group_layout(0);
        let steps = [
            (&down, &input_view, &half, sizes[0]),
            (&down, &half, &quarter, sizes[1]),
            (&down, &quarter, &eighth, sizes[2]),
            (&up, &eighth, &target.out_view, sizes[1]),
        ]
        .map(|(layout, source, destination, size)| {
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("forma-kawase-step"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(destination),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            (bindings, size)
        });
        Pyramid {
            input,
            size,
            steps,
            target,
            frame: None,
        }
    }

    pub(crate) fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rgba: &[u8],
        width: u32,
        height: u32,
        stamp: u64,
    ) -> Option<Arc<BlurredBackdrop>> {
        let limit = device.limits().max_texture_dimension_2d;
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || width > limit || height > limit || rgba.len() != bytes {
            return None;
        }
        let size = extent(width, height);
        let mut cache = self.cache.lock().ok()?;
        if cache.as_ref().is_none_or(|entry| entry.size != size) {
            *cache = Some(self.pyramid(device, size));
        }
        let pyramid = cache.as_mut()?;
        if let Some(frame) = pyramid.frame.as_ref().filter(|frame| frame.stamp == stamp) {
            return Some(frame.clone());
        }

        queue.write_texture(
            pyramid.input.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            size,
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("forma-kawase-frame"),
        });
        for ((bindings, size), pipeline) in pyramid
            .steps
            .iter()
            .zip([&self.down, &self.down, &self.down, &self.up])
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bindings, &[]);
            pass.dispatch_workgroups(size.width.div_ceil(8), size.height.div_ceil(8), 1);
        }
        let target = &pyramid.target;
        encoder.copy_texture_to_buffer(
            target.out_texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(target.padded_row),
                    rows_per_image: Some(target.height),
                },
            },
            extent(target.width, target.height),
        );
        queue.submit(Some(encoder.finish()));
        let frame = Arc::new(BlurredBackdrop {
            width: target.width,
            height: target.height,
            stamp,
            rgba: read_target_rgba(device, target)?,
        });
        pyramid.frame = Some(frame.clone());
        Some(frame)
    }
}

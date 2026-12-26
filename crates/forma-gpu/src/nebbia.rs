#[cfg(not(windows))]
use std::sync::Mutex;

use bytemuck::{Pod, Zeroable};

#[cfg(not(windows))]
use crate::{
    backdrop::{CachedTarget, read_target_rgba},
    kawase::KawaseBlur,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NebbiaMode {
    CoverBokeh,
    #[default]
    RainyNight,
}

#[derive(Clone, Copy, Debug)]
pub struct NebbiaSettings {
    pub mode: NebbiaMode,
    pub seconds: f32,
    pub bass: f32,
    pub onset: f32,
    pub fog_recovery: f32,
}

impl Default for NebbiaSettings {
    fn default() -> Self {
        Self {
            mode: NebbiaMode::RainyNight,
            seconds: 0.0,
            bass: 0.0,
            onset: 0.0,
            fog_recovery: 8.0,
        }
    }
}

/// A bounded-size RGBA8 cover and its stable frame identity.
#[derive(Clone, Copy, Debug)]
pub struct NebbiaCover<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
    pub stamp: u64,
}

pub(crate) const DROP_COUNT: usize = 108;
/// Maximum dynamic stroke-edge beads & gravity drips merged on top of ambient rain.
pub const MAX_EXTRA_DROPS: usize = 160;
pub(crate) const MAX_TOTAL_DROPS: usize = DROP_COUNT + MAX_EXTRA_DROPS;

/// One raindrop, stroke-edge bead, or falling gravity drip on the Nebbia glass.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct NebbiaDrop {
    /// `[x_uv, y_uv, radius_vh, stretch_y]`
    pub shape: [f32; 4],
    /// `[trail_start_y, trail_active_age, trail_fade_age, base_x_uv]`
    pub trail: [f32; 4],
}

pub(crate) type Drop = NebbiaDrop;

/// Per-frame finger-wiped fog mask & stroke droplets fed into `render_nebbia_wiped`.
#[derive(Clone, Copy, Debug)]
pub struct NebbiaWipe<'a> {
    pub width: u32,
    pub height: u32,
    /// R8 mask (`width * height` bytes, 0 = untouched fog, 255 = finger-wiped clear glass).
    pub mask: &'a [u8],
    /// Dynamic stroke-edge beads & rolling vertical gravity drips.
    pub extra_drops: &'a [NebbiaDrop],
    /// Soft backlit spotlight `[tip_x_uv, tip_y_uv, radius_vh, intensity]`.
    pub spotlight: [f32; 4],
}

impl NebbiaWipe<'_> {
    /// Shared raster size for the CPU pen, streamed texture and glass shaders.
    pub fn dimensions([width, height]: [u32; 2]) -> [u32; 2] {
        // Small windows need native strokes. Keep large uploads at or below
        // one MiB, preserving the aspect ratio including in portrait mode.
        let long = u64::from(width.max(height).max(1024));
        let fit = |edge| ((u64::from(edge) * 1024 + long / 2) / long).max(1) as u32;
        [fit(width), fit(height)]
    }
}

#[test]
fn writing_mask_retains_small_hanzi_and_caps_uploads(){
    for size in [[640,420],[800,528],[1024,576]]{
        assert_eq!(NebbiaWipe::dimensions(size),size);
    }
    for [w,h] in [[1280,720],[1440,900],[1440,1440],[1440,400],[500,1440]]{
        let [a,b]=NebbiaWipe::dimensions([w,h]);
        assert!(a.max(b)<=1024 && a*b<=1024*1024);
        assert!((a*h).abs_diff(b*w)<=w.max(h));
    }
}

fn random(index: u32, channel: u32) -> f32 {
    let mut hash = index.wrapping_mul(0x9e37_79b9) ^ channel.wrapping_mul(0x85eb_ca6b);
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x7feb_352d);
    hash ^= hash >> 15;
    (hash >> 8) as f32 / 16_777_216.0
}

pub(crate) fn droplets(seconds: f32, energy: f32) -> [Drop; DROP_COUNT] {
    std::array::from_fn(|index| {
        let i = index as u32;
        let x = random(i, 1);
        let y = random(i, 2);
        let scale = random(i, 3);
        if i < 82 {
            let jitter = (seconds * 2.4 + i as f32 * 2.1).sin() * energy * 0.00022;
            return Drop {
                shape: [
                    x + jitter,
                    y,
                    0.0019 + 0.0094 * scale.powi(3),
                    0.85 + random(i, 8) * 0.30,
                ],
                trail: [0.0; 4],
            };
        }

        // Each bead fills, accelerates, sticks, then breaks loose again.
        let phase = (seconds * (0.84 + 0.28 * scale) + y * 11.0).rem_euclid(12.0);
        let first = ((phase - 1.4) / 2.6).clamp(0.0, 1.0);
        let second = ((phase - 5.2) / 3.0).clamp(0.0, 1.0);
        let start = -0.06 + random(i, 4) * 0.38;
        let slide = |p: f32| p * p * (3.0 - 2.0 * p);
        let bottom = start + 0.34 * slide(first) + 0.80 * slide(second);
        let downhill = (1.4..4.0).contains(&phase) || (5.2..8.2).contains(&phase);
        let exit = (1.0 - (phase - 8.2) * 0.6).clamp(0.0, 1.0);
        let radius = (0.0040 + 0.0085 * scale.powi(2)) * (0.60 + 0.40 * (phase / 1.4).min(1.0));
        Drop {
            shape: [
                x + 0.009 * (bottom * 17.0 + (i - 82) as f32).sin(),
                bottom,
                radius * exit.max(0.01),
                if downhill { 1.34 } else { 1.02 },
            ],
            trail: [start, (phase - 1.4).max(0.0), (phase - 8.2).max(0.0), x],
        }
    })
}

#[cfg(not(windows))]
struct FrameCache {
    target: CachedTarget,
    sharp: wgpu::Texture,
    glow: wgpu::Texture,
    bindings: wgpu::BindGroup,
    cover_size: [u32; 2],
    stamp: Option<u64>,
}

#[cfg(not(windows))]
pub(crate) struct NebbiaRenderer {
    pipeline: wgpu::ComputePipeline,
    settings: wgpu::Buffer,
    drops: wgpu::Buffer,
    sampler: wgpu::Sampler,
    blur: KawaseBlur,
    cache: Mutex<Option<FrameCache>>,
}

#[cfg(not(windows))]
fn size(width: u32, height: u32) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

#[cfg(not(windows))]
fn upload(queue: &wgpu::Queue, texture: &wgpu::Texture, rgba: &[u8]) {
    let size = texture.size();
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 4),
            rows_per_image: Some(size.height),
        },
        size,
    );
}

#[cfg(not(windows))]
impl NebbiaRenderer {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forma-nebbia-glass"),
            source: wgpu::ShaderSource::Wgsl(include_str!("nebbia_glass.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("forma-nebbia-glass"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let settings = buffer("forma-nebbia-weather", 16, wgpu::BufferUsages::UNIFORM);
        let drops = buffer(
            "forma-nebbia-droplets",
            (std::mem::size_of::<Drop>() * DROP_COUNT) as u64,
            wgpu::BufferUsages::STORAGE,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("forma-nebbia-sampling"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            settings,
            drops,
            sampler,
            blur: KawaseBlur::new(device),
            cache: Mutex::new(None),
        }
    }

    fn frame_cache(
        &self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        cover_size: [u32; 2],
    ) -> FrameCache {
        let target = CachedTarget::new(device, width, height);
        let cover_texture = |label, scale| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: size(cover_size[0].div_ceil(scale), cover_size[1].div_ceil(scale)),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let sharp = cover_texture("forma-nebbia-cover", 1);
        let glow = cover_texture("forma-nebbia-glow", 4);
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forma-nebbia-bindings"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&target.out_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.settings.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.drops.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &sharp.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(
                        &glow.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        FrameCache {
            target,
            sharp,
            glow,
            bindings,
            cover_size,
            stamp: None,
        }
    }

    pub(crate) fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
    ) -> Option<Vec<u8>> {
        let limit = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > limit || height > limit {
            return None;
        }
        let cover = cover.filter(|cover| {
            settings.mode == NebbiaMode::CoverBokeh
                && cover.width > 0
                && cover.height > 0
                && cover.width <= limit
                && cover.height <= limit
                && (cover.width as usize * cover.height as usize * 4) == cover.rgba.len()
        });
        let cover_size = cover.map_or([1, 1], |cover| [cover.width, cover.height]);
        let mut cache = self.cache.lock().ok()?;
        if cache.as_ref().is_none_or(|frame| {
            frame.target.width != width
                || frame.target.height != height
                || frame.cover_size != cover_size
        }) {
            *cache = Some(self.frame_cache(device, width, height, cover_size));
        }
        let frame = cache.as_mut()?;
        if let Some(cover) = cover.filter(|cover| frame.stamp != Some(cover.stamp)) {
            let glow = self.blur.render(
                device,
                queue,
                cover.rgba,
                cover.width,
                cover.height,
                cover.stamp,
            )?;
            upload(queue, &frame.sharp, cover.rgba);
            upload(queue, &frame.glow, &glow.rgba);
            frame.stamp = Some(cover.stamp);
        }
        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        let time = finite(settings.seconds, 0.0).max(0.0);
        let fog = finite(settings.fog_recovery, 8.0).clamp(3.0, 16.0);
        let weather = [
            time,
            f32::from(cover.is_some()),
            width as f32 / height as f32,
            fog,
        ];
        let energy =
            (finite(settings.bass, 0.0) + 0.45 * finite(settings.onset, 0.0)).clamp(0.0, 1.0);
        queue.write_buffer(&self.settings, 0, bytemuck::cast_slice(&weather));
        queue.write_buffer(
            &self.drops,
            0,
            bytemuck::cast_slice(&droplets(time, energy)),
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("forma-nebbia-frame"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &frame.bindings, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        encoder.copy_texture_to_buffer(
            frame.target.out_texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &frame.target.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(frame.target.padded_row),
                    rows_per_image: Some(height),
                },
            },
            size(width, height),
        );
        queue.submit(Some(encoder.finish()));
        read_target_rgba(device, &frame.target)
    }
}

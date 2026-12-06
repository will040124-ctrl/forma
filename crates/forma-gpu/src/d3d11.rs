//! Native Windows Direct3D 11 (`cs_5_0`) compute backend for `forma-gpu`.
//!
//! Shares the host D3D11 graphics stack (`d3d11.dll`) with GPUI instead of
//! loading a second Vulkan ICD driver stack via `wgpu`.

use std::ffi::CString;
use std::sync::{Arc, Mutex, OnceLock};

use bytemuck::{Pod, Zeroable};
use forma_material::{AetherParams, AetherQuality, SurfaceRect};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D11_SRV_DIMENSION_BUFFER, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_UNORDERED_ACCESS,
    D3D11_BUFFER_DESC, D3D11_BUFFER_SRV, D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION,
    D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Buffer, ID3D11ComputeShader, ID3D11Device,
    ID3D11DeviceContext, ID3D11Resource, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11UnorderedAccessView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
    DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{Interface, PCSTR, s};

use crate::backdrop::{
    CinemaBokehUniforms, FlutedGlassUniforms, LatentUniforms, LiquidChromeUniforms,
};
use crate::kawase::BlurredBackdrop;
use crate::nebbia::{DROP_COUNT, Drop, NebbiaCover, NebbiaMode, NebbiaSettings, droplets};

pub(crate) struct GpuContext {
    pub(crate) info: String,
    pub(crate) device: ID3D11Device,
    pub(crate) ctx: Mutex<ID3D11DeviceContext>,
}

// `ID3D11DeviceContext` is wrapped in a `Mutex`, and `ID3D11Device` creation/shader
// compilation methods are free-threaded in D3D11.
unsafe impl Send for GpuContext {}
unsafe impl Sync for GpuContext {}
unsafe impl Send for GpuAether {}
unsafe impl Sync for GpuAether {}
unsafe impl Send for GpuBackdrop {}
unsafe impl Sync for GpuBackdrop {}
unsafe impl Send for KawaseBlur {}
unsafe impl Sync for KawaseBlur {}
unsafe impl Send for NebbiaRenderer {}
unsafe impl Sync for NebbiaRenderer {}
unsafe impl Send for D3D11Target {}
unsafe impl Sync for D3D11Target {}
unsafe impl Send for Pyramid {}
unsafe impl Sync for Pyramid {}
unsafe impl Send for FrameCache {}
unsafe impl Sync for FrameCache {}

impl GpuContext {
    fn new() -> Option<Self> {
        let mut device: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        let mut level = D3D_FEATURE_LEVEL::default();
        let levels = [D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut ctx),
            )
            .ok()?;
        }
        let device = device?;
        let ctx = ctx?;
        let adapter_name = unsafe {
            device
                .cast::<IDXGIDevice>()
                .ok()
                .and_then(|dxgi| dxgi.GetAdapter().ok())
                .and_then(|adapter| {
                    adapter.GetDesc().ok().map(|desc| {
                        let end = desc
                            .Description
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(desc.Description.len());
                        String::from_utf16_lossy(&desc.Description[..end])
                    })
                })
                .unwrap_or_else(|| "Hardware Adapter".to_owned())
        };
        let info = format!("D3D11 / {adapter_name}");
        Some(Self {
            info,
            device,
            ctx: Mutex::new(ctx),
        })
    }

    pub(crate) fn shared() -> Option<&'static Self> {
        if std::env::var_os("FORMA_CPU_MATERIAL").is_some() {
            return None;
        }
        static CTX: OnceLock<Option<GpuContext>> = OnceLock::new();
        CTX.get_or_init(GpuContext::new).as_ref()
    }
}

fn compile_cs(device: &ID3D11Device, source: &str, entry: &str) -> Option<ID3D11ComputeShader> {
    let entry_c = CString::new(entry).ok()?;
    let mut code: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    let hr = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry_c.as_ptr().cast()),
            s!("cs_5_0"),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut err),
        )
    };
    if hr.is_err() {
        if let Some(blob) = err {
            let ptr = unsafe { blob.GetBufferPointer() }.cast::<u8>();
            let len = unsafe { blob.GetBufferSize() };
            let msg = unsafe { std::slice::from_raw_parts(ptr, len) };
            eprintln!("forma-gpu D3DCompile error ({entry}): {}", String::from_utf8_lossy(msg));
        }
        return None;
    }
    let blob = code?;
    let bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    };
    let mut shader: Option<ID3D11ComputeShader> = None;
    unsafe { device.CreateComputeShader(bytes, None, Some(&mut shader)).ok()? };
    shader
}

fn create_cbuffer(device: &ID3D11Device, byte_width: u32) -> Option<ID3D11Buffer> {
    let aligned = byte_width.div_ceil(16) * 16;
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: aligned,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut buf: Option<ID3D11Buffer> = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buf)).ok()? };
    buf
}

fn create_structured_srv(
    device: &ID3D11Device,
    stride: u32,
    count: u32,
) -> Option<(ID3D11Buffer, ID3D11ShaderResourceView)> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: stride * count,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
        StructureByteStride: stride,
    };
    let mut buf: Option<ID3D11Buffer> = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buf)).ok()? };
    let buf = buf?;

    let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: DXGI_FORMAT_UNKNOWN,
        ViewDimension: D3D11_SRV_DIMENSION_BUFFER,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Buffer: D3D11_BUFFER_SRV {
                Anonymous1: Default::default(),
                Anonymous2: windows::Win32::Graphics::Direct3D11::D3D11_BUFFER_SRV_1 {
                    NumElements: count,
                },
            },
        },
    };
    let mut srv: Option<ID3D11ShaderResourceView> = None;
    unsafe {
        device
            .CreateShaderResourceView(&buf, Some(&srv_desc), Some(&mut srv))
            .ok()?;
    }
    Some((buf, srv?))
}

fn create_linear_sampler(device: &ID3D11Device) -> Option<ID3D11SamplerState> {
    let desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        BorderColor: [0.0; 4],
        MinLOD: 0.0,
        MaxLOD: f32::MAX,
    };
    let mut sampler: Option<ID3D11SamplerState> = None;
    unsafe { device.CreateSamplerState(&desc, Some(&mut sampler)).ok()? };
    sampler
}

fn create_tex2d(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    bind_flags: u32,
    usage: D3D11_USAGE,
    init_rgba: Option<&[u8]>,
) -> Option<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: usage,
        BindFlags: bind_flags,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let subresource = init_rgba.map(|bytes| D3D11_SUBRESOURCE_DATA {
        pSysMem: bytes.as_ptr().cast(),
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    });
    let mut tex: Option<ID3D11Texture2D> = None;
    unsafe {
        device
            .CreateTexture2D(
                &desc,
                subresource.as_ref().map(std::ptr::from_ref),
                Some(&mut tex),
            )
            .ok()?;
    }
    tex
}

fn create_staging_tex2d(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
) -> Option<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)).ok()? };
    tex
}

fn create_srv(device: &ID3D11Device, tex: &ID3D11Texture2D) -> Option<ID3D11ShaderResourceView> {
    let mut srv: Option<ID3D11ShaderResourceView> = None;
    unsafe { device.CreateShaderResourceView(tex, None, Some(&mut srv)).ok()? };
    srv
}

fn create_uav(device: &ID3D11Device, tex: &ID3D11Texture2D) -> Option<ID3D11UnorderedAccessView> {
    let mut uav: Option<ID3D11UnorderedAccessView> = None;
    unsafe { device.CreateUnorderedAccessView(tex, None, Some(&mut uav)).ok()? };
    uav
}

fn update_buffer(ctx: &ID3D11DeviceContext, buf: &ID3D11Buffer, bytes: &[u8]) {
    let res: ID3D11Resource = buf.cast().expect("ID3D11Buffer is an ID3D11Resource");
    unsafe {
        ctx.UpdateSubresource(&res, 0, None, bytes.as_ptr().cast(), 0, 0);
    }
}

fn update_tex2d(ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, width: u32, rgba: &[u8]) {
    let res: ID3D11Resource = tex.cast().expect("ID3D11Texture2D is an ID3D11Resource");
    unsafe {
        ctx.UpdateSubresource(&res, 0, None, rgba.as_ptr().cast(), width * 4, 0);
    }
}

fn unbind_cs(ctx: &ID3D11DeviceContext) {
    let empty_srvs: [Option<ID3D11ShaderResourceView>; 4] = [None, None, None, None];
    let empty_uav: [Option<ID3D11UnorderedAccessView>; 1] = [None];
    unsafe {
        ctx.CSSetShaderResources(0, Some(&empty_srvs));
        ctx.CSSetUnorderedAccessViews(0, 1, Some(empty_uav.as_ptr()), None);
    }
}

struct D3D11Target {
    width: u32,
    height: u32,
    tex: ID3D11Texture2D,
    uav: ID3D11UnorderedAccessView,
    staging: ID3D11Texture2D,
}

impl D3D11Target {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Option<Self> {
        let tex = create_tex2d(
            device,
            width,
            height,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            (D3D11_BIND_UNORDERED_ACCESS | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let uav = create_uav(device, &tex)?;
        let staging = create_staging_tex2d(device, width, height, DXGI_FORMAT_R8G8B8A8_UNORM)?;
        Some(Self {
            width,
            height,
            tex,
            uav,
            staging,
        })
    }

    fn readback(&self, ctx: &ID3D11DeviceContext) -> Option<Vec<u8>> {
        unsafe {
            ctx.CopyResource(&self.staging, &self.tex);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
            let row_bytes = self.width as usize * 4;
            let src_pitch = mapped.RowPitch as usize;
            let mut pixels = vec![0u8; row_bytes * self.height as usize];
            let base = mapped.pData.cast::<u8>();
            for y in 0..self.height as usize {
                let src = std::slice::from_raw_parts(base.add(y * src_pitch), row_bytes);
                let dst = &mut pixels[y * row_bytes..(y + 1) * row_bytes];
                dst.copy_from_slice(src);
            }
            ctx.Unmap(&self.staging, 0);
            Some(pixels)
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct AetherUniforms {
    rect: [f32; 4],
    p0: [f32; 4],
    p1: [f32; 4],
    tint: [f32; 4],
    meta: [f32; 4],
}

pub struct GpuAether {
    ctx_ref: &'static GpuContext,
    shader: ID3D11ComputeShader,
    cbuffer: ID3D11Buffer,
}

impl GpuAether {
    /// Creates a compute device. Returns `None` when no adapter is available;
    /// callers must fall back to the CPU renderer.
    pub fn new() -> Option<Self> {
        let ctx_ref = GpuContext::shared()?;
        let shader = compile_cs(&ctx_ref.device, include_str!("aether.hlsl"), "main")?;
        let cbuffer = create_cbuffer(&ctx_ref.device, std::mem::size_of::<AetherUniforms>() as u32)?;
        Some(Self {
            ctx_ref,
            shader,
            cbuffer,
        })
    }

    pub fn adapter_info(&self) -> &str {
        &self.ctx_ref.info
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
        if scene_w == 0
            || scene_h == 0
            || out_w == 0
            || out_h == 0
            || scene.len() < (scene_w * scene_h * 4) as usize
        {
            return None;
        }
        let params = params.clamped();
        let uniforms = AetherUniforms {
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
            tint: [
                params.tint[0],
                params.tint[1],
                params.tint[2],
                params.light_position[0],
            ],
            meta: [params.light_position[1], 0.0, scene_w as f32, scene_h as f32],
        };

        let scene_bytes = &scene[..(scene_w * scene_h * 4) as usize];
        let scene_tex = create_tex2d(
            &self.ctx_ref.device,
            scene_w,
            scene_h,
            DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            Some(scene_bytes),
        )?;
        let scene_srv = create_srv(&self.ctx_ref.device, &scene_tex)?;
        let target = D3D11Target::new(&self.ctx_ref.device, out_w, out_h)?;

        let guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*guard;
        update_buffer(ctx, &self.cbuffer, bytemuck::bytes_of(&uniforms));
        let srvs = [Some(scene_srv)];
        let uavs = [Some(target.uav.clone())];
        let cbs = [Some(self.cbuffer.clone())];
        unsafe {
            ctx.CSSetShader(&self.shader, None);
            ctx.CSSetShaderResources(0, Some(&srvs));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);
            ctx.CSSetConstantBuffers(0, Some(&cbs));
            ctx.Dispatch(out_w.div_ceil(8), out_h.div_ceil(8), 1);
        }
        unbind_cs(ctx);
        let pixels = target.readback(ctx)?;
        Some((out_w, out_h, pixels))
    }
}

struct PyramidStep {
    is_up: bool,
    width: u32,
    height: u32,
    srv: ID3D11ShaderResourceView,
    uav: ID3D11UnorderedAccessView,
}

struct Pyramid {
    input: ID3D11Texture2D,
    width: u32,
    height: u32,
    _levels: [ID3D11Texture2D; 3],
    steps: [PyramidStep; 4],
    target: D3D11Target,
    frame: Option<Arc<BlurredBackdrop>>,
}

struct KawaseBlur {
    ctx_ref: &'static GpuContext,
    down: ID3D11ComputeShader,
    up: ID3D11ComputeShader,
    sampler: ID3D11SamplerState,
    cache: Mutex<Option<Pyramid>>,
}

impl KawaseBlur {
    fn new(ctx_ref: &'static GpuContext) -> Option<Self> {
        let src = include_str!("dual_kawase.hlsl");
        let down = compile_cs(&ctx_ref.device, src, "down")?;
        let up = compile_cs(&ctx_ref.device, src, "up")?;
        let sampler = create_linear_sampler(&ctx_ref.device)?;
        Some(Self {
            ctx_ref,
            down,
            up,
            sampler,
            cache: Mutex::new(None),
        })
    }

    fn pyramid(&self, width: u32, height: u32) -> Option<Pyramid> {
        let device = &self.ctx_ref.device;
        let input = create_tex2d(
            device,
            width,
            height,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let input_srv = create_srv(device, &input)?;
        let dims = [2u32, 4, 8].map(|s| (width.div_ceil(s), height.div_ceil(s)));
        let half = create_tex2d(
            device,
            dims[0].0,
            dims[0].1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_UNORDERED_ACCESS).0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let quarter = create_tex2d(
            device,
            dims[1].0,
            dims[1].1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_UNORDERED_ACCESS).0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let eighth = create_tex2d(
            device,
            dims[2].0,
            dims[2].1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_UNORDERED_ACCESS).0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;

        let half_srv = create_srv(device, &half)?;
        let half_uav = create_uav(device, &half)?;
        let quarter_srv = create_srv(device, &quarter)?;
        let quarter_uav = create_uav(device, &quarter)?;
        let eighth_srv = create_srv(device, &eighth)?;
        let eighth_uav = create_uav(device, &eighth)?;
        let target = D3D11Target::new(device, dims[1].0, dims[1].1)?;

        let steps = [
            PyramidStep {
                is_up: false,
                width: dims[0].0,
                height: dims[0].1,
                srv: input_srv,
                uav: half_uav,
            },
            PyramidStep {
                is_up: false,
                width: dims[1].0,
                height: dims[1].1,
                srv: half_srv,
                uav: quarter_uav,
            },
            PyramidStep {
                is_up: false,
                width: dims[2].0,
                height: dims[2].1,
                srv: quarter_srv,
                uav: eighth_uav,
            },
            PyramidStep {
                is_up: true,
                width: dims[1].0,
                height: dims[1].1,
                srv: eighth_srv,
                uav: target.uav.clone(),
            },
        ];

        Some(Pyramid {
            input,
            width,
            height,
            _levels: [half, quarter, eighth],
            steps,
            target,
            frame: None,
        })
    }

    fn render(&self, rgba: &[u8], width: u32, height: u32, stamp: u64) -> Option<Arc<BlurredBackdrop>> {
        let limit = D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION;
        let bytes = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width == 0 || height == 0 || width > limit || height > limit || rgba.len() != bytes {
            return None;
        }
        let mut cache = self.cache.lock().ok()?;
        if cache
            .as_ref()
            .is_none_or(|entry| entry.width != width || entry.height != height)
        {
            *cache = Some(self.pyramid(width, height)?);
        }
        let pyramid = cache.as_mut()?;
        if let Some(frame) = pyramid.frame.as_ref().filter(|f| f.stamp == stamp) {
            return Some(frame.clone());
        }

        let guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*guard;
        update_tex2d(ctx, &pyramid.input, width, rgba);
        let samplers = [Some(self.sampler.clone())];
        unsafe { ctx.CSSetSamplers(0, Some(&samplers)) };

        for step in &pyramid.steps {
            let shader = if step.is_up { &self.up } else { &self.down };
            let srvs = [Some(step.srv.clone())];
            let uavs = [Some(step.uav.clone())];
            unsafe {
                ctx.CSSetShader(shader, None);
                ctx.CSSetShaderResources(0, Some(&srvs));
                ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);
                ctx.Dispatch(step.width.div_ceil(8), step.height.div_ceil(8), 1);
            }
            unbind_cs(ctx);
        }

        let pixels = pyramid.target.readback(ctx)?;
        let frame = Arc::new(BlurredBackdrop {
            width: pyramid.target.width,
            height: pyramid.target.height,
            stamp,
            rgba: pixels,
        });
        pyramid.frame = Some(frame.clone());
        Some(frame)
    }
}

struct FrameCache {
    target: D3D11Target,
    sharp: ID3D11Texture2D,
    sharp_srv: ID3D11ShaderResourceView,
    glow: ID3D11Texture2D,
    glow_srv: ID3D11ShaderResourceView,
    cover_size: [u32; 2],
    stamp: Option<u64>,
}

struct NebbiaRenderer {
    ctx_ref: &'static GpuContext,
    shader: ID3D11ComputeShader,
    settings_cb: ID3D11Buffer,
    drops_buf: ID3D11Buffer,
    drops_srv: ID3D11ShaderResourceView,
    sampler: ID3D11SamplerState,
    blur: KawaseBlur,
    cache: Mutex<Option<FrameCache>>,
}

impl NebbiaRenderer {
    fn new(ctx_ref: &'static GpuContext) -> Option<Self> {
        let shader = compile_cs(&ctx_ref.device, include_str!("nebbia_glass.hlsl"), "main")?;
        let settings_cb = create_cbuffer(&ctx_ref.device, 16)?;
        let (drops_buf, drops_srv) = create_structured_srv(
            &ctx_ref.device,
            std::mem::size_of::<Drop>() as u32,
            DROP_COUNT as u32,
        )?;
        let sampler = create_linear_sampler(&ctx_ref.device)?;
        let blur = KawaseBlur::new(ctx_ref)?;
        Some(Self {
            ctx_ref,
            shader,
            settings_cb,
            drops_buf,
            drops_srv,
            sampler,
            blur,
            cache: Mutex::new(None),
        })
    }

    fn frame_cache(&self, width: u32, height: u32, cover_size: [u32; 2]) -> Option<FrameCache> {
        let device = &self.ctx_ref.device;
        let target = D3D11Target::new(device, width, height)?;
        let sharp = create_tex2d(
            device,
            cover_size[0],
            cover_size[1],
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let sharp_srv = create_srv(device, &sharp)?;
        let glow = create_tex2d(
            device,
            cover_size[0].div_ceil(4),
            cover_size[1].div_ceil(4),
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let glow_srv = create_srv(device, &glow)?;
        Some(FrameCache {
            target,
            sharp,
            sharp_srv,
            glow,
            glow_srv,
            cover_size,
            stamp: None,
        })
    }

    fn render(
        &self,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
    ) -> Option<Vec<u8>> {
        let limit = D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION;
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
            *cache = Some(self.frame_cache(width, height, cover_size)?);
        }
        let frame = cache.as_mut()?;

        let pending_glow = if let Some(c) = cover.filter(|c| frame.stamp != Some(c.stamp)) {
            let glow = self.blur.render(c.rgba, c.width, c.height, c.stamp)?;
            frame.stamp = Some(c.stamp);
            Some((c, glow))
        } else {
            None
        };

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
        let drop_data = droplets(time, energy);

        let guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*guard;
        if let Some((c, glow)) = pending_glow {
            update_tex2d(ctx, &frame.sharp, c.width, c.rgba);
            update_tex2d(ctx, &frame.glow, glow.width, &glow.rgba);
        }
        update_buffer(ctx, &self.settings_cb, bytemuck::cast_slice(&weather));
        update_buffer(ctx, &self.drops_buf, bytemuck::cast_slice(&drop_data));

        let uavs = [Some(frame.target.uav.clone())];
        let cbs = [Some(self.settings_cb.clone())];
        let srvs = [
            Some(self.drops_srv.clone()),
            Some(frame.sharp_srv.clone()),
            Some(frame.glow_srv.clone()),
        ];
        let samplers = [Some(self.sampler.clone())];
        unsafe {
            ctx.CSSetShader(&self.shader, None);
            ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);
            ctx.CSSetConstantBuffers(0, Some(&cbs));
            ctx.CSSetShaderResources(0, Some(&srvs));
            ctx.CSSetSamplers(0, Some(&samplers));
            ctx.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
        }
        unbind_cs(ctx);
        frame.target.readback(ctx)
    }
}

pub struct GpuBackdrop {
    ctx_ref: &'static GpuContext,
    latent_shader: ID3D11ComputeShader,
    latent_cb: ID3D11Buffer,
    fluted_shader: ID3D11ComputeShader,
    fluted_cb: ID3D11Buffer,
    cinema_shader: ID3D11ComputeShader,
    cinema_cb: ID3D11Buffer,
    chrome_shader: ID3D11ComputeShader,
    chrome_cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    target: Mutex<Option<D3D11Target>>,
    kawase: OnceLock<Option<KawaseBlur>>,
    nebbia: OnceLock<Option<NebbiaRenderer>>,
}

impl GpuBackdrop {
    pub fn new() -> Option<Self> {
        let ctx_ref = GpuContext::shared()?;
        let device = &ctx_ref.device;
        let latent_shader = compile_cs(device, include_str!("latent_backdrop.hlsl"), "main")?;
        let latent_cb = create_cbuffer(device, std::mem::size_of::<LatentUniforms>() as u32)?;
        let fluted_shader = compile_cs(device, include_str!("fluted_glass.hlsl"), "main")?;
        let fluted_cb = create_cbuffer(device, std::mem::size_of::<FlutedGlassUniforms>() as u32)?;
        let cinema_shader = compile_cs(device, include_str!("cinema_bokeh.hlsl"), "main")?;
        let cinema_cb = create_cbuffer(device, std::mem::size_of::<CinemaBokehUniforms>() as u32)?;
        let chrome_shader = compile_cs(device, include_str!("liquid_chrome.hlsl"), "main")?;
        let chrome_cb = create_cbuffer(device, std::mem::size_of::<LiquidChromeUniforms>() as u32)?;
        let sampler = create_linear_sampler(device)?;

        Some(Self {
            ctx_ref,
            latent_shader,
            latent_cb,
            fluted_shader,
            fluted_cb,
            cinema_shader,
            cinema_cb,
            chrome_shader,
            chrome_cb,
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
            .get_or_init(|| KawaseBlur::new(self.ctx_ref))
            .as_ref()?
            .render(rgba, width, height, stamp)
    }

    pub fn render_nebbia(
        &self,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
    ) -> Option<Vec<u8>> {
        self.nebbia
            .get_or_init(|| NebbiaRenderer::new(self.ctx_ref))
            .as_ref()?
            .render(width, height, settings, cover)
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
            *guard = Some(D3D11Target::new(&self.ctx_ref.device, width, height)?);
        }
        let target = guard.as_ref()?;

        let ctx_guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*ctx_guard;
        update_buffer(ctx, &self.latent_cb, bytemuck::bytes_of(uniforms));
        let uavs = [Some(target.uav.clone())];
        let cbs = [Some(self.latent_cb.clone())];
        unsafe {
            ctx.CSSetShader(&self.latent_shader, None);
            ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);
            ctx.CSSetConstantBuffers(0, Some(&cbs));
            ctx.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
        }
        unbind_cs(ctx);
        target.readback(ctx)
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
            *guard = Some(D3D11Target::new(&self.ctx_ref.device, out_w, out_h)?);
        }
        let target = guard.as_ref()?;

        let cover_bytes = &cover_rgba[..(cover_w * cover_h * 4) as usize];
        let cover_tex = create_tex2d(
            &self.ctx_ref.device,
            cover_w,
            cover_h,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            Some(cover_bytes),
        )?;
        let cover_srv = create_srv(&self.ctx_ref.device, &cover_tex)?;

        let ctx_guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*ctx_guard;
        update_buffer(ctx, &self.fluted_cb, bytemuck::bytes_of(uniforms));
        let srvs = [Some(cover_srv)];
        let samplers = [Some(self.sampler.clone())];
        let uavs = [Some(target.uav.clone())];
        let cbs = [Some(self.fluted_cb.clone())];
        unsafe {
            ctx.CSSetShader(&self.fluted_shader, None);
            ctx.CSSetShaderResources(0, Some(&srvs));
            ctx.CSSetSamplers(0, Some(&samplers));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);
            ctx.CSSetConstantBuffers(0, Some(&cbs));
            ctx.Dispatch(out_w.div_ceil(8), out_h.div_ceil(8), 1);
        }
        unbind_cs(ctx);
        target.readback(ctx)
    }

    fn render_procedural(
        &self,
        width: u32,
        height: u32,
        shader: &ID3D11ComputeShader,
        cb: &ID3D11Buffer,
        uniform_bytes: &[u8],
    ) -> Option<Vec<u8>> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut guard = self.target.lock().ok()?;
        let recreate = guard
            .as_ref()
            .is_none_or(|t| t.width != width || t.height != height);
        if recreate {
            *guard = Some(D3D11Target::new(&self.ctx_ref.device, width, height)?);
        }
        let target = guard.as_ref()?;

        let ctx_guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*ctx_guard;
        update_buffer(ctx, cb, uniform_bytes);
        let uavs = [Some(target.uav.clone())];
        let cbs = [Some(cb.clone())];
        unsafe {
            ctx.CSSetShader(shader, None);
            ctx.CSSetUnorderedAccessViews(0, 1, Some(uavs.as_ptr()), None);
            ctx.CSSetConstantBuffers(0, Some(&cbs));
            ctx.Dispatch(width.div_ceil(8), height.div_ceil(8), 1);
        }
        unbind_cs(ctx);
        target.readback(ctx)
    }

    /// Renders the original `CinemaBokeh` 35mm darkroom anamorphic bokeh backdrop.
    pub fn render_cinema_bokeh(
        &self,
        width: u32,
        height: u32,
        uniforms: &CinemaBokehUniforms,
    ) -> Option<Vec<u8>> {
        self.render_procedural(
            width,
            height,
            &self.cinema_shader,
            &self.cinema_cb,
            bytemuck::bytes_of(uniforms),
        )
    }

    /// Renders the original `LiquidChrome` molten-metal studio reflection backdrop.
    pub fn render_liquid_chrome(
        &self,
        width: u32,
        height: u32,
        uniforms: &LiquidChromeUniforms,
    ) -> Option<Vec<u8>> {
        self.render_procedural(
            width,
            height,
            &self.chrome_shader,
            &self.chrome_cb,
            bytemuck::bytes_of(uniforms),
        )
    }
}

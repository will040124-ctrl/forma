//! Native Windows Direct3D 11 (`cs_5_0`) compute backend for `forma-gpu`.
//!
//! Shares the host D3D11 graphics stack (`d3d11.dll`) with GPUI instead of
//! loading a second Vulkan ICD driver stack via `wgpu`.

use std::ffi::CString;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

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
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_FLAG_DO_NOT_WAIT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION,
    D3D11_RESOURCE_MISC_BUFFER_STRUCTURED, D3D11_SAMPLER_DESC, D3D11_SDK_VERSION,
    D3D11_SHADER_RESOURCE_VIEW_DESC, D3D11_SHADER_RESOURCE_VIEW_DESC_0, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_TEXTURE2D_DESC, D3D11_USAGE, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Buffer, ID3D11ComputeShader, ID3D11Device,
    ID3D11DeviceContext, ID3D11Resource, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11UnorderedAccessView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM,
    DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_WAS_STILL_DRAWING, IDXGIDevice};
use windows::core::{Interface, PCSTR, s};

use crate::backdrop::{
    CinemaBokehUniforms, FlutedGlassUniforms, LatentUniforms, LiquidChromeUniforms,
};
use crate::kawase::BlurredBackdrop;
use crate::nebbia::{
    DROP_COUNT, Drop, MAX_TOTAL_DROPS, NebbiaCover, NebbiaMode, NebbiaSettings, NebbiaWipe,
    droplets,
};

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

pub mod atlas;
pub mod night;
pub mod oil_stage;
mod rain;
pub mod reels;
pub mod surface;

mod precompiled {
    include!(concat!(env!("OUT_DIR"), "/shaders_bytes.rs"));
}

fn load_cs(
    device: &ID3D11Device,
    bytecode: &[u8],
    source: &str,
    entry: &str,
) -> Option<ID3D11ComputeShader> {
    if !bytecode.is_empty() {
        let mut shader: Option<ID3D11ComputeShader> = None;
        if unsafe { device.CreateComputeShader(bytecode, None, Some(&mut shader)) }.is_ok()
            && shader.is_some()
        {
            return shader;
        }
    }
    compile_cs(device, source, entry)
}

fn compile_cs(device: &ID3D11Device, source: &str, entry: &str) -> Option<ID3D11ComputeShader> {
    let code = compile_hlsl(source, entry, s!("cs_5_0"))?;
    let mut shader = None;
    unsafe { device.CreateComputeShader(&code, None, Some(&mut shader)).ok()? };
    shader
}

fn compile_hlsl(source: &str, entry: &str, target: PCSTR) -> Option<Vec<u8>> {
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
            target,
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
    Some(bytes.to_vec())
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

fn update_tex2d_r8(ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, width: u32, r8: &[u8]) {
    let res: ID3D11Resource = tex.cast().expect("ID3D11Texture2D is an ID3D11Resource");
    unsafe {
        ctx.UpdateSubresource(&res, 0, None, r8.as_ptr().cast(), width, 0);
    }
}

fn unbind_cs(ctx: &ID3D11DeviceContext) {
    let empty_srvs: [Option<ID3D11ShaderResourceView>; 5] = [None, None, None, None, None];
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
        unsafe { ctx.CopyResource(&self.staging, &self.tex) };
        self.map_pixels(ctx, 0).ok()
    }

    fn map_pixels(&self, ctx: &ID3D11DeviceContext, flags: u32) -> windows::core::Result<Vec<u8>> {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&self.staging, 0, D3D11_MAP_READ, flags, Some(&mut mapped))?;
            let row_bytes = self.width as usize * 4;
            let src_pitch = mapped.RowPitch as usize;
            let mut pixels = Vec::with_capacity(row_bytes * self.height as usize);
            let base = mapped.pData.cast::<u8>();
            for y in 0..self.height as usize {
                let src = std::slice::from_raw_parts(base.add(y * src_pitch), row_bytes);
                pixels.extend_from_slice(src);
            }
            ctx.Unmap(&self.staging, 0);
            Ok(pixels)
        }
    }

    fn readback_cinema(&self, gpu: &GpuContext) -> Option<Vec<u8>> {
        let trace = *CINEMA_TRACE.get_or_init(|| std::env::var_os("FORMA_TRACE_CINEMA").is_some());
        let mut ctx = gpu.ctx.lock().ok()?;
        let start = Instant::now();
        unsafe {
            ctx.CopyResource(&self.staging, &self.tex);
            // This offscreen context has no Present to submit the queued copy.
            ctx.Flush();
        }
        let mut active = if trace {
            start.elapsed()
        } else {
            Duration::ZERO
        };
        loop {
            let poll_started = trace.then(Instant::now);
            let result = self.map_pixels(&ctx, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32);
            drop(ctx);
            if let Some(poll_started) = poll_started {
                active += poll_started.elapsed();
            }
            match result {
                Ok(pixels) => {
                    if trace {
                        eprintln!(
                            "cinema_readback,{},{},{:.3},{:.3}",
                            self.width,
                            self.height,
                            active.as_secs_f64() * 1_000.0,
                            start.elapsed().as_secs_f64() * 1_000.0,
                        );
                    }
                    return Some(pixels);
                }
                Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING
                    && start.elapsed() < Duration::from_millis(250) =>
                {
                    std::thread::sleep(Duration::from_micros(500));
                    ctx = gpu.ctx.lock().ok()?;
                }
                Err(_) => return None,
            }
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
        let shader = load_cs(
            &ctx_ref.device,
            precompiled::AETHER_CS,
            include_str!("aether.hlsl"),
            "main",
        )?;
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
    input: Option<ID3D11Texture2D>,
    width: u32,
    height: u32,
    _levels: [ID3D11Texture2D; 3],
    steps: [PyramidStep; 4],
    target: D3D11Target,
    frame: Option<Arc<BlurredBackdrop>>,
}

impl Pyramid {
    // A native stage already has a shader-readable output texture. The first
    // downsample can consume it directly, skipping the CPU upload surface.
    fn new(device: &ID3D11Device, width: u32, height: u32, source: Option<&ID3D11ShaderResourceView>) -> Option<Self> {
        let (input, input_srv) = if let Some(srv) = source {
            (None, srv.clone())
        } else {
            let texture = create_tex2d(
                device, width, height, DXGI_FORMAT_R8G8B8A8_UNORM,
                D3D11_BIND_SHADER_RESOURCE.0 as u32, D3D11_USAGE_DEFAULT, None,
            )?;
            let srv = create_srv(device, &texture)?;
            (Some(texture), srv)
        };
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

        Some(Self {
            input,
            width,
            height,
            _levels: [half, quarter, eighth],
            steps,
            target,
            frame: None,
        })
    }

    fn dispatch(&self, ctx: &ID3D11DeviceContext, down: &ID3D11ComputeShader, up: &ID3D11ComputeShader) {
        for step in &self.steps {
            let shader = if step.is_up { up } else { down };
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
    }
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
        let down = load_cs(&ctx_ref.device, precompiled::KAWASE_DOWN_CS, src, "down")?;
        let up = load_cs(&ctx_ref.device, precompiled::KAWASE_UP_CS, src, "up")?;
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
        Pyramid::new(&self.ctx_ref.device, width, height, None)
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
        let input = pyramid.input.as_ref()?;
        update_tex2d(ctx, input, width, rgba);
        let samplers = [Some(self.sampler.clone())];
        unsafe { ctx.CSSetSamplers(0, Some(&samplers)) };

        pyramid.dispatch(ctx, &self.down, &self.up);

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

    /// Runs the Dual-Kawase pyramid and copies the blurred quarter-res result
    /// directly into `dst` on the GPU (zero CPU staging readback / re-upload).
    fn render_into_texture(
        &self,
        ctx: &ID3D11DeviceContext,
        rgba: &[u8],
        width: u32,
        height: u32,
        dst: &ID3D11Texture2D,
    ) -> bool {
        let limit = D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION;
        let Some(bytes) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return false;
        };
        if width == 0 || height == 0 || width > limit || height > limit || rgba.len() != bytes {
            return false;
        }
        let Ok(mut cache) = self.cache.lock() else {
            return false;
        };
        if cache
            .as_ref()
            .is_none_or(|entry| entry.width != width || entry.height != height)
        {
            let Some(p) = self.pyramid(width, height) else {
                return false;
            };
            *cache = Some(p);
        }
        let Some(pyramid) = cache.as_mut() else {
            return false;
        };
        let Some(input) = &pyramid.input else { return false; };
        update_tex2d(ctx, input, width, rgba);
        let samplers = [Some(self.sampler.clone())];
        unsafe { ctx.CSSetSamplers(0, Some(&samplers)) };
        pyramid.dispatch(ctx, &self.down, &self.up);
        unsafe { ctx.CopyResource(dst, &pyramid.target.tex) };
        true
    }
}

struct RainFilm {
    pane: rain::Pane,
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    width: u32,
}

impl RainFilm {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Option<Self> {
        let scale = (1440.0 / width.max(height) as f32).min(1.0);
        let w = ((width as f32 * scale).round() as u32).max(1);
        let h = ((height as f32 * scale).round() as u32).max(1);
        let texture = create_tex2d(
            device, w, h, DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32, D3D11_USAGE_DEFAULT, None,
        )?;
        Some(Self {
            pane: rain::Pane::new(w, h),
            view: create_srv(device, &texture)?,
            texture,
            width: w,
        })
    }
}

struct FrameCache {
    rain: Option<RainFilm>,
    target: D3D11Target,
    sharp: ID3D11Texture2D,
    sharp_srv: ID3D11ShaderResourceView,
    glow: ID3D11Texture2D,
    glow_srv: ID3D11ShaderResourceView,
    wipe: ID3D11Texture2D,
    wipe_srv: ID3D11ShaderResourceView,
    cover_size: [u32; 2],
    wipe_size: [u32; 2],
    stamp: Option<u64>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct NebbiaWeatherCb {
    seconds: f32,
    cover_mix: f32,
    aspect: f32,
    fog_recovery: f32,
    spotlight: [f32; 4],
    ambient_drops: u32,
    total_drops: u32,
    has_wipe: f32,
    side_window: f32,
    score: forma_scene::Frame,
}

struct NebbiaRenderer {
    ctx_ref: &'static GpuContext,
    shader: ID3D11ComputeShader,
    settings_cb: ID3D11Buffer,
    drops_buf: ID3D11Buffer,
    drops_srv: ID3D11ShaderResourceView,
    sampler: ID3D11SamplerState,
    cache: Mutex<Option<FrameCache>>,
}

impl NebbiaRenderer {
    fn new(ctx_ref: &'static GpuContext) -> Option<Self> {
        let shader = load_cs(
            &ctx_ref.device,
            precompiled::NEBBIA_CS,
            include_str!("nebbia_glass.hlsl"),
            "main",
        )?;
        let settings_cb =
            create_cbuffer(&ctx_ref.device, std::mem::size_of::<NebbiaWeatherCb>() as u32)?;
        let (drops_buf, drops_srv) = create_structured_srv(
            &ctx_ref.device,
            std::mem::size_of::<Drop>() as u32,
            MAX_TOTAL_DROPS as u32,
        )?;
        let sampler = create_linear_sampler(&ctx_ref.device)?;
        Some(Self {
            ctx_ref,
            shader,
            settings_cb,
            drops_buf,
            drops_srv,
            sampler,
            cache: Mutex::new(None),
        })
    }

    fn frame_cache(
        &self,
        width: u32,
        height: u32,
        cover_size: [u32; 2],
        wipe_size: [u32; 2],
    ) -> Option<FrameCache> {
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
        let wipe = create_tex2d(
            device,
            wipe_size[0],
            wipe_size[1],
            DXGI_FORMAT_R8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let wipe_srv = create_srv(device, &wipe)?;
        Some(FrameCache {
            rain: None,
            target,
            sharp,
            sharp_srv,
            glow,
            glow_srv,
            wipe,
            wipe_srv,
            cover_size,
            wipe_size,
            stamp: None,
        })
    }

    fn render(
        &self,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
        wipe: Option<NebbiaWipe<'_>>,
        kawase: Option<&KawaseBlur>,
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
        let wipe = wipe.filter(|w| {
            w.width > 0
                && w.height > 0
                && w.width <= limit
                && w.height <= limit
                && (w.width as usize * w.height as usize) == w.mask.len()
        });
        let cover_size = cover.map_or([1, 1], |cover| [cover.width, cover.height]);
        let wipe_size = wipe.map_or([1, 1], |w| [w.width, w.height]);
        let mut cache = self.cache.lock().ok()?;
        if cache.as_ref().is_none_or(|frame| {
            frame.target.width != width
                || frame.target.height != height
                || frame.cover_size != cover_size
                || frame.wipe_size != wipe_size
        }) {
            *cache = Some(self.frame_cache(width, height, cover_size, wipe_size)?);
        }
        let frame = cache.as_mut()?;

        let pending_cover = cover.filter(|c| frame.stamp != Some(c.stamp));

        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        let time = finite(settings.seconds, 0.0).max(0.0);
        let fog = finite(settings.fog_recovery, 8.0).clamp(3.0, 16.0);
        let energy =
            (finite(settings.bass, 0.0) + 0.45 * finite(settings.onset, 0.0)).clamp(0.0, 1.0);
        let mut drop_data = [Drop::default(); MAX_TOTAL_DROPS];
        let night = settings.mode == NebbiaMode::RainyNight;
        let ambient = if night {
            0
        } else {
            drop_data[..DROP_COUNT].copy_from_slice(&droplets(time, energy));
            DROP_COUNT
        };
        let extra_count = if let Some(w) = wipe {
            let n = w.extra_drops.len().min(MAX_TOTAL_DROPS - ambient);
            drop_data[ambient..ambient + n].copy_from_slice(&w.extra_drops[..n]);
            n
        } else {
            0
        };
        let total_drops = (ambient + extra_count) as u32;
        let weather = NebbiaWeatherCb {
            seconds: time,
            cover_mix: f32::from(cover.is_some()),
            aspect: width as f32 / height as f32,
            fog_recovery: fog,
            spotlight: wipe.map_or([0.5, 0.42, 0.22, 0.0], |w| w.spotlight),
            ambient_drops: ambient as u32,
            total_drops,
            has_wipe: f32::from(wipe.is_some()),
            side_window: f32::from(night),
            score: forma_scene::Frame::default(),
        };

        // Run contacts outside the shared D3D context lock.
        let upload = if night {
            if frame.rain.is_none() {
                frame.rain = Some(RainFilm::new(&self.ctx_ref.device, width, height)?);
            }
            let rain = frame.rain.as_mut()?;
            Some((&rain.texture, rain.width, rain.pane.frame(time), rain.view.clone()))
        } else {
            None
        };
        let guard = self.ctx_ref.ctx.lock().ok()?;
        let ctx = &*guard;
        let film_view = upload.map(|(texture, width, pixels, view)| {
            update_tex2d(ctx, texture, width, pixels);
            view
        });
        if let Some(c) = pending_cover {
            update_tex2d(ctx, &frame.sharp, c.width, c.rgba);
            if let Some(blur) = kawase
                && blur.render_into_texture(ctx, c.rgba, c.width, c.height, &frame.glow)
            {
                frame.stamp = Some(c.stamp);
            }
        }
        if let Some(w) = wipe {
            update_tex2d_r8(ctx, &frame.wipe, w.width, w.mask);
        }
        update_buffer(ctx, &self.settings_cb, bytemuck::bytes_of(&weather));
        update_buffer(ctx, &self.drops_buf, bytemuck::cast_slice(&drop_data));

        let uavs = [Some(frame.target.uav.clone())];
        let cbs = [Some(self.settings_cb.clone())];
        let srvs = [
            Some(self.drops_srv.clone()),
            Some(frame.sharp_srv.clone()),
            Some(frame.glow_srv.clone()),
            Some(frame.wipe_srv.clone()),
            film_view,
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
    latent_shader: OnceLock<Option<ID3D11ComputeShader>>,
    latent_cb: ID3D11Buffer,
    fluted_shader: OnceLock<Option<ID3D11ComputeShader>>,
    fluted_cb: ID3D11Buffer,
    cinema_shader: OnceLock<Option<ID3D11ComputeShader>>,
    cinema_cb: ID3D11Buffer,
    chrome_shader: OnceLock<Option<ID3D11ComputeShader>>,
    chrome_cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    target: Mutex<Option<D3D11Target>>,
    kawase: OnceLock<Option<KawaseBlur>>,
    nebbia: OnceLock<Option<NebbiaRenderer>>,
}

static SHARED_BACKDROP: OnceLock<Option<GpuBackdrop>> = OnceLock::new();
static CINEMA_TRACE: OnceLock<bool> = OnceLock::new();

impl GpuBackdrop {
    pub fn new() -> Option<Self> {
        let ctx_ref = GpuContext::shared()?;
        let device = &ctx_ref.device;
        let latent_cb = create_cbuffer(device, std::mem::size_of::<LatentUniforms>() as u32)?;
        let fluted_cb = create_cbuffer(device, std::mem::size_of::<FlutedGlassUniforms>() as u32)?;
        let cinema_cb = create_cbuffer(device, std::mem::size_of::<CinemaBokehUniforms>() as u32)?;
        let chrome_cb = create_cbuffer(device, std::mem::size_of::<LiquidChromeUniforms>() as u32)?;
        let sampler = create_linear_sampler(device)?;

        Some(Self {
            ctx_ref,
            latent_shader: OnceLock::new(),
            latent_cb,
            fluted_shader: OnceLock::new(),
            fluted_cb,
            cinema_shader: OnceLock::new(),
            cinema_cb,
            chrome_shader: OnceLock::new(),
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
        SHARED_BACKDROP.get_or_init(GpuBackdrop::new).as_ref()
    }

    /// Returns the shared GPU backdrop only if already initialized (never triggers
    /// cold D3D11 device creation on cleanup paths).
    pub fn try_get() -> Option<&'static Self> {
        SHARED_BACKDROP.get().and_then(Option::as_ref)
    }

    /// Releases cached Nebbia render targets when switching away from Nebbia modes
    /// so idle VRAM/staging buffers are freed.
    pub fn release_nebbia(&self) {
        if let Some(Some(nebbia)) = self.nebbia.get() {
            if let Ok(mut cache) = nebbia.cache.lock() {
                *cache = None;
            }
        }
    }

    /// Releases the cached procedural/fluted render target & staging readback
    /// texture when entering static or Nebbia modes.
    pub fn release_stage_target(&self) {
        if let Ok(mut target) = self.target.lock() {
            *target = None;
        }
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
        self.render_nebbia_wiped(width, height, settings, cover, None)
    }

    pub fn render_nebbia_wiped(
        &self,
        width: u32,
        height: u32,
        settings: NebbiaSettings,
        cover: Option<NebbiaCover<'_>>,
        wipe: Option<NebbiaWipe<'_>>,
    ) -> Option<Vec<u8>> {
        let kawase = self
            .kawase
            .get_or_init(|| KawaseBlur::new(self.ctx_ref))
            .as_ref();
        self.nebbia
            .get_or_init(|| NebbiaRenderer::new(self.ctx_ref))
            .as_ref()?
            .render(width, height, settings, cover, wipe, kawase)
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
        let shader = self
            .latent_shader
            .get_or_init(|| {
                load_cs(
                    &self.ctx_ref.device,
                    precompiled::LATENT_CS,
                    include_str!("latent_backdrop.hlsl"),
                    "main",
                )
            })
            .as_ref()?;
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
            ctx.CSSetShader(shader, None);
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
        let shader = self
            .fluted_shader
            .get_or_init(|| {
                load_cs(
                    &self.ctx_ref.device,
                    precompiled::FLUTED_CS,
                    include_str!("fluted_glass.hlsl"),
                    "main",
                )
            })
            .as_ref()?;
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
            ctx.CSSetShader(shader, None);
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
        non_blocking_readback: bool,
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
        if non_blocking_readback {
            drop(ctx_guard);
            target.readback_cinema(self.ctx_ref)
        } else {
            target.readback(ctx)
        }
    }

    /// Renders the original `CinemaBokeh` 35mm darkroom anamorphic bokeh backdrop.
    pub fn render_cinema_bokeh(
        &self,
        width: u32,
        height: u32,
        uniforms: &CinemaBokehUniforms,
    ) -> Option<Vec<u8>> {
        let shader = self
            .cinema_shader
            .get_or_init(|| {
                load_cs(
                    &self.ctx_ref.device,
                    precompiled::CINEMA_CS,
                    include_str!("cinema_bokeh.hlsl"),
                    "main",
                )
            })
            .as_ref()?;
        self.render_procedural(
            width,
            height,
            shader,
            &self.cinema_cb,
            bytemuck::bytes_of(uniforms),
            true,
        )
    }

    /// Renders the original `LiquidChrome` molten-metal studio reflection backdrop.
    pub fn render_liquid_chrome(
        &self,
        width: u32,
        height: u32,
        uniforms: &LiquidChromeUniforms,
    ) -> Option<Vec<u8>> {
        let shader = self
            .chrome_shader
            .get_or_init(|| {
                load_cs(
                    &self.ctx_ref.device,
                    precompiled::CHROME_CS,
                    include_str!("liquid_chrome.hlsl"),
                    "main",
                )
            })
            .as_ref()?;
        self.render_procedural(
            width,
            height,
            shader,
            &self.chrome_cb,
            bytemuck::bytes_of(uniforms),
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cinema_readback_matches_blocking_pixels_after_target_reuse() {
        let Some(gpu) = GpuContext::shared() else {
            eprintln!("no D3D11 adapter; skipping");
            return;
        };
        let target = D3D11Target::new(&gpu.device, 161, 91).expect("staging texture");
        for (color, expected) in [
            ([1.0, 0.0, 0.0, 1.0], [255, 0, 0, 255]),
            ([0.0, 0.0, 1.0, 1.0], [0, 0, 255, 255]),
        ] {
            let ctx = gpu.ctx.lock().unwrap();
            unsafe { ctx.ClearUnorderedAccessViewFloat(&target.uav, &color) };
            let blocking = target.readback(&ctx).expect("blocking reference");
            drop(ctx);
            let cinema = target.readback_cinema(gpu).expect("non-blocking readback");
            assert_eq!(cinema, blocking);
            assert!(cinema.chunks_exact(4).all(|pixel| pixel == expected));
        }
    }
}

//! A textured triangle pass on the window's existing D3D11 render target.
//! All IO and decompression belong to the caller. No shared handles, staging
//! images or CPU readbacks are involved in presentation.

use super::{
    compile_hlsl, create_cbuffer, create_linear_sampler, create_srv, create_structured_srv,
    precompiled, update_buffer, update_tex2d,
};
use bytemuck::{Pod, Zeroable};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
    Direct3D11::*,
    Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
};
use windows::core::s;

#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    /// Projected location in the surface, followed by perspective W.
    pub position: [f32; 3],
    pub layer: u32,
    pub uv: [f32; 2],
    pub focus: f32,
    pub light: f32,
    pub tint: [f32; 4],
}

#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct Uniforms {
    /// Target width, height, opacity, corner radius (in physical pixels).
    pub target: [f32; 4],
    pub rect: [f32; 4],
    pub clip: [f32; 4],
    /// Music clock, wind phase, colour temperature, light.
    pub atmosphere: [f32; 4],
}

pub struct Pigment {
    pub size: [u32; 2],
    /// Premultiplied RGBA, so automatic mipmaps do not introduce fringes.
    pub rgba: Vec<u8>,
}

pub const PLATES: usize = 6;

pub(super) fn upload(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    source: &Pigment,
) -> Option<ID3D11ShaderResourceView> {
    let [width, height] = source.size;
    if width == 0
        || height == 0
        || width > 16384
        || height > 16384
        || source.rgba.len() != (width * height * 4) as usize
    {
        return None;
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 0,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..Default::default()
    };
    let mut texture = None;
    unsafe {
        device
            .CreateTexture2D(&desc, None, Some(&mut texture))
            .ok()?
    };
    let texture = texture?;
    let srv = create_srv(device, &texture)?;
    update_tex2d(context, &texture, width, &source.rgba);
    unsafe { context.GenerateMips(&srv) };
    Some(srv)
}

pub struct OilStage {
    device: ID3D11Device,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: Option<ID3D11SamplerState>,
    constants: Option<ID3D11Buffer>,
    vertices: ID3D11Buffer,
    view: Option<ID3D11ShaderResourceView>,
    capacity: u32,
    plates: [Option<ID3D11ShaderResourceView>; PLATES],
}

impl OilStage {
    pub fn new(device: &ID3D11Device) -> Option<Self> {
        const SOURCE: &str = include_str!("../oil_stage.hlsl");
        let mut vs = None;
        let mut ps = None;
        unsafe {
            if precompiled::OIL_VS.is_empty()
                || device
                    .CreateVertexShader(precompiled::OIL_VS, None, Some(&mut vs))
                    .is_err()
            {
                let code = compile_hlsl(SOURCE, "oil_vs", s!("vs_5_0"))?;
                device.CreateVertexShader(&code, None, Some(&mut vs)).ok()?;
            }
            if precompiled::OIL_PS.is_empty()
                || device
                    .CreatePixelShader(precompiled::OIL_PS, None, Some(&mut ps))
                    .is_err()
            {
                let code = compile_hlsl(SOURCE, "oil_ps", s!("ps_5_0"))?;
                device.CreatePixelShader(&code, None, Some(&mut ps)).ok()?;
            }
        }
        let capacity = 32768;
        let (vertices, view) = create_structured_srv(device, size_of::<Vertex>() as u32, capacity)?;
        Some(Self {
            device: device.clone(),
            vs: vs?,
            ps: ps?,
            sampler: Some(create_linear_sampler(device)?),
            constants: Some(create_cbuffer(device, size_of::<Uniforms>() as u32)?),
            vertices,
            view: Some(view),
            capacity,
            plates: std::array::from_fn(|_| None),
        })
    }

    /// Install one layer in shader order. The caller can spread the uploads
    /// over multiple presents and release decoded pixels immediately.
    pub fn push_plate(&mut self, context: &ID3D11DeviceContext, source: &Pigment) -> Option<bool> {
        let slot = self.plates.iter().position(Option::is_none)?;
        self.plates[slot] = Some(upload(&self.device, context, source)?);
        Some(slot + 1 == PLATES)
    }

    pub fn belongs_to(&self, device: &ID3D11Device) -> bool {
        &self.device == device
    }

    /// Preserve GPUI's bindings. Its next batch rebinds the vertex and pixel
    /// shaders and topology. The dedicated stage slots are released here so
    /// the window never pins a discarded stage after a scene change.
    pub fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        params: &Uniforms,
        vertices: &[Vertex],
    ) -> Option<()> {
        let count = u32::try_from(vertices.len()).ok()?;
        if self.plates[PLATES - 1].is_none() || count == 0 || count % 3 != 0 || count > 1 << 20 {
            return None;
        }
        if count > self.capacity {
            let cap = count.next_power_of_two();
            let (buffer, view) =
                create_structured_srv(&self.device, size_of::<Vertex>() as u32, cap)?;
            self.vertices = buffer;
            self.view = Some(view);
            self.capacity = cap;
        }
        let region = D3D11_BOX {
            right: count * size_of::<Vertex>() as u32,
            bottom: 1,
            back: 1,
            ..Default::default()
        };
        update_buffer(ctx, self.constants.as_ref()?, bytemuck::bytes_of(params));
        let cb = std::slice::from_ref(&self.constants);
        unsafe {
            ctx.UpdateSubresource(
                &self.vertices,
                0,
                Some(&region),
                vertices.as_ptr().cast(),
                0,
                0,
            );
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.VSSetConstantBuffers(2, Some(cb));
            ctx.PSSetConstantBuffers(2, Some(cb));
            ctx.VSSetShaderResources(4, Some(std::slice::from_ref(&self.view)));
            ctx.PSSetShaderResources(5, Some(&self.plates));
            ctx.PSSetSamplers(1, Some(std::slice::from_ref(&self.sampler)));
            ctx.Draw(count, 0);
            ctx.VSSetConstantBuffers(2, Some(&[None]));
            ctx.PSSetConstantBuffers(2, Some(&[None]));
            ctx.VSSetShaderResources(4, Some(&[None]));
            ctx.PSSetShaderResources(5, Some(&[const { None }; PLATES]));
            ctx.PSSetSamplers(1, Some(&[None]));
        }
        Some(())
    }
}

//! Full-bleed lyric scenes, rendered directly to the current GPUI target.
use super::{
    compile_hlsl, create_cbuffer, create_linear_sampler, oil_stage, precompiled, update_buffer,
};
use bytemuck::{Pod, Zeroable};
use windows::{
    Win32::Graphics::{Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D11::*},
    core::s,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Film {
    Portico,
    Sleeve,
    Mad,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Projection {
    pub screen: [f32; 4],
    pub rect: [f32; 4],
    pub crop: [f32; 4],
    pub camera: [f32; 4],
    pub motion: [f32; 4],
    pub words: [f32; 4],
    pub ink: [[f32; 4]; 4],
}

pub struct Projector {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    constants: Option<ID3D11Buffer>,
    sampler: Option<ID3D11SamplerState>,
    stone: Option<ID3D11ShaderResourceView>,
}

impl Projector {
    pub fn new(device: &ID3D11Device, film: Film) -> Option<Self> {
        macro_rules! fragment {
            ($name:ident,$path:literal) => {
                (
                    precompiled::$name,
                    concat!(
                        include_str!("../reels/stage.hlsl"),
                        "\n",
                        include_str!($path)
                    ),
                )
            };
        }
        let (compiled, source) = match film {
            Film::Portico => fragment!(PORTICO_PS, "../reels/portico.hlsl"),
            Film::Sleeve => fragment!(SLEEVE_PS, "../reels/sleeve.hlsl"),
            Film::Mad => fragment!(MAD_PS, "../reels/mad.hlsl"),
        };
        let (mut vs, mut ps) = (None, None);
        unsafe {
            if precompiled::REEL_VS.is_empty()
                || device
                    .CreateVertexShader(precompiled::REEL_VS, None, Some(&mut vs))
                    .is_err()
            {
                let v = compile_hlsl(
                    include_str!("../reels/stage.hlsl"),
                    "stage_vs",
                    s!("vs_5_0"),
                )?;
                device.CreateVertexShader(&v, None, Some(&mut vs)).ok()?;
            }
            if compiled.is_empty()
                || device
                    .CreatePixelShader(compiled, None, Some(&mut ps))
                    .is_err()
            {
                let p = compile_hlsl(source, "stage_ps", s!("ps_5_0"))?;
                device.CreatePixelShader(&p, None, Some(&mut ps)).ok()?;
            }
        }
        Some(Self {
            device: device.clone(),
            vertex: vs?,
            fragment: ps?,
            constants: Some(create_cbuffer(device, size_of::<Projection>() as u32)?),
            sampler: if film == Film::Portico {
                Some(create_linear_sampler(device)?)
            } else {
                None
            },
            stone: None,
        })
    }

    pub fn belongs_to(&self, d: &ID3D11Device) -> bool {
        &self.device == d
    }

    pub fn set_stone(
        &mut self,
        ctx: &ID3D11DeviceContext,
        atlas: &oil_stage::Pigment,
    ) -> Option<()> {
        self.stone = Some(oil_stage::upload(&self.device, ctx, atlas)?);
        Some(())
    }

    pub fn project(&self, ctx: &ID3D11DeviceContext, params: &Projection) {
        update_buffer(
            ctx,
            self.constants.as_ref().unwrap(),
            bytemuck::bytes_of(params),
        );
        let cb = Some(std::slice::from_ref(&self.constants));
        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(&self.fragment, None);
            ctx.VSSetConstantBuffers(2, cb);
            ctx.PSSetConstantBuffers(2, cb);
            if self.stone.is_some() {
                ctx.PSSetShaderResources(5, Some(std::slice::from_ref(&self.stone)));
                ctx.PSSetSamplers(1, Some(std::slice::from_ref(&self.sampler)));
            }
            ctx.Draw(6, 0);
            ctx.VSSetConstantBuffers(2, Some(&[None]));
            ctx.PSSetConstantBuffers(2, Some(&[None]));
            if self.stone.is_some() {
                ctx.PSSetShaderResources(5, Some(&[None]));
                ctx.PSSetSamplers(1, Some(&[None]));
            }
        }
    }
}

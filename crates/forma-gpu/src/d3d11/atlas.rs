//! Procedural music atlas drawn into the current GPUI render target.
use super::{compile_hlsl, create_cbuffer, precompiled, update_buffer};
use bytemuck::{Pod, Zeroable};
use windows::{
    Win32::Graphics::{Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D11::*},
    core::s,
};

/// Matches atlas.hlsl at b2. The first three rows are also read by stage_vs.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct AtlasParams {
    pub screen: [f32; 4],
    pub rect: [f32; 4],
    pub crop: [f32; 4],
    pub camera: [f32; 4],
    pub detail: [f32; 4],
    pub regions: [[f32; 4]; 8],
    pub tones: [[f32; 4]; 8],
    pub hills: [[f32; 4]; 32],
}

const _: () = assert!(size_of::<AtlasParams>() == 53 * 16);

pub struct AtlasPass {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    constants: Option<ID3D11Buffer>,
}

impl AtlasPass {
    pub fn new(device: &ID3D11Device) -> Option<Self> {
        let (mut vs, mut ps) = (None, None);
        unsafe {
            if precompiled::REEL_VS.is_empty()
                || device
                    .CreateVertexShader(precompiled::REEL_VS, None, Some(&mut vs))
                    .is_err()
            {
                let code = compile_hlsl(
                    include_str!("../reels/stage.hlsl"),
                    "stage_vs",
                    s!("vs_5_0"),
                )?;
                device.CreateVertexShader(&code, None, Some(&mut vs)).ok()?;
            }
            if precompiled::ATLAS_PS.is_empty()
                || device
                    .CreatePixelShader(precompiled::ATLAS_PS, None, Some(&mut ps))
                    .is_err()
            {
                let code = compile_hlsl(include_str!("../atlas.hlsl"), "atlas_ps", s!("ps_5_0"))?;
                device.CreatePixelShader(&code, None, Some(&mut ps)).ok()?;
            }
        }
        Some(Self {
            device: device.clone(),
            vertex: vs?,
            fragment: ps?,
            constants: Some(create_cbuffer(device, size_of::<AtlasParams>() as u32)?),
        })
    }

    pub fn belongs_to(&self, device: &ID3D11Device) -> bool {
        &self.device == device
    }

    pub fn draw(&self, ctx: &ID3D11DeviceContext, params: &AtlasParams) {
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
            ctx.Draw(6, 0);
            ctx.VSSetConstantBuffers(2, Some(&[None]));
            ctx.PSSetConstantBuffers(2, Some(&[None]));
        }
    }
}

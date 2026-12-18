//! Full-bleed lyric scenes, rendered directly to the current GPUI target.
use super::{compile_hlsl, create_cbuffer, precompiled, update_buffer};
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
    Coast,
    #[cfg(feature = "cinema-preview")]
    Orbit,
    #[cfg(feature = "cinema-preview")]
    Journal,
    #[cfg(feature = "mad-studies")]
    Study,
}

impl Film {
    pub const COUNT: usize =
        4 + 2 * cfg!(feature = "cinema-preview") as usize + cfg!(feature = "mad-studies") as usize;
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
    pub edit: [f32; 4],
    pub syllable: [f32; 4],
    pub cinema: [f32; 4],
    pub lens: [f32; 4],
}

pub struct Projector {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    constants: Option<ID3D11Buffer>,
    #[cfg(feature = "cinema-preview")]
    plates: Option<Plates>,
}

fn pixel_shader(device: &ID3D11Device, compiled: &[u8], source: &str) -> Option<ID3D11PixelShader> {
    let mut ps = None;
    unsafe {
        if compiled.is_empty()
            || device
                .CreatePixelShader(compiled, None, Some(&mut ps))
                .is_err()
        {
            let p = compile_hlsl(source, "stage_ps", s!("ps_5_0"))?;
            device.CreatePixelShader(&p, None, Some(&mut ps)).ok()?;
        }
    }
    ps
}

#[cfg(feature = "cinema-preview")]
struct Plates {
    views: [Option<ID3D11ShaderResourceView>; 3],
    count: usize,
    sampler: Option<ID3D11SamplerState>,
}

#[cfg(feature = "cinema-preview")]
impl Plates {
    fn load(device: &ID3D11Device, film: Film) -> Option<(ID3D11PixelShader, Self)> {
        // Use the exact shader fed to fxc, including its variant definition,
        // for the portable runtime compiler path as well.
        let (files, code, source) = match film {
            Film::Portico => (
                precompiled::ROMA_PLATES?,
                precompiled::PORTICO_CINEMA_PS,
                include_str!(concat!(env!("OUT_DIR"), "/PORTICO_CINEMA_PS.hlsl")),
            ),
            Film::Coast => (
                precompiled::COAST_PLATES?,
                precompiled::COAST_CINEMA_PS,
                include_str!(concat!(env!("OUT_DIR"), "/COAST_CINEMA_PS.hlsl")),
            ),
            _ => return None,
        };
        let mut views = [None, None, None];
        for (slot, &bytes) in views.iter_mut().zip(files) {
            let image = image::load_from_memory(bytes).ok()?.into_rgba8();
            // The scene shaders expect display-space colours, not linearised sRGB.
            let texture = super::create_tex2d(
                device,
                image.width(),
                image.height(),
                windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
                D3D11_BIND_SHADER_RESOURCE.0 as u32,
                D3D11_USAGE_IMMUTABLE,
                Some(image.as_raw()),
            )?;
            *slot = Some(super::create_srv(device, &texture)?);
        }
        let sampler = Some(super::create_linear_sampler(device)?);
        Some((
            pixel_shader(device, code, source)?,
            Self {
                views,
                count: files.len(),
                sampler,
            },
        ))
    }

    fn draw(&self, ctx: &ID3D11DeviceContext) {
        let mut old_views = [None, None, None];
        let mut old_sampler = [None];
        unsafe {
            ctx.PSGetShaderResources(4, Some(&mut old_views[..self.count]));
            ctx.PSGetSamplers(4, Some(&mut old_sampler));
            ctx.PSSetShaderResources(4, Some(&self.views[..self.count]));
            ctx.PSSetSamplers(4, Some(std::slice::from_ref(&self.sampler)));
            ctx.Draw(6, 0);
            ctx.PSSetSamplers(4, Some(&old_sampler));
            ctx.PSSetShaderResources(4, Some(&old_views[..self.count]));
        }
    }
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
            Film::Coast => fragment!(COAST_PS, "../reels/coast.hlsl"),
            #[cfg(feature = "cinema-preview")]
            Film::Orbit => fragment!(ORBIT_PS, "../reels/constellation.hlsl"),
            #[cfg(feature = "cinema-preview")]
            Film::Journal => fragment!(JOURNAL_PS, "../reels/journal.hlsl"),
            #[cfg(feature = "mad-studies")]
            Film::Study => fragment!(STUDIES_PS, "../reels/studies.hlsl"),
        };
        let mut vs = None;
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
        }
        #[cfg(feature = "cinema-preview")]
        let (fragment, plates) = match Plates::load(device, film) {
            Some((fragment, plates)) => (fragment, Some(plates)),
            None => (pixel_shader(device, compiled, source)?, None),
        };
        #[cfg(not(feature = "cinema-preview"))]
        let fragment = pixel_shader(device, compiled, source)?;
        Some(Self {
            device: device.clone(),
            vertex: vs?,
            fragment,
            constants: Some(create_cbuffer(device, size_of::<Projection>() as u32)?),
            #[cfg(feature = "cinema-preview")]
            plates,
        })
    }

    pub fn belongs_to(&self, d: &ID3D11Device) -> bool {
        &self.device == d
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
            #[cfg(feature = "cinema-preview")]
            if let Some(plates) = &self.plates {
                plates.draw(ctx);
            } else {
                ctx.Draw(6, 0);
            }
            #[cfg(not(feature = "cinema-preview"))]
            ctx.Draw(6, 0);
            ctx.VSSetConstantBuffers(2, Some(&[None]));
            ctx.PSSetConstantBuffers(2, Some(&[None]));
        }
    }
}

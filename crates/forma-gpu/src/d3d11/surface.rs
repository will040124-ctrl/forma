//! Window-owned, one-pass glass. Only an existing, pre-blurred stage can be
//! uploaded. No access to the swap chain, desktop capture or GPU readback.
use super::{
    compile_hlsl, create_cbuffer, create_linear_sampler, create_srv, create_tex2d, precompiled,
    update_buffer, update_tex2d,
};
use bytemuck::{Pod, Zeroable};
use forma_material::{SurfaceInset, SurfaceMaterial, SurfaceMaterialConfig};
use std::sync::{Arc, Weak};
mod porcelain;
pub use porcelain::{FIELD_SIZE, PorcelainParams};
use windows::{
    Win32::Graphics::{
        Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D11::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    core::s,
};

pub use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device as Device, ID3D11DeviceContext as DeviceContext,
};

/// The first three rows match the shared clipped quad vertex shader.
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct SurfaceParams {
    pub screen: [f32; 4],
    pub rect: [f32; 4],
    pub crop: [f32; 4],
    stage: [f32; 4],
    body: [f32; 4],
    optics: [f32; 4],
    lens: [f32; 4],
    haze_a: [f32; 4],
    haze_b: [f32; 4],
    finish: [f32; 4],
    lighting: [f32; 4],
    relief: [f32; 4],
    section: [f32; 4],
    glass: [f32; 4],
}

const _: () = assert!(size_of::<SurfaceParams>() == 14 * 16);

fn rgb(hex: u32, alpha: f32) -> [f32; 4] {
    let [_, r, g, b] = hex.to_be_bytes();
    [r as f32 / 255., g as f32 / 255., b as f32 / 255., alpha]
}

impl SurfaceParams {
    /// An inset receives the parent's light. Keep the stage empty so there
    /// can never be a second texture upload or blur for the same area.
    pub fn inset(profile: SurfaceInset, dpi: f32, radius: f32) -> Self {
        Self {
            screen: [0., 0., 0., radius * dpi],
            body: rgb(profile.floor, profile.coverage),
            optics: [dpi, 0., 0., 0.],
            haze_a: rgb(profile.shade, profile.occlusion),
            lighting: [-0.6, -0.8, 0., 0.],
            relief: [1., profile.softness, profile.reflection, 0.],
            section: [profile.lift, profile.polish, 0., 0.],
            ..Default::default()
        }
    }

    pub fn new(
        config: SurfaceMaterialConfig,
        light: bool,
        dpi: f32,
        radius: f32,
        stage: [f32; 4],
        illumination: [f32; 3],
    ) -> Self {
        let t = config.resolve(light);
        let matte = config.material == SurfaceMaterial::CeramicMatte;
        let fluted = config.material == SurfaceMaterial::FlutedRibbed;
        // The sign selects ink contrast, the magnitude is the transition.
        let protection = if config.sample.is_some() { 0. } else { config.contrast_protection() };
        let ink = if config.body_opacity.is_some() {
            -protection
        } else {
            protection
        };
        let [x, y, proximity] = illumination;
        let (bevel, polish) = match config.material {
            SurfaceMaterial::DichroicOpal => (4.6, 0.88),
            SurfaceMaterial::PrismLiquid => (5.2, 0.98),
            SurfaceMaterial::AtmosphericSmoke => (3.85, 0.62),
            SurfaceMaterial::DewFrost => (3.6, 0.40),
            SurfaceMaterial::FlutedRibbed => (4.2, 0.75),
            SurfaceMaterial::CeramicMatte => (2.9, 0.20),
        };
        let (depth, hover) = config.sample.map_or((-1., 0.), |s| (s.depth, s.hover));
        Self {
            screen: [0., 0., 0., radius * dpi],
            stage,
            body: rgb(t.body_rgb, t.body_alpha),
            optics: [
                dpi,
                light as u8 as f32,
                t.backdrop_tint_alpha,
                t.refract_scale - 1.,
            ],
            lens: [t.rim_lip * dpi, t.dispersion, t.iridescence, t.frost_grain],
            haze_a: rgb(t.bloom_colors[0], t.bloom_strength),
            haze_b: rgb(t.bloom_colors[1], matte as u8 as f32),
            finish: [
                if fluted { t.flute_count as f32 } else { 0. },
                t.flute_contrast,
                t.rim_width,
                t.rim_alpha,
            ],
            lighting: [x, y, proximity, ink],
            relief: [0., config.unbacked_content_alpha(t.body_alpha), 0., config.readability],
            section: [bevel, polish, depth, hover],
            glass: config.glass.map_or([0.; 4], |g| {
                [1., g.highlights, g.backdrop_mix[0], g.backdrop_mix[1]]
            }),
            ..Default::default()
        }
    }
}

/// The image allocation identifies immutable pixels, independently of
/// producer stamps. Only a weak reference survives the draw.
pub struct Backdrop<'a, Image> {
    pub owner: &'a Arc<Image>,
    pub size: [u32; 2],
    pub bgra: &'a [u8],
}

// Two live producers (wallpaper and stage) share this per-window budget.
// One uncompressed 3840 x 2160 frame fits. A larger input uses the same
// unbacked path as an unavailable frame, before any allocation or upload.
const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;

struct UploadedFrame<Image> {
    owner: Weak<Image>,
    size: [u32; 2],
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
}

pub struct SurfacePass<Image> {
    device: Device,
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    sources: Vec<UploadedFrame<Image>>,
    glaze: Option<porcelain::Glaze>,
}

impl<Image> SurfacePass<Image> {
    pub fn new(device: &Device) -> Option<Self> {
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
            if precompiled::SURFACE_PS.is_empty()
                || device
                    .CreatePixelShader(precompiled::SURFACE_PS, None, Some(&mut ps))
                    .is_err()
            {
                let code =
                    compile_hlsl(include_str!("../surface.hlsl"), "surface_ps", s!("ps_5_0"))?;
                device.CreatePixelShader(&code, None, Some(&mut ps)).ok()?;
            }
        }
        Some(Self {
            device: device.clone(),
            vertex: vs?,
            fragment: ps?,
            constants: create_cbuffer(device, size_of::<SurfaceParams>() as u32)?,
            sampler: create_linear_sampler(device)?,
            sources: Vec::with_capacity(2),
            glaze: None,
        })
    }

    pub fn belongs_to(&self, device: &Device) -> bool {
        &self.device == device
    }

    fn upload(
        &mut self,
        ctx: &DeviceContext,
        frame: Backdrop<'_, Image>,
    ) -> Option<ID3D11ShaderResourceView> {
        let [width, height] = frame.size;
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if len == 0
            || len > MAX_CACHE_BYTES
            || len != frame.bgra.len()
            || width.max(height) > D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION
        {
            return None;
        }
        // Oldest first. The weak reference keeps the allocation address
        // unique without retaining the frame pixels or the producer.
        if let Some(index) = self
            .sources
            .iter()
            .position(|s| s.owner.as_ptr() == Arc::as_ptr(frame.owner) && s.size == frame.size)
        {
            let last = self.sources.len() - 1;
            self.sources.swap(index, last);
            return Some(self.sources[last].view.clone());
        }

        // Reuse a released video frame before evicting a still-live wallpaper,
        // including when the two feeds happen to have the same dimensions.
        let mut spare = None;
        while !self.sources.is_empty() {
            let expired = self
                .sources
                .iter()
                .position(|s| s.owner.strong_count() == 0);
            let bytes: usize = self
                .sources
                .iter()
                .map(|s| s.size[0] as usize * s.size[1] as usize * 4)
                .sum();
            if expired.is_none() && self.sources.len() < 2 && bytes + len <= MAX_CACHE_BYTES {
                break;
            }
            let old = self.sources.remove(expired.unwrap_or(0));
            if old.size == frame.size {
                spare = Some(old);
            }
        }
        if let Some(mut old) = spare {
            update_tex2d(ctx, &old.texture, width, frame.bgra);
            old.owner = Arc::downgrade(frame.owner);
            let view = old.view.clone();
            self.sources.push(old);
            return Some(view);
        }
        let texture = create_tex2d(
            &self.device,
            width,
            height,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            Some(frame.bgra),
        )?;
        let view = create_srv(&self.device, &texture)?;
        self.sources.push(UploadedFrame {
            owner: Arc::downgrade(frame.owner),
            size: frame.size,
            texture,
            view: view.clone(),
        });
        Some(view)
    }

    pub fn draw(
        &mut self,
        ctx: &DeviceContext,
        mut params: SurfaceParams,
        frame: Option<Backdrop<'_, Image>>,
    ) {
        let view = frame
            .filter(|_| params.optics[3] > 0. || params.glass[0] > 0.)
            .and_then(|frame| self.upload(ctx, frame));
        if view.is_none() {
            params.stage = [0.; 4];
            // A removed stage may never be replaced. Preserve other live
            // images used by neighbouring cards in the same window.
            self.sources.retain(|s| s.owner.strong_count() != 0);
        }
        update_buffer(ctx, &self.constants, bytemuck::bytes_of(&params));
        self.submit(ctx, &self.fragment, &self.constants, view);
    }

    fn submit(
        &self,
        ctx: &DeviceContext,
        fragment: &ID3D11PixelShader,
        constants: &ID3D11Buffer,
        view: Option<ID3D11ShaderResourceView>,
    ) {
        let cb = [Some(constants.clone())];
        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            ctx.PSSetShader(fragment, None);
            ctx.VSSetConstantBuffers(2, Some(&cb));
            ctx.PSSetConstantBuffers(2, Some(&cb));
            if let Some(view) = view {
                ctx.PSSetShaderResources(4, Some(&[Some(view)]));
                ctx.PSSetSamplers(4, Some(&[Some(self.sampler.clone())]));
                ctx.Draw(6, 0);
                ctx.PSSetShaderResources(4, Some(&[None]));
                ctx.PSSetSamplers(4, Some(&[None]));
            } else {
                ctx.Draw(6, 0);
            }
            ctx.VSSetConstantBuffers(2, Some(&[None]));
            ctx.PSSetConstantBuffers(2, Some(&[None]));
        }
    }
}

#[cfg(test)]
mod tests;

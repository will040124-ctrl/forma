//! Additional pixel program on the window's existing material pass. Only
//! the immutable transport field and its own small uniform buffer are new.
use super::*;
use forma_material::{Porcelain, PorcelainShape};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;

pub const FIELD_SIZE: [u32; 2] = [1024, 1976];

#[derive(Clone, Copy, Default, Pod, Zeroable)]
#[repr(C)]
pub struct PorcelainParams {
    pub screen: [f32; 4],
    pub rect: [f32; 4],
    pub crop: [f32; 4],
    inset: [f32; 4],
    profile: [f32; 4],
    paper: [f32; 4],
    response: [f32; 4],
    joint: [f32; 4],
}

const _: () = assert!(size_of::<PorcelainParams>() == 8 * 16);

impl PorcelainParams {
    pub fn new(control: Porcelain, light: bool, pointer: [f32; 2]) -> Self {
        let profile = match control.shape {
            PorcelainShape::Segment { first, last } => {
                [0., first as u8 as f32, last as u8 as f32, 0.]
            }
            PorcelainShape::Command => [1., 1., 1., 0.],
            PorcelainShape::Floating => [2., 1., 1., 0.],
            PorcelainShape::Fader => [3., 1., 1., 0.],
            PorcelainShape::Switch { position } => [4., 1., 1., position],
        };
        let [_, r, g, b] = SurfaceMaterial::CeramicMatte
            .tokens(light)
            .body_rgb
            .to_be_bytes();
        // Calibrated offsets from CeramicMatte to the undecorated studio
        // plate. The key pigment itself lives in the transport field.
        let glaze = if light {
            [-8. / 255., -7. / 255., -2. / 255.]
        } else {
            [10. / 255., 6. / 255., 0.]
        };
        Self {
            screen: [0., 0., 0., control.opacity],
            inset: control.padding(),
            profile,
            paper: [
                r as f32 / 255. + glaze[0],
                g as f32 / 255. + glaze[1],
                b as f32 / 255. + glaze[2],
                light as u8 as f32,
            ],
            response: [control.depth, control.hover, pointer[0], pointer[1]],
            joint: [control.depth, control.depth, 0., 0.],
            ..Default::default()
        }
    }

    pub fn set_neighbours(&mut self, depth: [f32; 2]) {
        self.joint[..2].copy_from_slice(&depth);
    }
}

pub(super) struct Glaze {
    program: ID3D11PixelShader,
    constants: ID3D11Buffer,
    fields: [Option<ID3D11ShaderResourceView>; 2],
}

impl Glaze {
    fn new(device: &Device) -> Option<Self> {
        let mut program = None;
        unsafe {
            if precompiled::PORCELAIN_PS.is_empty()
                || device
                    .CreatePixelShader(precompiled::PORCELAIN_PS, None, Some(&mut program))
                    .is_err()
            {
                let code = compile_hlsl(
                    include_str!("../../porcelain.hlsl"),
                    "porcelain_ps",
                    s!("ps_5_0"),
                )?;
                device
                    .CreatePixelShader(&code, None, Some(&mut program))
                    .ok()?;
            }
        }
        Some(Self {
            program: program?,
            constants: create_cbuffer(device, size_of::<PorcelainParams>() as u32)?,
            fields: [None, None],
        })
    }

    fn upload(device: &Device, pixels: Vec<u8>) -> Option<ID3D11ShaderResourceView> {
        let [w, h] = FIELD_SIZE;
        if pixels.len() != (w * h * 4) as usize {
            return None;
        }
        let field = create_tex2d(
            device,
            w,
            h,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_IMMUTABLE,
            Some(&pixels),
        )?;
        create_srv(device, &field)
    }
}

impl<Image> SurfacePass<Image> {
    /// Upload once per device and finish. Only allocate the other field when
    /// the user actually switches themes. Backdrop caching remains independent.
    pub fn draw_porcelain(
        &mut self,
        ctx: &DeviceContext,
        params: PorcelainParams,
        load: impl FnOnce(bool) -> Option<Vec<u8>>,
    ) -> bool {
        if self.glaze.is_none() {
            self.glaze = Glaze::new(&self.device);
        }
        let light = params.paper[3] > 0.5;
        let index = usize::from(light);
        if let Some(glaze) = &mut self.glaze
            && glaze.fields[index].is_none()
        {
            glaze.fields[index] =
                load(light).and_then(|pixels| Glaze::upload(&self.device, pixels));
        }
        let Some(glaze) = &self.glaze else {
            return false;
        };
        let Some(view) = glaze.fields[index].clone() else {
            return false;
        };
        update_buffer(ctx, &glaze.constants, bytemuck::bytes_of(&params));
        self.submit(ctx, &glaze.program, &glaze.constants, Some(view));
        true
    }
}

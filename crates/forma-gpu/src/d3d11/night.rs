//! Side-window rain drawn on the GPUI device. The worker owns the physical
//! simulation. Only contact geometry and a half-size R8 ink mask cross threads.
use super::*;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, ID3D11PixelShader, ID3D11VertexShader};

const TILE: u32 = 16;
type Contact = [f32; 8];

#[derive(Default)]
pub struct Simulation {
    pane: Option<([u32; 2], rain::Pane)>,
}

pub struct Frame {
    size: [u32; 2],
    marks: Vec<Contact>,
    bins: Vec<u32>,
    weather: NebbiaWeatherCb,
    drops: Vec<Drop>,
    mask: Vec<u8>,
    blur_stamp: Option<u64>,
}

impl Simulation {
    pub fn prepare(
        &mut self,
        size: [u32; 2],
        settings: NebbiaSettings,
        wipe: Option<NebbiaWipe<'_>>,
        blur_stamp: Option<u64>,
    ) -> Option<Frame> {
        let [w, h] = size;
        if settings.mode != NebbiaMode::RainyNight || w.min(h) == 0 || w.max(h) > 1440 {
            return None;
        }
        if self.pane.as_ref().is_none_or(|(s, _)| *s != size) {
            self.pane = Some((size, rain::Pane::new(w, h)));
        }
        let marks = self.pane.as_mut()?.1.contacts(settings.seconds);
        let bins = tile_indices(&marks, size);
        let (mask, drops) = match wipe {
            Some(ink) => {
                if [ink.width, ink.height] != mask_size(size)
                    || ink.mask.len() != (ink.width * ink.height) as usize
                {
                    return None;
                }
                (
                    ink.mask.to_vec(),
                    ink.extra_drops[..ink.extra_drops.len().min(MAX_TOTAL_DROPS)].to_vec(),
                )
            }
            None => (Vec::new(), Vec::new()),
        };
        Some(Frame {
            size,
            marks,
            bins,
            mask,
            weather: NebbiaWeatherCb {
                seconds: settings.seconds,
                cover_mix: 0.,
                aspect: w as f32 / h as f32,
                fog_recovery: settings.fog_recovery.clamp(3., 16.),
                spotlight: wipe.map_or([0.5, 0.42, 0.22, 0.], |v| v.spotlight),
                ambient_drops: 0,
                total_drops: drops.len() as u32,
                has_wipe: f32::from(wipe.is_some()),
                side_window: 1.,
            },
            drops,
            blur_stamp,
        })
    }
}

fn mask_size([w, h]: [u32; 2]) -> [u32; 2] {
    [(w / 2).max(160), (h / 2).max(90)]
}

// Prefix sums keep dense trails lossless without a fixed per-tile capacity.
fn tile_indices(marks: &[Contact], [w, h]: [u32; 2]) -> Vec<u32> {
    let cols = w.div_ceil(TILE);
    let count = (cols * h.div_ceil(TILE)) as usize;
    let mut offsets = vec![0u32; count + 1];
    let visit = |emit: &mut dyn FnMut(usize, u32)| {
        for (i, &[x, y, r, _, stretch, ..]) in marks.iter().enumerate() {
            let extent = r * stretch.max(1.) * 1.42 + 1.;
            let x0 = (x - extent) as u32 / TILE;
            let y0 = (y - extent) as u32 / TILE;
            let x1 = ((x + extent) as u32).min(w).div_ceil(TILE);
            let y1 = ((y + extent) as u32).min(h).div_ceil(TILE);
            for row in y0..y1 {
                for col in x0..x1 {
                    emit((row * cols + col) as usize, i as u32);
                }
            }
        }
    };
    visit(&mut |t, _| offsets[t + 1] += 1);
    offsets[0] = offsets.len() as u32;
    for i in 1..=count {
        offsets[i] += offsets[i - 1];
    }
    let mut data = Vec::with_capacity(offsets[count] as usize);
    data.extend_from_slice(&offsets);
    data.resize(offsets[count] as usize, 0);
    visit(&mut |t, i| {
        data[offsets[t] as usize] = i;
        offsets[t] += 1;
    });
    data
}

struct Stream {
    buffer: ID3D11Buffer,
    view: ID3D11ShaderResourceView,
    capacity: u32,
}

impl Stream {
    fn upload<T: Pod>(
        slot: &mut Option<Self>,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        data: &[T],
    ) -> Option<ID3D11ShaderResourceView> {
        let count = u32::try_from(data.len()).ok()?;
        let stride = size_of::<T>() as u32;
        if slot.as_ref().is_none_or(|s| s.capacity < count) {
            let capacity = count.max(1).checked_next_power_of_two()?;
            capacity.checked_mul(stride)?;
            let (buffer, view) = create_structured_srv(device, stride, capacity)?;
            *slot = Some(Self {
                buffer,
                view,
                capacity,
            });
        }
        let stream = slot.as_ref()?;
        if count > 0 {
            let region = D3D11_BOX {
                right: count * stride,
                bottom: 1,
                back: 1,
                ..Default::default()
            };
            unsafe {
                ctx.UpdateSubresource(&stream.buffer, 0, Some(&region), data.as_ptr().cast(), 0, 0)
            };
        }
        Some(stream.view.clone())
    }
}

struct Surface {
    srv: ID3D11ShaderResourceView,
    uav: ID3D11UnorderedAccessView,
}

impl Surface {
    fn new(device: &ID3D11Device, [w, h]: [u32; 2]) -> Option<Self> {
        let texture = create_tex2d(
            device,
            w,
            h,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            (D3D11_BIND_UNORDERED_ACCESS | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        Some(Self {
            srv: create_srv(device, &texture)?,
            uav: create_uav(device, &texture)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bins_cover_partial_tiles_without_truncating_dense_wakes() {
        let marks = vec![[15., 15., 5., 0., 1., 0., 0., 0.]; 311];
        let bins = tile_indices(&marks, [17, 19]);
        for tile in 0..4 {
            let indices = &bins[bins[tile] as usize..bins[tile + 1] as usize];
            assert!(indices.iter().copied().eq(0..311));
        }
    }

    #[test]
    fn window_film_matches_reference_after_resize_and_glass_is_small() {
        let Some(gpu) = GpuContext::shared() else {
            return;
        };
        let mut stage = Stage::new(&gpu.device).expect("night pipeline");
        let mut simulation = Simulation::default();
        let ctx = gpu.ctx.lock().unwrap();
        for [w, h] in [[317, 191], [1280, 728], [960, 544]] {
            let mut reference = rain::Pane::new(w, h);
            // Only this comparison test stages a full-resolution water film.
            let target = D3D11Target::new(&gpu.device, w, h).unwrap();
            for seconds in [0., 0.2, 0.31] {
                let settings = NebbiaSettings {
                    seconds,
                    ..Default::default()
                };
                let frame = simulation
                    .prepare([w, h], settings, None, Some(42))
                    .unwrap();
                stage.render(&ctx, &frame).unwrap();
                let film = &stage.targets.as_ref().unwrap().film;
                let resource = unsafe { film.srv.GetResource().unwrap() };
                unsafe { ctx.CopyResource(&target.tex, &resource) };
                let pixels = target.readback(&ctx).unwrap();
                let cpu = reference.frame(seconds);
                let diff = pixels
                    .iter()
                    .zip(cpu)
                    .filter(|(a, b)| a.abs_diff(**b) > 1)
                    .count();
                assert!(
                    diff < cpu.len() / 10000,
                    "{w}x{h} at {seconds}: {diff} divergent channels"
                );
                let glass = stage
                    .poll_glass(&ctx)
                    .expect("glass after the readback fence");
                assert!(glass.width <= 120 && glass.stamp == 42);
                assert!(glass.rgba.chunks_exact(4).any(|p| p[2] > 32 && p[3] == 255));
            }
        }
    }
}

struct Targets {
    size: [u32; 2],
    film: Surface,
    scene: Surface,
    wipe: ID3D11Texture2D,
    wipe_srv: ID3D11ShaderResourceView,
    glass: Pyramid,
    pending: Option<u64>,
}

impl Targets {
    fn new(device: &ID3D11Device, size: [u32; 2]) -> Option<Self> {
        let [w, h] = size;
        let [mw, mh] = mask_size(size);
        let wipe = create_tex2d(
            device,
            mw,
            mh,
            DXGI_FORMAT_R8_UNORM,
            D3D11_BIND_SHADER_RESOURCE.0 as u32,
            D3D11_USAGE_DEFAULT,
            None,
        )?;
        let scene = Surface::new(device, size)?;
        let bw = w.min(480);
        let bh = (h * bw / w).max(1);
        Some(Self {
            size,
            film: Surface::new(device, size)?,
            wipe_srv: create_srv(device, &wipe)?,
            wipe,
            glass: Pyramid::new(device, bw, bh, Some(&scene.srv))?,
            scene,
            pending: None,
        })
    }

    // Glass controls sample a tiny blurred copy. Only map an earlier copy,
    // never wait on this frame and never stage the full-size scene.
    fn poll(&mut self, ctx: &ID3D11DeviceContext) -> Option<Arc<BlurredBackdrop>> {
        let stamp = self.pending?;
        let target = &self.glass.target;
        let rgba = match target.map_pixels(ctx, D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32) {
            Ok(bytes) => bytes,
            Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return None,
            Err(_) => {
                self.pending = None;
                return None;
            }
        };
        self.pending = None;
        Some(Arc::new(BlurredBackdrop {
            width: target.width,
            height: target.height,
            rgba,
            stamp,
        }))
    }
}

pub struct Stage {
    device: ID3D11Device,
    film_cs: ID3D11ComputeShader,
    glass_cs: ID3D11ComputeShader,
    down: ID3D11ComputeShader,
    up: ID3D11ComputeShader,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    camera: ID3D11Buffer,
    weather: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    marks: Option<Stream>,
    bins: Option<Stream>,
    drops: Option<Stream>,
    targets: Option<Targets>,
}
impl Stage {
    pub fn new(device: &ID3D11Device) -> Option<Self> {
        const SOURCE: &str = include_str!("../rain_stage.hlsl");
        const GLASS: &str = include_str!("../dual_kawase.hlsl");
        let mut vs = None;
        let mut ps = None;
        unsafe {
            if precompiled::RAIN_VS.is_empty()
                || device
                    .CreateVertexShader(precompiled::RAIN_VS, None, Some(&mut vs))
                    .is_err()
            {
                let bytes = compile_hlsl(SOURCE, "rain_vs", s!("vs_5_0"))?;
                device
                    .CreateVertexShader(&bytes, None, Some(&mut vs))
                    .ok()?;
            }
            if precompiled::RAIN_PS.is_empty()
                || device
                    .CreatePixelShader(precompiled::RAIN_PS, None, Some(&mut ps))
                    .is_err()
            {
                let bytes = compile_hlsl(SOURCE, "rain_ps", s!("ps_5_0"))?;
                device.CreatePixelShader(&bytes, None, Some(&mut ps)).ok()?;
            }
        }
        Some(Self {
            device: device.clone(),
            film_cs: load_cs(device, precompiled::FILM_CS, SOURCE, "film_cs")?,
            glass_cs: load_cs(
                device,
                precompiled::NEBBIA_CS,
                include_str!("../nebbia_glass.hlsl"),
                "main",
            )?,
            down: load_cs(device, precompiled::KAWASE_DOWN_CS, GLASS, "down")?,
            up: load_cs(device, precompiled::KAWASE_UP_CS, GLASS, "up")?,
            vs: vs?,
            ps: ps?,
            camera: create_cbuffer(device, 48)?,
            weather: create_cbuffer(device, size_of::<NebbiaWeatherCb>() as u32)?,
            sampler: create_linear_sampler(device)?,
            marks: None,
            bins: None,
            drops: None,
            targets: None,
        })
    }

    pub fn belongs_to(&self, device: &ID3D11Device) -> bool {
        &self.device == device
    }

    /// Keep only the window device and size-independent shader state.
    pub fn release_surfaces(&mut self) {
        self.targets = None;
        self.marks = None;
        self.bins = None;
        self.drops = None;
    }

    pub fn render(&mut self, ctx: &ID3D11DeviceContext, frame: &Frame) -> Option<()> {
        let [w, h] = frame.size;
        if self.targets.as_ref().is_none_or(|t| t.size != frame.size) {
            self.targets = Some(Targets::new(&self.device, frame.size)?);
        }
        let t = self.targets.as_mut()?;
        let marks = Stream::upload(&mut self.marks, &self.device, ctx, &frame.marks)?;
        let bins = Stream::upload(&mut self.bins, &self.device, ctx, &frame.bins)?;
        let drops = Stream::upload(&mut self.drops, &self.device, ctx, &frame.drops)?;
        if !frame.mask.is_empty() {
            update_tex2d_r8(ctx, &t.wipe, mask_size(t.size)[0], &frame.mask);
        }
        update_buffer(ctx, &self.weather, bytemuck::bytes_of(&frame.weather));
        unsafe {
            ctx.CSSetShader(&self.film_cs, None);
            ctx.CSSetShaderResources(0, Some(&[Some(marks), Some(bins)]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some([Some(t.film.uav.clone())].as_ptr()), None);
            ctx.Dispatch(w.div_ceil(TILE), h.div_ceil(TILE), 1);
            unbind_cs(ctx);
            ctx.CSSetShader(&self.glass_cs, None);
            ctx.CSSetShaderResources(
                0,
                Some(&[
                    Some(drops),
                    None,
                    None,
                    Some(t.wipe_srv.clone()),
                    Some(t.film.srv.clone()),
                ]),
            );
            ctx.CSSetUnorderedAccessViews(0, 1, Some([Some(t.scene.uav.clone())].as_ptr()), None);
            ctx.CSSetConstantBuffers(0, Some(&[Some(self.weather.clone())]));
            ctx.CSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.Dispatch(w.div_ceil(8), h.div_ceil(8), 1);
            unbind_cs(ctx);
            if let Some(stamp) = frame.blur_stamp
                && t.pending.is_none()
            {
                t.glass.dispatch(ctx, &self.down, &self.up);
                ctx.CopyResource(&t.glass.target.staging, &t.glass.target.tex);
                t.pending = Some(stamp);
            }
            ctx.CSSetConstantBuffers(0, Some(&[None]));
            ctx.CSSetSamplers(0, Some(&[None]));
            ctx.CSSetShader(None, None);
        }
        Some(())
    }

    pub fn glass_pending(&self) -> bool {
        self.targets.as_ref().is_some_and(|t| t.pending.is_some())
    }

    pub fn poll_glass(&mut self, ctx: &ID3D11DeviceContext) -> Option<Arc<BlurredBackdrop>> {
        self.targets.as_mut()?.poll(ctx)
    }

    /// The album card and the full window can both sample a single rendered frame.
    pub fn present(&self, ctx: &ID3D11DeviceContext, camera: [[f32; 4]; 3]) {
        let Some(t) = self.targets.as_ref() else {
            return;
        };
        update_buffer(ctx, &self.camera, bytemuck::bytes_of(&camera));
        let cb = [Some(self.camera.clone())];
        unsafe {
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.VSSetConstantBuffers(2, Some(&cb));
            ctx.PSSetConstantBuffers(2, Some(&cb));
            ctx.PSSetShaderResources(5, Some(&[Some(t.scene.srv.clone())]));
            ctx.PSSetSamplers(1, Some(&[Some(self.sampler.clone())]));
            ctx.Draw(4, 0);
            ctx.PSSetSamplers(1, Some(&[None]));
            ctx.PSSetShaderResources(5, Some(&[None]));
            ctx.VSSetConstantBuffers(2, Some(&[None]));
            ctx.PSSetConstantBuffers(2, Some(&[None]));
        }
    }
}

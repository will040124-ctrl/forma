//! Side-window rain drawn on the GPUI device. The worker owns the physical
//! simulation. Only contact geometry and a bounded R8 ink mask cross threads.
use super::*;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, ID3D11PixelShader, ID3D11VertexShader};

/// Query GPUI's actual adapter. On hybrid systems the default adapter and
/// the device presenting this particular window need not be the same.
pub fn prefer_economy(device:&ID3D11Device)->bool {
    use windows::core::Interface;
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    // SAFETY: COM methods on the live device, no borrowed pointers escape.
    unsafe {
        device.cast::<IDXGIDevice>().ok()
            .and_then(|d| d.GetAdapter().ok())
            .and_then(|adapter|adapter.GetDesc().ok())
            .is_some_and(|desc|desc.DedicatedVideoMemory < 768*1024*1024)
    }
}

const TILE: u32 = 16;
type Contact = [f32; 8];

#[derive(Default)]
pub struct Simulation {
    pane: Option<([u32; 2], rain::Pane)>,
}

pub struct Frame {
    size: [u32; 2],
    simulation: [u32; 2],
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
        self.prepare_scene(size,settings,wipe,blur_stamp,forma_scene::Frame::default(),forma_scene::Quality::Balanced)
    }

    pub fn prepare_scene(
        &mut self, size:[u32;2],settings:NebbiaSettings,wipe:Option<NebbiaWipe<'_>>,
        blur_stamp:Option<u64>,score:forma_scene::Frame,quality:forma_scene::Quality
    ) -> Option<Frame> {
        let [w,h] = size;
        let budget=quality.budget(size,false);
        if settings.mode != NebbiaMode::RainyNight || budget.output!=size || !settings.seconds.is_finite() {
            return None;
        }
        let simulation=budget.simulation;
        if self.pane.as_ref().is_none_or(|(s, _)| *s != simulation) {
            self.pane = Some((simulation, rain::Pane::new(simulation[0],simulation[1])));
        }
        let marks = self.pane.as_mut()?.1.contacts(settings.seconds);
        let bins = tile_indices(&marks, simulation);
        let (mask, drops) = match wipe {
            Some(ink) => {
                if [ink.width, ink.height] != NebbiaWipe::dimensions(size)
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
            simulation,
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
                score: score.with_budget(budget),
            },
            drops,
            blur_stamp,
        })
    }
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
    fn high_dpi_output_keeps_contact_simulation_bounded() {
        let mut rain = Simulation::default();
        let mut settings = NebbiaSettings::default();
        settings.seconds = 17.;
        let high = rain.prepare([3840,2160], settings, None, None)
            .expect("native output must accept a 4K pane");
        assert_eq!(high.size,[3840,2160]);
        assert_eq!(high.simulation,[1920,1080]);
        let low=Simulation::default().prepare_scene([3840,2160], settings, None, None,forma_scene::Frame::default(),forma_scene::Quality::Eco).unwrap();
        assert_eq!(low.simulation,[960,540]);
        assert_eq!(low.size,high.size);
        let contacts = high.marks.clone();
        let again = rain.prepare([3840,2160], settings, None, None).unwrap();
        assert_eq!(again.marks,contacts);
        assert!(rain.prepare([8192,8192],settings,None,None).is_none());
    }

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
    fn dense_contacts_and_transition_are_repeatable_on_the_device() {
        let Some(gpu)=GpuContext::shared() else {return};
        let mut stage=Stage::new(&gpu.device).unwrap();
        let mut simulation=Simulation::default();
        let ctx=gpu.ctx.lock().unwrap();
        let _=prefer_economy(&gpu.device);
        let size=[320,192];
        let target=D3D11Target::new(&gpu.device,size[0],size[1]).unwrap();
        let mut drops=vec![Drop{shape:[0.49,0.49,0.021,1.],trail:[0.;4]}; 210];
        drops.last_mut().unwrap().shape=[0.5,0.5,0.052,1.];
        let data=vec![0;320*192];
        let capture=|stage:&mut Stage,sim:&mut Simulation,f:forma_scene::Frame,count:usize|{
            let wipe=NebbiaWipe{width:320,height:192,mask:&data,extra_drops:&drops[..count],spotlight:[0.;4]};
            let frame=sim.prepare_scene(size,NebbiaSettings::default(),Some(wipe),None,f,forma_scene::Quality::Balanced).unwrap();
            stage.render(&ctx,&frame).unwrap();
            let resource=unsafe{stage.targets.as_ref().unwrap().scene.srv.GetResource().unwrap()};
            unsafe{ctx.CopyResource(&target.tex,&resource)};
            target.readback(&ctx).unwrap()
        };
        let original=forma_scene::Frame::default();
        let first=capture(&mut stage,&mut simulation,original,210);
        let fewer=capture(&mut stage,&mut simulation,original,209);
        assert!(first!=fewer,"the final contact beyond slot 64 must be visible");
        let mut transition=original;
        transition.to.grade=[1.36,0.34,0.12,1.1];
        transition.mix[0]=0.5;
        transition.mix[1]=1.;
        let changed=capture(&mut stage,&mut simulation,transition,210);
        assert!(first.iter().zip(&changed).filter(|(a,b)|a.abs_diff(**b)>8).count()>1000);
        assert!(first==capture(&mut stage,&mut simulation,original,210),"paused data changed after a transition");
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
    simulation: [u32; 2],
    film: Surface,
    scene: Surface,
    wipe: ID3D11Texture2D,
    wipe_srv: ID3D11ShaderResourceView,
    glass: Pyramid,
    pending: Option<u64>,
}

impl Targets {
    fn new(device: &ID3D11Device, size: [u32; 2], simulation: [u32;2]) -> Option<Self> {
        let [w, h] = size;
        let [mw, mh] = NebbiaWipe::dimensions(size);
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
        let [bw,bh] = forma_scene::fit([w,h],480,480*480);
        Some(Self {
            size,
            simulation,
            film: Surface::new(device, simulation)?,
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
        if self.targets.as_ref().is_none_or(|t| t.size != frame.size || t.simulation != frame.simulation) {
            self.targets = Some(Targets::new(&self.device, frame.size,frame.simulation)?);
        }
        let t = self.targets.as_mut()?;
        let marks = Stream::upload(&mut self.marks, &self.device, ctx, &frame.marks)?;
        let bins = Stream::upload(&mut self.bins, &self.device, ctx, &frame.bins)?;
        let drops = Stream::upload(&mut self.drops, &self.device, ctx, &frame.drops)?;
        if !frame.mask.is_empty() {
            update_tex2d_r8(ctx, &t.wipe, NebbiaWipe::dimensions(t.size)[0], &frame.mask);
        }
        update_buffer(ctx, &self.weather, bytemuck::bytes_of(&frame.weather));
        unsafe {
            ctx.CSSetShader(&self.film_cs, None);
            ctx.CSSetShaderResources(0, Some(&[Some(marks), Some(bins)]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some([Some(t.film.uav.clone())].as_ptr()), None);
            let [sw,sh]=frame.simulation;
            ctx.Dispatch(sw.div_ceil(TILE), sh.div_ceil(TILE), 1);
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

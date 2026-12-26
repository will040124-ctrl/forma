//! One renderer per GPUI window. The root state is keyed by its private Rust
//! type, so cards share one upload and closing the window releases the device.
use super::{GlassBackdropFrame, Incidence, PorcelainKeys};
use forma_gpu::surface::{
    Backdrop, Device, DeviceContext, FIELD_SIZE, PorcelainParams, SurfaceParams, SurfacePass,
};
use forma_material::{Porcelain, SurfaceMaterialConfig};
use gpui::{
    Bounds, DirectXSurface, GlobalElementId, PaintSurface, Pixels, RenderImage, ScaledPixels,
    Window,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock},
};

#[derive(Default)]
struct Renderer {
    pass: Option<SurfacePass<RenderImage>>,
    fallback: bool,
    invalidate: Option<Box<dyn FnOnce()>>,
}

impl Renderer {
    fn fail(&mut self) {
        self.pass = None;
        self.fallback = true;
        if let Some(invalidate) = self.invalidate.take() {
            invalidate();
        }
    }

    fn on_failure(&mut self, invalidate: impl FnOnce() + 'static) {
        if self.fallback {
            invalidate();
        } else {
            self.invalidate = Some(Box::new(invalidate));
        }
    }
}

enum Finish {
    Panel(SurfaceParams, Option<Arc<RenderImage>>),
    Control(PorcelainParams, Option<(PorcelainKeys, usize)>),
}

struct Plate {
    renderer: Rc<RefCell<Renderer>>,
    finish: Finish,
}

fn decode(light: bool) -> Option<Vec<u8>> {
    let image = image::load_from_memory_with_format(
        if light {
            include_bytes!("porcelain.png")
        } else {
            include_bytes!("graphite.png")
        },
        image::ImageFormat::Png,
    )
    .ok()?
    .into_rgba8();
    (image.dimensions() == (FIELD_SIZE[0], FIELD_SIZE[1])).then(|| image.into_raw())
}

// The first upload takes ownership of the decoded bytes. Keep the empty
// slot, so a second visit never starts another job for a resident texture.
fn staged_pixels(light: bool) -> &'static Mutex<Option<Vec<u8>>> {
    static FIELDS: [OnceLock<Mutex<Option<Vec<u8>>>>; 2] = [const { OnceLock::new() }; 2];
    FIELDS[usize::from(light)].get_or_init(|| Mutex::new(decode(light)))
}

fn calibration(light: bool) -> Option<Vec<u8>> {
    let ready = staged_pixels(light).lock().ok()?.take();
    // A replacement device or another window may need its own upload.
    ready.or_else(|| decode(light))
}

pub(super) fn prepare_porcelain(light: bool, cx: &gpui::App) {
    static REQUESTS: [std::sync::Once; 2] = [const { std::sync::Once::new() }; 2];
    REQUESTS[usize::from(light)].call_once(|| {
        if std::env::var_os("FORMA_CPU_MATERIAL").is_none() {
            cx.background_executor()
                .spawn(async move {
                    staged_pixels(light);
                })
                .detach();
        }
    });
}

impl std::fmt::Debug for Plate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FormaSurface")
    }
}

fn physical(bounds: Bounds<ScaledPixels>) -> [f32; 4] {
    [
        bounds.origin.x.0,
        bounds.origin.y.0,
        bounds.size.width.0,
        bounds.size.height.0,
    ]
}

impl DirectXSurface for Plate {
    fn draw(&self, device: &Device, ctx: &DeviceContext, target: [u32; 2], surface: &PaintSurface) {
        if surface.opacity <= 0.001
            || surface
                .bounds
                .intersect(&surface.content_mask.bounds)
                .is_empty()
        {
            return;
        }
        let mut renderer = self.renderer.borrow_mut();
        if renderer.fallback {
            return;
        }
        if renderer
            .pass
            .as_ref()
            .is_none_or(|pass| !pass.belongs_to(device))
        {
            renderer.pass = SurfacePass::new(device);
        }
        let Some(pass) = &mut renderer.pass else {
            renderer.fail();
            return;
        };
        let screen = [target[0] as f32, target[1] as f32, surface.opacity];
        let rect = physical(surface.bounds);
        let crop = physical(surface.content_mask.bounds);
        let (mut p, image) = match &self.finish {
            Finish::Panel(p, image) => (*p, image),
            Finish::Control(p, bank) => {
                let mut p = *p;
                if let Some((keys, i)) = bank {
                    p.set_neighbours(keys.neighbours(*i));
                }
                p.screen[..3].copy_from_slice(&screen);
                p.screen[2] *= p.screen[3];
                p.rect = rect;
                p.crop = crop;
                if !pass.draw_porcelain(ctx, p, calibration) {
                    renderer.fail();
                }
                return;
            }
        };
        p.screen[..3].copy_from_slice(&screen);
        p.rect = rect;
        p.crop = crop;
        let frame = image.as_ref().and_then(|image| {
            let size = image.size(0);
            Some(Backdrop {
                owner: image,
                size: [size.width.0 as u32, size.height.0 as u32],
                bgra: image.as_bytes(0)?,
            })
        });
        pass.draw(ctx, p, frame);
    }
}

fn renderer(window: &mut Window) -> Option<Rc<RefCell<Renderer>>> {
    let renderer = window.with_element_state(
        &GlobalElementId::default(),
        |old: Option<Rc<RefCell<Renderer>>>, window| {
            let renderer = old.unwrap_or_else(|| {
                if std::env::var_os("FORMA_CPU_MATERIAL").is_some() {
                    return Rc::new(RefCell::new(Renderer {
                        fallback: true,
                        ..Default::default()
                    }));
                }
                let new = Rc::new(RefCell::new(Renderer::default()));
                let check = Rc::downgrade(&new);
                // The device is only available during scene presentation.
                // Acquire a weak window context once, then dispatch a refresh
                // on the UI thread if this or any later device fails.
                window.on_next_frame(move |window, cx| {
                    let Some(state) = check.upgrade() else { return };
                    let ui = window.to_async(cx);
                    state.borrow_mut().on_failure(move || {
                        ui.spawn(async move |cx| {
                            let _ = cx.update(|window, _| window.refresh());
                        })
                        .detach();
                    });
                });
                new
            });
            (renderer.clone(), renderer)
        },
    );
    if renderer.borrow().fallback {
        None
    } else {
        Some(renderer)
    }
}

pub(super) fn control(
    window: &mut Window,
    b: Bounds<Pixels>,
    light: bool,
    state: Porcelain,
    pointer: [f32; 2],
    bank: Option<(PorcelainKeys, usize)>,
) -> bool {
    let Some(renderer) = renderer(window) else {
        return false;
    };
    let p = PorcelainParams::new(state, light, pointer);
    let [left, top, right, bottom] = state.padding().map(|n| b.size.height * n);
    let bounds = b.extend(gpui::Edges {
        left,
        top,
        right,
        bottom,
    });
    if bounds.intersect(&window.content_mask().bounds).is_empty() {
        return true;
    }
    window.with_unsnapped_paint(|window| {
        window.paint_directx_surface(
            bounds,
            Rc::new(Plate {
                renderer,
                finish: Finish::Control(p, bank),
            }),
        );
    });
    true
}

pub(super) fn available(window: &mut Window) -> bool {
    renderer(window).is_some()
}

pub(super) fn inset(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    profile: forma_material::SurfaceInset,
) -> bool {
    let Some(renderer) = renderer(window) else {
        return false;
    };
    let params = SurfaceParams::inset(profile, window.scale_factor(), radius);
    window.paint_directx_surface(
        bounds,
        Rc::new(Plate {
            renderer,
            finish: Finish::Panel(params, None),
        }),
    );
    true
}

pub(super) fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    stage: Bounds<Pixels>,
    radius: f32,
    config: SurfaceMaterialConfig,
    light: bool,
    incidence: Incidence,
    frame: Option<&GlassBackdropFrame>,
) -> bool {
    let Some(renderer) = renderer(window) else {
        return false;
    };
    let dpi = window.scale_factor();
    let (x, y) = incidence.angle.to_radians().sin_cos();
    let params = SurfaceParams::new(
        config,
        light,
        dpi,
        radius,
        physical(stage.scale(dpi)),
        [x, -y, incidence.proximity],
    );
    let image = frame.map(|frame| frame.image.clone());
    window.paint_directx_surface(
        bounds,
        Rc::new(Plate {
            renderer,
            finish: Finish::Panel(params, image),
        }),
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn ceramic_fields_cover_both_finishes() {
        for light in [true, false] {
            let start = std::time::Instant::now();
            let pixels = decode(light).expect("complete ceramic field");
            eprintln!("light={light} decode {:?}", start.elapsed());
            assert_eq!(pixels.len(), (FIELD_SIZE[0] * FIELD_SIZE[1] * 4) as usize);
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] > 240));
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] == 0));
        }
    }

    #[test]
    fn ceramic_fields_transfer_the_prepared_pixels_to_the_first_upload() {
        let slot = staged_pixels(true);
        let address = slot.lock().unwrap().as_ref().unwrap().as_ptr();
        let uploaded = calibration(true).unwrap();
        assert_eq!(uploaded.as_ptr(), address, "do not decode a second copy");
        assert!(slot.lock().unwrap().is_none());
        // A new D3D device can still create its own immutable resource.
        assert_eq!(calibration(true).unwrap(), uploaded);
    }

    #[test]
    fn immediate_failure_repaints_after_the_window_callback_is_installed() {
        let count = Rc::new(Cell::new(0));
        let fire = count.clone();
        let mut renderer = Renderer::default();
        renderer.fail();
        renderer.on_failure(move || fire.set(fire.get() + 1));
        assert!(renderer.fallback);
        assert_eq!(count.get(), 1);
    }

    #[test]
    fn a_deferred_or_replacement_device_failure_wakes_the_window_only_once() {
        let count = Rc::new(Cell::new(0));
        let fire = count.clone();
        let mut renderer = Renderer::default();
        renderer.on_failure(move || fire.set(fire.get() + 1));
        assert_eq!(
            count.get(),
            0,
            "transparent or successful plates must leave the window idle"
        );
        renderer.fail();
        renderer.fail();
        assert!(renderer.fallback);
        assert_eq!(count.get(), 1);
    }
}

//! The material atlas belongs only to Roma. The other two shaders have no
//! image inputs. A retained surface ties lifetime to GPUI's last two scenes.
use super::super::{LyricDisplay, LyricStyle};
use super::{Pigments, Take};
use forma_gpu::{
    oil_stage::Pigment,
    reels::{Film, Projection, Projector},
};
use gpui::{Bounds, DirectXSurface, PaintSurface, Pixels, ScaledPixels, Window};
use std::{
    cell::RefCell,
    fmt,
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

const ATLAS: &[u8] = include_bytes!("../../../../resources/reels/travertine.png");
fn decode() -> Receiver<Pigment> {
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = std::thread::Builder::new()
        .name("forma-marble".into())
        .spawn(move || {
            if let Ok(pixels) = image::load_from_memory_with_format(ATLAS, image::ImageFormat::Png)
            {
                let size = [pixels.width(), pixels.height()];
                let _ = tx.send(Pigment {
                    size,
                    rgba: pixels.into_rgba8().into_raw(),
                });
            }
        });
    rx
}
thread_local! {
    static OPENING:RefCell<Option<Receiver<Pigment>>>=const {RefCell::new(None)};
    static PROJECTORS:[RefCell<Weak<RefCell<Loader>>>;3]=std::array::from_fn(|_|RefCell::default());
    #[cfg(test)]
    pub(in crate::lyrics_page::studio) static DRAWS:std::cell::Cell<u64>=const{std::cell::Cell::new(0)};
}

pub(crate) fn warm_roma_preview() {
    OPENING.with_borrow_mut(|r| *r = Some(decode()));
}

// Device resources may be created concurrently. Only the render thread
// touches the immediate context (upload, draw and state changes).
type Prepared = Option<(Projector, Option<Pigment>)>;

fn prepare_film(d: &ID3D11Device, film: Film, data: Option<Receiver<Pigment>>) -> Prepared {
    let projector = Projector::new(d, film)?;
    let atlas = match data {
        Some(rx) => Some(rx.recv().ok()?),
        None => None,
    };
    Some((projector, atlas))
}

fn film_for(style: LyricStyle) -> Option<Film> {
    match style {
        LyricStyle::Roma => Some(Film::Portico),
        LyricStyle::Album => Some(Film::Sleeve),
        LyricStyle::Mad => Some(Film::Mad),
        _ => None,
    }
}

pub(crate) fn reel_prepared(style: LyricStyle) -> bool {
    let Some(film) = film_for(style) else {
        return true;
    };
    PROJECTORS.with(|all| {
        all[film as usize]
            .borrow()
            .upgrade()
            .is_some_and(|loader| matches!(*loader.borrow(), Loader::Ready(..) | Loader::Failed))
    })
}

enum Loader {
    Waiting(Option<Receiver<Pigment>>),
    Preparing(Receiver<Prepared>),
    Ready(Box<Projector>, Instant),
    Failed,
}
impl Loader {
    fn new(film: Film) -> Self {
        Self::Waiting((film == Film::Portico).then(|| OPENING.take().unwrap_or_else(decode)))
    }
    fn prepare(
        &mut self,
        film: Film,
        d: &ID3D11Device,
        c: &ID3D11DeviceContext,
    ) -> Option<&Projector> {
        if matches!(self,Self::Ready(p,_) if !p.belongs_to(d)) {
            *self = Self::new(film);
        }
        if let Self::Waiting(raw) = self {
            let data = raw.take();
            let device = d.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            // GPUI's DirectX device is created without SINGLETHREADED.
            // Keep a synchronous path for alternate hosts and pixel tests.
            let offline = cfg!(test) && std::env::var_os("FORMA_REEL_SAMPLE").is_none();
            let single = unsafe { device.GetCreationFlags() }
                & windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_SINGLETHREADED.0
                != 0;
            if offline || single {
                let _ = tx.send(prepare_film(&device, film, data));
            } else {
                let _ = std::thread::Builder::new()
                    .name("forma-lyric-shader".into())
                    .spawn(move || {
                        let _ = tx.send(prepare_film(&device, film, data));
                    });
            }
            *self = Self::Preparing(rx);
        }
        if let Self::Preparing(rx) = self {
            let pipeline = match rx.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Ok(Some((p, _))) if !p.belongs_to(d) => {
                    *self = Self::new(film);
                    return None;
                }
                Ok(Some((mut p, atlas))) => {
                    if atlas
                        .as_ref()
                        .is_some_and(|pixels| p.set_stone(c, pixels).is_none())
                    {
                        None
                    } else {
                        Some(p)
                    }
                }
                _ => None,
            };
            *self = match pipeline {
                Some(p) => Self::Ready(Box::new(p), Instant::now()),
                None => Self::Failed,
            };
        }
        match self {
            Self::Ready(p, _) => Some(p),
            _ => None,
        }
    }
}

struct Pass {
    loader: Rc<RefCell<Loader>>,
    film: Film,
    projection: Projection,
    radius: f32,
    opacity: f32,
}
impl fmt::Debug for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.film.fmt(f)
    }
}
fn rect(r: Bounds<ScaledPixels>) -> [f32; 4] {
    [r.origin.x.0, r.origin.y.0, r.size.width.0, r.size.height.0]
}
impl DirectXSurface for Pass {
    fn draw(
        &self,
        d: &ID3D11Device,
        c: &ID3D11DeviceContext,
        target: [u32; 2],
        surface: &PaintSurface,
    ) {
        let mut view = self.projection;
        view.rect = rect(surface.bounds);
        view.crop = rect(surface.content_mask.bounds);
        view.screen = [
            target[0] as f32,
            target[1] as f32,
            self.opacity * surface.opacity,
            self.radius,
        ];
        if view.rect[2] < 1. || view.rect[3] < 1. {
            return;
        }
        let mut loader = self.loader.borrow_mut();
        if let Some(p) = loader.prepare(self.film, d, c) {
            if view.screen[2] <= 0.001 {
                return;
            }
            #[cfg(test)]
            super::super::monet::native::profile::begin(d, c);
            p.project(c, &view);
            #[cfg(test)]
            {
                DRAWS.set(DRAWS.get() + 1);
                super::super::monet::native::profile::end(c);
            }
        }
    }
}

pub(in crate::lyrics_page::studio) fn paint(
    window: &mut Window,
    area: Bounds<Pixels>,
    display: LyricDisplay,
    shot: Take,
    seed: u64,
    paints: Pigments,
) -> bool {
    let Some(film) = film_for(display.style) else {
        return false;
    };
    let loader = PROJECTORS.with(|all| {
        let mut ptr = all[film as usize].borrow_mut();
        ptr.upgrade().unwrap_or_else(|| {
            let rc = Rc::new(RefCell::new(Loader::new(film)));
            *ptr = Rc::downgrade(&rc);
            rc
        })
    });
    let fade = film == Film::Portico
        && !display.reduced
        && (!cfg!(test) || std::env::var_os("FORMA_REEL_SAMPLE").is_some());
    let (ok, opacity) = match &*loader.borrow() {
        Loader::Waiting(_) | Loader::Preparing(_) => {
            window.request_animation_frame();
            (true, if fade { 0. } else { 1. })
        }
        Loader::Ready(_, start) if fade => {
            let t = super::smooth(0., 0.16, start.elapsed().as_secs_f64());
            if t < 1. {
                window.request_animation_frame();
            }
            (true, t)
        }
        Loader::Ready(..) => (true, 1.),
        Loader::Failed => (false, 0.),
    };
    let mut ink = [paints.ink, paints.paper, paints.field, paints.spot].map(|rgb| {
        let [r, g, b] = [16, 8, 0].map(|shift| ((rgb >> shift) & 255) as f32 / 255.);
        [r, g, b, 1.]
    });
    ink[0][3] = shot.legibility;
    ink[1][3] = shot.caption;
    let body = if display.reduced {
        0.
    } else {
        display.audio_energy.0.clamp(0., 1.)
    };
    let projection = Projection {
        screen: [0.; 4],
        rect: [0.; 4],
        crop: [0.; 4],
        camera: [
            shot.time,
            shot.clock,
            ((seed >> 23) & 65535) as f32 / 65535.,
            shot.kind as f32,
        ],
        motion: [shot.hit, body, if shot.flip { 1. } else { 0. }, shot.phase],
        words: shot.words,
        ink,
    };
    let radius = display.corner_radius * window.scale_factor();
    window.paint_directx_surface(
        area,
        Rc::new(Pass {
            loader,
            film,
            projection,
            radius,
            opacity,
        }),
    );
    ok
}

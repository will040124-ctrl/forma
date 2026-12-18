//! The reels are drawn entirely on the GPU. A retained surface ties
//! the projector lifetime to GPUI's last two scenes.
use super::super::{LyricDisplay, LyricStyle};
use super::{Pigments, Take};
use forma_gpu::reels::{Film, Projection, Projector};
use gpui::{Bounds, DirectXSurface, PaintSurface, Pixels, ScaledPixels, Window};
use std::{
    cell::RefCell,
    fmt,
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

thread_local! {
    static PROJECTORS: [RefCell<Weak<RefCell<Loader>>>; Film::COUNT] =
        std::array::from_fn(|_| RefCell::default());
    #[cfg(test)]
    pub(in crate::lyrics_page::studio) static DRAWS:std::cell::Cell<u64>=const{std::cell::Cell::new(0)};
}

fn film_for(style: LyricStyle) -> Option<Film> {
    #[cfg(feature = "cinema-preview")]
    if style == LyricStyle::Journal {
        return Some(Film::Journal);
    }
    #[cfg(feature = "cinema-preview")]
    if super::super::paint::typespace::enabled(style) {
        return Some(Film::Orbit);
    }
    match style {
        LyricStyle::Roma => Some(Film::Portico),
        LyricStyle::Album => Some(Film::Sleeve),
        LyricStyle::Coast => Some(Film::Coast),
        LyricStyle::Mad => Some(Film::Mad),
        _ => None,
    }
}

pub(crate) fn reel_prepared(style: LyricStyle) -> bool {
    let Some(film) = film_for(style) else {
        return true;
    };
    PROJECTORS.with(|all| {
        let ready = |f: Film| all[f as usize].borrow().upgrade()
            .is_some_and(|loader| matches!(*loader.borrow(), Loader::Ready(..) | Loader::Failed));
        #[cfg(feature="mad-studies")]
        if film==Film::Mad && ready(Film::Study) {return true;}
        ready(film)
    })
}

enum Loader {
    Waiting,
    Preparing(Receiver<Option<Projector>>),
    Ready(Box<Projector>, Instant),
    Failed,
}
impl Loader {
    fn prepare(&mut self, film: Film, d: &ID3D11Device) -> Option<&Projector> {
        if matches!(self,Self::Ready(p,_) if !p.belongs_to(d)) {
            *self = Self::Waiting;
        }
        if let Self::Waiting = self {
            let device = d.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            // GPUI's DirectX device is created without SINGLETHREADED.
            // Keep a synchronous path for alternate hosts and pixel tests.
            let offline = cfg!(test) && std::env::var_os("FORMA_REEL_SAMPLE").is_none();
            let single = unsafe { device.GetCreationFlags() }
                & windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_SINGLETHREADED.0
                != 0;
            if offline || single {
                let _ = tx.send(Projector::new(&device, film));
            } else {
                let _ = std::thread::Builder::new()
                    .name("forma-lyric-shader".into())
                    .spawn(move || {
                        let _ = tx.send(Projector::new(&device, film));
                    });
            }
            *self = Self::Preparing(rx);
        }
        if let Self::Preparing(rx) = self {
            let pipeline = match rx.try_recv() {
                Err(TryRecvError::Empty) => return None,
                Ok(Some(p)) if !p.belongs_to(d) => {
                    *self = Self::Waiting;
                    return None;
                }
                Ok(p) => p,
                Err(TryRecvError::Disconnected) => None,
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
        if let Some(p) = loader.prepare(self.film, d) {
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
    #[cfg(feature="mad-studies")]
    let film = if film == Film::Mad && shot.study.is_some() {Film::Study} else {film};
    let loader = PROJECTORS.with(|all| {
        let mut ptr = all[film as usize].borrow_mut();
        ptr.upgrade().unwrap_or_else(|| {
            let rc = Rc::new(RefCell::new(Loader::Waiting));
            *ptr = Rc::downgrade(&rc);
            rc
        })
    });
    let fade = matches!(film, Film::Portico | Film::Coast)
        && !display.reduced
        && (!cfg!(test) || std::env::var_os("FORMA_REEL_SAMPLE").is_some());
    let (ok, opacity) = match &*loader.borrow() {
        Loader::Waiting | Loader::Preparing(_) => {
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
    #[cfg(feature="mad-studies")]
    if film == Film::Study {
        // Signed incoming scene ID (negative means reversed), lens bias.
        ink[2][3]=shot.study_next;
        ink[3][3]=shot.study_bias;
    }
    if film == Film::Coast {
        // No sleeve colours in this scene, including the caption fade.
        ink[0] = [0.035, 0.086, 0.18, 1.];
        ink[2][3] = shot.carriage;
        if shot.scene.is_some() {
            ink[3][0] = if shot.sunlit() { 1. } else { 0. };
        }
    } else if film == Film::Portico && shot.long_form {
        // Portico has no spot ink. Use its red channel for line contrast.
        ink[3][0] = if shot.sunlit() { 1. } else { 0. };
        // Projected centre of the syllable in the travelling sunlight.
        ink[2][3] = shot.glint[0];
        ink[3][3] = shot.glint[1];
    }
    ink[0][3] = shot.legibility;
    ink[1][3] = shot.caption;
    let amplitude = display.visual.amplitude(display.reduced);
    let body = if display.reduced {
        0.
    } else if shot.mapped || (film == Film::Portico && shot.long_form) {
        // A live meter has history. The timeline alone is reproducible after seeking.
        shot.rhythm.energy
    } else {
        display.audio_energy.0.clamp(0., 1.)
    };
    let camera = shot.scene;
    let projection = Projection {
        cinema: camera.map_or([-1.; 4], |c| c.shots),
        lens: camera.map_or([0.; 4], |c| c.lens),
        screen: [0.; 4],
        rect: [0.; 4],
        crop: [0.; 4],
        camera: [
            match film {
                Film::Mad => display.mad_element as u8 as f32,
                #[cfg(feature="mad-studies")]
                Film::Study=>shot.study.unwrap_or_default() as f32,
                Film::Coast => shot.song_phase,
                Film::Portico if shot.long_form => shot.song_phase,
                _ => shot.time,
            },
            shot.clock,
            ((seed >> 23) & 65535) as f32 / 65535.,
            shot.kind as f32,
        ],
        motion: [shot.hit * amplitude, body * amplitude, if shot.flip { 1. } else { 0. }, shot.phase],
        words: shot.words,
        ink,
        syllable: shot.syllable,
        edit: [
            shot.shutter,
            if shot.long_form {
                shot.destination as f32
            } else {
                -1.
            },
            shot.rhythm.accent * amplitude,
            shot.rhythm.quiet,
        ],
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

//! Direct composition into the GPUI backbuffer. The current and immediately
//! preceding scenes share GPU state. Dropping the last surface releases it.
use super::Garden;
use forma_gpu::oil_stage::{OilStage, PLATES, Pigment, Uniforms, Vertex};
use gpui::{Bounds, DirectXSurface, PaintSurface, Pixels, ScaledPixels, Window};
use std::{
    cell::RefCell,
    fmt,
    rc::{Rc, Weak},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

mod landscape;
mod models;
#[cfg(test)]
pub(in crate::lyrics_page::studio) mod profile;

#[cfg(not(feature = "stream-monet"))]
const ORIGINALS: [&[u8]; PLATES] = [
    include_bytes!("../../../../resources/monet/meadow.png"),
    include_bytes!("../../../../resources/monet/wind.png"),
    include_bytes!("../../../../resources/monet/path.png"),
    include_bytes!("../../../../resources/monet/flower.png"),
    include_bytes!("../../../../resources/monet/parasol.png"),
    include_bytes!("../../../../resources/monet/woman.png"),
];

// Keep standalone builds self-contained. In the distribution, read the same
// originals through a small buffer instead of faulting 17 MiB of embedded
// PNGs into the executable's working set for the rest of the session.
#[cfg(feature = "stream-monet")]
fn original(index: usize) -> std::io::Result<impl std::io::BufRead + std::io::Seek> {
    const FILES: [&str; PLATES] = [
        "meadow.png",
        "wind.png",
        "path.png",
        "flower.png",
        "parasol.png",
        "woman.png",
    ];
    #[cfg(not(test))]
    let folder = std::env::current_exe()?.with_file_name("monet");
    #[cfg(test)]
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/monet");
    std::fs::File::open(folder.join(FILES[index])).map(std::io::BufReader::new)
}

#[cfg(not(feature = "stream-monet"))]
fn original(index: usize) -> std::io::Result<impl std::io::BufRead + std::io::Seek> {
    Ok(std::io::Cursor::new(ORIGINALS[index]))
}

fn decode(index: usize) -> Result<Pigment, String> {
    let source = original(index).map_err(|e| e.to_string())?;
    let mut reader = image::ImageReader::with_format(source, image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode().map_err(|e| e.to_string())?.into_rgba8();
    let size = [pixels.width(), pixels.height()];
    let mut rgba = pixels.into_raw();
    for p in rgba.chunks_exact_mut(4) {
        let a = u16::from(p[3]);
        if a != 255 {
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    Ok(Pigment { size, rgba })
}

// The offline exporter needs an exact first frame without a display loop.
// User-facing windows always load asynchronously, even when paused.
fn offline() -> bool {
    cfg!(test) && std::env::var_os("FORMA_MONET_SAMPLE").is_none()
}

type Layers = Receiver<Result<Pigment, String>>;

fn prepare() -> Option<Layers> {
    // Bound the upload backlog to one decoded layer, even on a paused window.
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("forma-monet".into())
        .spawn(move || {
            for index in 0..PLATES {
                if tx.send(decode(index)).is_err() {
                    break; // the user left the scene
                }
            }
        })
        .ok()?;
    Some(rx)
}

// Only an explicit audition guarantees that this is the opening scene.
// Decode while GPUI opens its first window. Ordinary launches pay no cost.
pub(crate) fn warm_monet_preview() {
    PREVIEW.with_borrow_mut(|slot| *slot = prepare());
}

enum State {
    Loading(Layers, Option<Box<OilStage>>),
    Ready(Box<OilStage>, Instant),
    Unavailable,
}

impl State {
    fn load() -> Self {
        match PREVIEW.take().or_else(prepare) {
            Some(rx) => Self::Loading(rx, None),
            None => Self::Unavailable,
        }
    }

    fn begin(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
    ) -> Option<&mut OilStage> {
        if matches!(self, Self::Ready(stage, _) | Self::Loading(_, Some(stage)) if !stage.belongs_to(device))
        {
            *self = Self::load();
        }
        while let Self::Loading(rx, pipeline) = self {
            let layer = if offline() {
                rx.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                rx.try_recv()
            };
            let pixels = match layer {
                Err(TryRecvError::Empty) => return None,
                Ok(Ok(pixels)) => pixels,
                Ok(Err(e)) => {
                    eprintln!("Monet image decode failed: {e}");
                    *self = Self::Unavailable;
                    return None;
                }
                Err(TryRecvError::Disconnected) => {
                    *self = Self::Unavailable;
                    return None;
                }
            };
            if pipeline.is_none() {
                *pipeline = OilStage::new(device).map(Box::new);
            }
            match pipeline
                .as_mut()
                .and_then(|p| p.push_plate(context, &pixels))
            {
                Some(true) => *self = Self::Ready(pipeline.take().unwrap(), Instant::now()),
                Some(false) if offline() => continue,
                Some(false) => return None,
                None => {
                    eprintln!("Monet native pass unavailable, using the painted fallback");
                    *self = Self::Unavailable;
                    return None;
                }
            }
        }
        match self {
            Self::Ready(stage, _) => Some(stage),
            _ => None,
        }
    }
}

struct Studio {
    state: State,
    vertices: Vec<Vertex>,
}

thread_local! {
    static PREVIEW: RefCell<Option<Layers>> = const { RefCell::new(None) };
    static ACTIVE: RefCell<Weak<RefCell<Studio>>> = RefCell::default();
    #[cfg(test)]
    pub(in crate::lyrics_page::studio) static DRAWS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

struct Pass {
    reveal: f32,
    corner: f32,
    garden: Garden,
    studio: Rc<RefCell<Studio>>,
}

impl fmt::Debug for Pass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Monet").field(&self.garden).finish()
    }
}

pub(in crate::lyrics_page::studio) fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    garden: Garden,
    reduced: bool,
) -> bool {
    let studio = ACTIVE.with_borrow_mut(|weak| {
        weak.upgrade().unwrap_or_else(|| {
            let resource = Rc::new(RefCell::new(Studio {
                state: State::load(),
                vertices: Vec::with_capacity(32768),
            }));
            *weak = Rc::downgrade(&resource);
            resource
        })
    });
    // Keep the failure state in the retained scene too. Otherwise the weak
    // cache would expire and restart texture loading on every fallback frame.
    let animate = !reduced && !offline();
    let (usable, reveal) = match &studio.borrow().state {
        State::Loading(..) => {
            window.request_animation_frame();
            (true, if animate { 0. } else { 1. })
        }
        State::Unavailable => (false, 0.),
        State::Ready(_, at) if animate => {
            let fade = super::smooth(0., 0.21, at.elapsed().as_secs_f32());
            if fade < 1. {
                window.request_animation_frame();
            }
            (true, fade)
        }
        State::Ready(..) => (true, 1.),
    };
    let corner = radius * window.scale_factor();
    window.paint_directx_surface(
        bounds,
        Rc::new(Pass {
            reveal,
            corner,
            garden,
            studio,
        }),
    );
    usable
}

fn rect(b: Bounds<ScaledPixels>) -> [f32; 4] {
    [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
}

impl DirectXSurface for Pass {
    fn draw(
        &self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        viewport: [u32; 2],
        surface: &PaintSurface,
    ) {
        let rect_px = rect(surface.bounds);
        if rect_px[2] < 1. || rect_px[3] < 1. || surface.opacity < 0.001 {
            return;
        }
        let Studio { state, vertices } = &mut *self.studio.borrow_mut();
        let Some(pipeline) = state.begin(device, context) else {
            return;
        };
        if self.reveal <= 0. {
            return;
        }
        vertices.clear();
        let atmosphere = landscape::compose(vertices, self.garden, [rect_px[2], rect_px[3]]);
        let camera = Uniforms {
            target: [
                viewport[0] as f32,
                viewport[1] as f32,
                surface.opacity * self.reveal,
                self.corner,
            ],
            rect: rect_px,
            clip: rect(surface.content_mask.bounds),
            atmosphere,
        };
        #[cfg(test)]
        profile::begin(device, context);
        if pipeline.draw(context, &camera, vertices).is_none() {
            *state = State::Unavailable;
        } else {
            #[cfg(test)]
            DRAWS.set(DRAWS.get() + 1);
        }
        #[cfg(test)]
        profile::end(context);
    }
}

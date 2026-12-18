//! Track-specific lighting and GPU/baked backdrop engine for the lyric stage.

pub(crate) mod atmosphere;
#[cfg(windows)]
mod night;
pub(crate) mod pigment;
#[cfg(test)]
pub(crate) use atmosphere::type_paper;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use forma_gpu::{
    CinemaBokehUniforms, FlutedGlassUniforms, GpuBackdrop, LatentUniforms, LiquidChromeUniforms,
    NebbiaCover, NebbiaMode, NebbiaSettings, NebbiaWipe,
};
use forma_ui::{
    CONTINUOUS_RECT_SMOOTHNESS, GlassBackdropFeed, GlassBackdropFrame, MotionPreset, MotionValue,
    paint_squircle_image, projected_gradient_stops, squircle_fill_path,
};
use gpui::{
    AnyElement, Hsla, IntoElement, Pixels, RenderImage, Rgba, Window, canvas, div,
    fill, linear_color_stop, linear_gradient, prelude::*, rgb,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StageBackdropMode {
    #[default]
    Latent,
    LatentDither,
    CinemaBokeh,
    LiquidChrome,
    NebbiaCover,
    NebbiaNight,
    FlutedGlass,
    Gradient,
    Newsprint,
    Midnight,
    Duotone,
    Aqua,
    Resonance,
    Travertine,
    Garden,
    Spectrum,
    Coast,
}

impl StageBackdropMode {
    pub const ALL: [Self; 17] = [
        Self::Latent,
        Self::LatentDither,
        Self::CinemaBokeh,
        Self::LiquidChrome,
        Self::NebbiaCover,
        Self::NebbiaNight,
        Self::FlutedGlass,
        Self::Gradient,
        Self::Newsprint,
        Self::Midnight,
        Self::Duotone,
        Self::Aqua,
        Self::Resonance,
        Self::Travertine,
        Self::Garden,
        Self::Spectrum,
        Self::Coast,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Latent => "latent",
            Self::LatentDither => "latent-dither",
            Self::CinemaBokeh => "cinema-bokeh",
            Self::LiquidChrome => "liquid-chrome",
            Self::NebbiaCover => "nebbia-cover",
            Self::NebbiaNight => "nebbia-night",
            Self::FlutedGlass => "fluted-glass",
            Self::Gradient => "gradient",
            Self::Newsprint => "newsprint",
            Self::Midnight => "midnight",
            Self::Duotone => "duotone",
            Self::Aqua => "aqua",
            Self::Resonance => "resonance",
            Self::Travertine => "travertine",
            Self::Garden => "garden",
            Self::Spectrum => "spectrum",
            Self::Coast => "coast",
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::Latent => "隐现流体",
            Self::LatentDither => "隐现抖动",
            Self::CinemaBokeh => "透视光廊",
            Self::LiquidChrome => "液态铬光",
            Self::NebbiaCover => "雾笺·封面",
            Self::NebbiaNight => "雾笺·雨夜",
            Self::FlutedGlass => "长虹玻璃",
            Self::Gradient => "经典渐变",
            Self::Newsprint => "暖白印纸",
            Self::Midnight => "深色墨底",
            Self::Duotone => "双色印刷",
            Self::Aqua => "月下潮汐",
            Self::Resonance => "松墨弦场",
            Self::Travertine => "洞石拱廊",
            Self::Garden => "印象花园",
            Self::Spectrum => "唱片色谱",
            Self::Coast => "海岸线",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|mode| mode.id() == id)
            .unwrap_or_default()
    }

    pub fn is_kinetic(self) -> bool {
        matches!(self, Self::Newsprint | Self::Midnight | Self::Duotone | Self::Aqua | Self::Resonance
            | Self::Travertine | Self::Garden | Self::Spectrum | Self::Coast)
    }

    pub fn lyric_palette(self, default: forma_ui::ControlPalette) -> forma_ui::ControlPalette {
        match self {
            Self::Newsprint | Self::Travertine | Self::Garden => forma_ui::ControlPalette::LIGHT,
            Self::Spectrum | Self::Coast | Self::Aqua | Self::NebbiaNight | Self::NebbiaCover | Self::Midnight | Self::Duotone | Self::Resonance => {
                forma_ui::ControlPalette::DARK
            }
            _ => default,
        }
    }

    fn uses_dark_paper(self, light_theme: bool) -> bool {
        use forma_ui::ControlPalette;
        self.lyric_palette(if light_theme { ControlPalette::LIGHT } else { ControlPalette::DARK })
            .is_dark()
    }

    pub fn is_static(self) -> bool {
        self.is_kinetic() || matches!(
            self.for_renderer(cfg!(windows)),
            Self::FlutedGlass | Self::Gradient
        )
    }

    fn for_renderer(self, cinematic_shaders: bool) -> Self {
        match self {
            Self::CinemaBokeh | Self::LiquidChrome if !cinematic_shaders => Self::Gradient,
            _ => self,
        }
    }
}

/// Five-band audio envelope + transient onset for stage & lyric motion.
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioEnvelope {
    pub bass: f32,
    pub mid: f32,
    pub vocal: f32,
    pub treble: f32,
    pub power: f32,
    pub onset: f32,
}

impl AudioEnvelope {
    /// Extracts multi-band RMS energies from mono PCM samples and smoothly
    /// tracks them; when paused, synthesizes a gentle 2-second sine breath.
    pub fn step(
        &mut self,
        samples: &[f32],
        playing: bool,
        reduced: bool,
        flow_t: f32,
        dt: f32,
    ) -> bool {
        let mut target_bass = 0.0f32;
        let mut target_mid = 0.0f32;
        let mut target_vocal = 0.0f32;
        let mut target_treble = 0.0f32;
        let mut target_power = 0.0f32;
        let mut raw_onset = 0.0f32;

        if playing && !reduced && !samples.is_empty() {
            let take = samples.len().min(320);
            let slice = &samples[samples.len() - take..];
            // Cascaded 1-pole crossovers separating sub/bass, mid, vocal presence, and air.
            let mut lp_bass = 0.0f32;
            let mut lp_mid = 0.0f32;
            let mut lp_vocal = 0.0f32;
            let (mut bass_sq, mut mid_sq, mut vocal_sq, mut treble_sq) =
                (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for &x in slice {
                lp_bass += 0.05 * (x - lp_bass);
                lp_mid += 0.22 * (x - lp_mid);
                lp_vocal += 0.52 * (x - lp_vocal);
                let mid_band = lp_mid - lp_bass;
                let vocal_band = lp_vocal - lp_mid;
                let treble_band = x - lp_vocal;
                bass_sq += lp_bass * lp_bass;
                mid_sq += mid_band * mid_band;
                vocal_sq += vocal_band * vocal_band;
                treble_sq += treble_band * treble_band;
            }
            let n = take as f32;
            target_bass = ((bass_sq / n).sqrt() * 4.2).powf(1.25).clamp(0.0, 1.0);
            target_mid = ((mid_sq / n).sqrt() * 4.8).powf(1.25).clamp(0.0, 1.0);
            target_vocal = ((vocal_sq / n).sqrt() * 5.2).powf(1.15).clamp(0.0, 1.0);
            target_treble = ((treble_sq / n).sqrt() * 6.0).powf(1.25).clamp(0.0, 1.0);
            let broadband = (target_bass * 0.28
                + target_mid * 0.24
                + target_vocal * 0.34
                + target_treble * 0.14)
                .clamp(0.0, 1.0);
            target_power = (target_bass * 0.62 + target_mid * 0.38).clamp(0.0, 1.0);
            let prev =
                (self.bass * 0.28 + self.mid * 0.24 + self.vocal * 0.34 + self.treble * 0.14)
                    .clamp(0.0, 1.0);
            raw_onset = ((broadband - prev) * 6.5).clamp(0.0, 1.0);
        } else if !playing && !reduced {
            // Subtle 2s sinusoidal breath while idle/paused so Latent stays organic.
            let breath = ((std::f32::consts::PI * flow_t).sin() * 0.5 + 0.5) * 0.07;
            target_power = breath;
        }

        let rate = (dt * 12.0).clamp(0.0, 1.0);
        self.bass += (target_bass - self.bass) * rate;
        self.mid += (target_mid - self.mid) * rate;
        self.vocal += (target_vocal - self.vocal) * rate;
        self.treble += (target_treble - self.treble) * rate;
        self.power += (target_power - self.power) * rate;
        let onset_decay = (-dt * 8.5).exp();
        self.onset = (self.onset * onset_decay).max(raw_onset);

        self.bass > 0.004 || self.vocal > 0.004 || self.power > 0.004 || self.onset > 0.004
    }
}

enum BackdropJobKind {
    Typography(StageBackdropMode, u32, [u32;6], u64),
    Gradient {
        composition: Composition,
        art_colors: [u32; 3],
        light: bool,
    },
    Latent {
        uniforms: LatentUniforms,
    },
    CinemaBokeh {
        uniforms: CinemaBokehUniforms,
    },
    LiquidChrome {
        uniforms: LiquidChromeUniforms,
    },
    Nebbia {
        #[cfg(windows)]
        native: bool,
        settings: NebbiaSettings,
        cover: Option<(u32, u32, Arc<[u8]>, u64)>,
        wipe: Option<(Arc<crate::lyrics_page::LoadedLyrics>, f64, f32)>,
    },
    FlutedGlass {
        cover: Option<(u32, u32, Vec<u8>)>,
        uniforms: Option<FlutedGlassUniforms>,
        fallback: (Composition, [u32; 3], bool),
    },

}

struct BackdropJob {
    generation: u64,
    width: u32,
    height: u32,
    want_blur: bool,
    kind: BackdropJobKind,
}

/// An available stroke table alone does not mean the GPU is already
/// displaying the matching lyrics. Keep the text fallback through warm-up,
/// asynchronous song changes and seeks. Never retain an entire past song.
struct InkFrame {
    lyrics: std::sync::Weak<crate::lyrics_page::LoadedLyrics>,
    time: f64,
    epoch: u64,
}

impl InkFrame {
    fn matches(&self, lyrics: &Arc<crate::lyrics_page::LoadedLyrics>, time: f64) -> bool {
        self.lyrics.as_ptr() == Arc::as_ptr(lyrics)
            && self.epoch == crate::nebbia_ink::strokes_epoch()
            && (self.time - time).abs() <= 0.55
    }
}

enum BackdropPixels {
    Image(Arc<RenderImage>),
    #[cfg(windows)]
    Night(Box<forma_gpu::night::Frame>),
}

struct BackdropResult {
    generation: u64,
    ink: Option<InkFrame>,
    pixels: BackdropPixels,
    blur: Option<Arc<forma_gpu::BlurredBackdrop>>,
}

#[derive(Default)]
struct BackdropInbox {
    frame: Option<BackdropJob>,
    release_nebbia: bool,
    release_stage: bool,
}

impl BackdropInbox {
    fn has_work(&self) -> bool {
        self.frame.is_some() || self.release_nebbia || self.release_stage
    }

    fn release(&mut self, nebbia: bool, stage: bool) {
        self.frame = None;
        self.release_nebbia |= nebbia;
        self.release_stage |= stage;
    }
}

struct BackdropWorker {
    pending: Arc<(Mutex<BackdropInbox>, Condvar)>,
    ready: Arc<Mutex<Option<BackdropResult>>>,
    busy: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for BackdropWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let (lock, cvar) = &*self.pending;
        if let Ok(mut g) = lock.lock() {
            *g = BackdropInbox::default();
            cvar.notify_all();
        }
        let _ = self.handle.take();
    }
}

impl BackdropWorker {
    fn spawn() -> Self {
        let pending = Arc::new((Mutex::new(BackdropInbox::default()), Condvar::new()));
        let ready = Arc::new(Mutex::new(None::<BackdropResult>));
        let busy = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::new(AtomicBool::new(false));

        let p = pending.clone();
        let r = ready.clone();
        let b = busy.clone();
        let s = shutdown.clone();
        let handle = std::thread::Builder::new()
            .name("forma-gpu-worker".into())
            .spawn(move || {
                static BLUR_STAMP: AtomicU64 = AtomicU64::new(1);
                #[cfg(windows)]
                let mut rain = forma_gpu::night::Simulation::default();
                let mut nebbia_painter = crate::nebbia_ink::NebbiaPainter::default();
                let mut writing = false;
                let (lock, cvar) = &*p;
                loop {
                    let work = {
                        let Ok(mut guard) = lock.lock() else { break };
                        while !guard.has_work() && !s.load(Ordering::Relaxed) {
                            let Ok(next) = cvar.wait(guard) else { return };
                            guard = next;
                        }
                        if s.load(Ordering::Relaxed) {
                            break;
                        }
                        b.store(true, Ordering::Release);
                        std::mem::take(&mut *guard)
                    };
                    // A render in progress when the window hid can have
                    // published its result since the release was requested.
                    // There may be no more UI polls until the window returns.
                    if (work.release_nebbia || work.release_stage)
                        && let Ok(mut ready) = r.lock()
                    {
                        *ready = None;
                    }
                    if work.release_nebbia {
                        nebbia_painter.clear();
                        writing = false;
                        #[cfg(windows)]
                        { rain = Default::default(); }
                        if let Some(gpu) = GpuBackdrop::try_get() {
                            gpu.release_nebbia();
                        }
                    }
                    if work.release_stage && let Some(gpu) = GpuBackdrop::try_get() {
                        gpu.release_stage_target();
                    }
                    let Some(job) = work.frame else {
                        b.store(false, Ordering::Release);
                        continue;
                    };

                    let mut ink = None;
                    #[cfg(windows)]
                    let mut native_frame = None;
                    let rgba_opt = match job.kind {
                        BackdropJobKind::Typography(mode, tint, album, song) => {
                            Some(pigment::plate(mode, tint, album, song, job.width, job.height))
                        }
                        BackdropJobKind::Gradient {
                            composition,
                            art_colors,
                            light,
                        } => Some(bake_gradient(
                            composition,
                            art_colors,
                            light,
                            job.width,
                            job.height,
                        )),
                        BackdropJobKind::Latent { uniforms } => GpuBackdrop::shared()
                            .and_then(|gpu| gpu.render_latent(job.width, job.height, &uniforms)),
                        #[cfg(windows)]
                        BackdropJobKind::CinemaBokeh { uniforms } => GpuBackdrop::shared()
                            .and_then(|gpu| gpu.render_cinema_bokeh(job.width, job.height, &uniforms)),
                        #[cfg(windows)]
                        BackdropJobKind::LiquidChrome { uniforms } => GpuBackdrop::shared()
                            .and_then(|gpu| gpu.render_liquid_chrome(job.width, job.height, &uniforms)),
                        #[cfg(not(windows))]
                        BackdropJobKind::CinemaBokeh { .. } | BackdropJobKind::LiquidChrome { .. } => {
                            None
                        }
                        BackdropJobKind::Nebbia {
                            #[cfg(windows)]
                            native,
                            settings,
                            cover,
                            wipe,
                        } => {
                            let cov = cover.as_ref().map(|(w, h, bytes, stamp)| NebbiaCover {
                                width: *w,
                                height: *h,
                                rgba: bytes,
                                stamp: *stamp,
                            });
                            // Half-resolution wipe mask (4x fewer CPU pixels); shader 5-tap prefilter keeps edges silky.
                            let mask_w = (job.width / 2).max(160);
                            let mask_h = (job.height / 2).max(90);
                            // The same night scene may remain on the home page
                            // after leaving lyrics. Drop its layout and R8 mask.
                            if writing && wipe.is_none() {
                                nebbia_painter.clear();
                            }
                            writing = wipe.is_some();
                            let wipe_ref = wipe.as_ref().map(|(lyrics, t, rec)| {
                                ink = Some(InkFrame {
                                    lyrics: Arc::downgrade(lyrics),
                                    time: *t,
                                    epoch: crate::nebbia_ink::strokes_epoch(),
                                });
                                let (mask, extra_drops, spotlight) =
                                    nebbia_painter.render_frame(lyrics, *t, *rec, mask_w, mask_h);
                                NebbiaWipe {
                                    width: mask_w,
                                    height: mask_h,
                                    mask,
                                    extra_drops,
                                    spotlight,
                                }
                            });
                            #[cfg(windows)]
                            if native {
                                native_frame = rain.prepare(
                                    [job.width, job.height],
                                    settings,
                                    wipe_ref,
                                    job.want_blur.then(|| BLUR_STAMP.fetch_add(1, Ordering::Relaxed)),
                                );
                            }
                            #[cfg(windows)]
                            let prepared = native_frame.is_some();
                            #[cfg(not(windows))]
                            let prepared = false;
                            if prepared {
                                None
                            } else {
                                GpuBackdrop::shared().and_then(|gpu| {
                                    gpu.render_nebbia_wiped(job.width, job.height, settings, cov, wipe_ref)
                                })
                            }
                        }
                        BackdropJobKind::FlutedGlass {
                            cover,
                            uniforms,
                            fallback,
                        } => {
                            let baked = cover.zip(uniforms).and_then(|((cw, ch, rgba), u)| {
                                let gpu = GpuBackdrop::shared()?;
                                let out = gpu.render_fluted_glass(
                                    &rgba,
                                    cw,
                                    ch,
                                    job.width,
                                    job.height,
                                    &u,
                                );
                                gpu.release_stage_target();
                                out
                            });
                            baked.or_else(|| {
                                Some(bake_gradient(
                                    fallback.0,
                                    fallback.1,
                                    fallback.2,
                                    job.width,
                                    job.height,
                                ))
                            })
                        }
                    };

                    if let Some(rgba) = rgba_opt {
                        let blur = if job.want_blur {
                            let stamp = BLUR_STAMP.fetch_add(1, Ordering::Relaxed);
                            GpuBackdrop::shared().and_then(|gpu| {
                                if job.width > BLUR_FEED_MAX_W {
                                    let (bw, bh, small) = downsample_rgba_for_blur(
                                        &rgba,
                                        job.width,
                                        job.height,
                                        BLUR_FEED_MAX_W,
                                    );
                                    gpu.blur_rgba(&small, bw, bh, stamp)
                                } else {
                                    gpu.blur_rgba(&rgba, job.width, job.height, stamp)
                                }
                            })
                        } else {
                            None
                        };
                        if let Some(image) =
                            crate::visual::rgba_vec_to_render_image(rgba, job.width, job.height)
                            && let Ok(mut out) = r.lock()
                        {
                            *out = Some(BackdropResult {
                                generation: job.generation,
                                ink: ink.take(),
                                pixels: BackdropPixels::Image(image),
                                blur,
                            });
                        }
                    }
                    #[cfg(windows)]
                    if let Some(frame) = native_frame
                        && let Ok(mut output) = r.lock()
                    {
                        *output = Some(BackdropResult {
                            generation: job.generation,
                            ink,
                            pixels: BackdropPixels::Night(Box::new(frame)),
                            blur: None,
                        });
                    }
                    b.store(false, Ordering::Release);
                }
            })
            .ok();

        Self {
            pending,
            ready,
            busy,
            shutdown,
            handle,
        }
    }

    fn submit(&self, job: BackdropJob) {
        let (lock, cvar) = &*self.pending;
        if let Ok(mut g) = lock.lock() {
            g.frame = Some(job);
            cvar.notify_one();
        }
    }

    fn release(&self, nebbia: bool, stage: bool) {
        let (lock, cvar) = &*self.pending;
        if let Ok(mut pending) = lock.lock() {
            pending.release(nebbia, stage);
            cvar.notify_one();
        }
    }

    fn take_ready(&self) -> Option<BackdropResult> {
        self.ready.try_lock().ok()?.take()
    }

    fn has_work(&self) -> bool {
        if self.busy.load(Ordering::Acquire) {
            return true;
        }
        if self.ready.try_lock().ok().is_some_and(|g| g.is_some()) {
            return true;
        }
        self.pending
            .0
            .try_lock()
            .ok()
            .is_some_and(|g| g.has_work())
    }
}

/// Caches the wallpaper sample separately so the stage can fade over it.
#[derive(Default)]
pub(crate) struct WallpaperBackdrop {
    feed: GlassBackdropFeed,
    custom_blur_key: (usize, u32, u32),
    last_custom_blur: Option<Instant>,
}

impl WallpaperBackdrop {
    pub(crate) fn frame(&self) -> Option<&GlassBackdropFrame> {
        self.feed.frame()
    }

    pub(crate) fn clear(&mut self, window: &mut Window) {
        self.feed.clear(window);
        self.custom_blur_key = (0, 0, 0);
        self.last_custom_blur = None;
    }

    /// Generates a viewport-aligned Dual-Kawase blurred glass feed from a user's
    /// custom wallpaper image (or video frame) so Liquid Glass surfaces always
    /// refract and frost real background colors instead of falling back to flat fill.
    pub(crate) fn sync(&mut self, img: &Arc<RenderImage>, window: &mut Window) {
        static NEXT_STAMP: AtomicU64 = AtomicU64::new(0x1000_0000);
        let vs = window.viewport_size();
        let vw = f32::from(vs.width).max(1.0);
        let vh = f32::from(vs.height).max(1.0);
        let aspect = (vw / vh).clamp(0.4, 3.2);
        let out_w: u32 = 360;
        let out_h: u32 = ((out_w as f32 / aspect).round() as u32).clamp(144, 360);
        let key = (Arc::as_ptr(img) as usize, out_w, out_h);
        if self.custom_blur_key == key && self.feed.frame().is_some() {
            return;
        }
        let now = Instant::now();
        // Throttle animated video-wallpaper blur updates to ~5 Hz (200ms) while dimensions match.
        if self.custom_blur_key.1 == out_w
            && self.custom_blur_key.2 == out_h
            && self.feed.frame().is_some()
            && self
                .last_custom_blur
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(CUSTOM_BLUR_INTERVAL_MS))
        {
            return;
        }
        let Some(bytes) = img.as_bytes(0) else {
            return;
        };
        let sz = img.size(0);
        let sw = u32::from(sz.width);
        let sh = u32::from(sz.height);
        let Some(expected) = (sw as usize).checked_mul(sh as usize).and_then(|n| n.checked_mul(4))
        else {
            return;
        };
        if sw == 0 || sh == 0 || bytes.len() < expected {
            return;
        }
        // Single-pass center-cropped BGRA -> RGBA downsample (< 300 KB vs 33 MB full-res copy).
        let small_rgba = crop_downsample_bgra_to_rgba(&bytes[..expected], sw, sh, out_w, out_h, aspect);
        let stamp = NEXT_STAMP.fetch_add(1, Ordering::Relaxed);
        if let Some(frame) =
            GpuBackdrop::shared().and_then(|gpu| gpu.blur_rgba(&small_rgba, out_w, out_h, stamp))
        {
            self.feed.update(frame, window);
            self.custom_blur_key = key;
            self.last_custom_blur = Some(now);
        } else if let Some(small_img) = image::RgbaImage::from_raw(out_w, out_h, small_rgba) {
            let soft = image::imageops::fast_blur(&small_img, 10.0);
            let frame = Arc::new(forma_gpu::BlurredBackdrop {
                width: out_w,
                height: out_h,
                stamp,
                rgba: soft.into_raw(),
            });
            self.feed.update(frame, window);
            self.custom_blur_key = key;
            self.last_custom_blur = Some(now);
        }
    }

}

/// Manages offscreen GPU/baked `RenderImage` caching, smooth crossfades, and cleanup for `AppState`.
pub struct StageBackdropCache {
    #[cfg(windows)]
    night: night::Layer,
    #[cfg(windows)]
    night_fallback: bool,
    pub(crate) light: atmosphere::Light,
    ink: Option<InkFrame>,
    image: Option<Arc<RenderImage>>,
    prev_image: Option<Arc<RenderImage>>,
    crossfade: MotionValue,
    feed: GlassBackdropFeed,
    last_mode: Option<StageBackdropMode>,
    last_immersive_mix: f32,
    last_song: u64,
    last_light: bool,
    last_cover_key: usize,
    palette6: [u32; 6],
    palette_from: [u32; 6],
    palette_started: Option<Instant>,
    last_gpu_frame: Option<Instant>,
    last_blur_update: Option<Instant>,
    cover_rgba: Option<(u32, u32, Arc<[u8]>)>,
    rain_time: f32,
    recovery: f32,
    mesh_time: f32,
    dither_time: f32,
    last_nebbia_time: f64,
    last_render_size: (u32, u32),
    pending_resize: Option<((u32, u32), Instant)>,
    generation: u64,
    worker: Option<BackdropWorker>,
}

impl Default for StageBackdropCache {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            night: night::Layer::default(),
            #[cfg(windows)]
            night_fallback: std::env::var_os("FORMA_RAIN_READBACK").is_some()
                || std::env::var_os("FORMA_CPU_MATERIAL").is_some(),
            light: atmosphere::Light::default(),
            ink: None,
            image: None,
            prev_image: None,
            crossfade: MotionValue::new(1.0, MotionPreset::Gentle).with_bounded_spring(),
            feed: GlassBackdropFeed::default(),
            last_mode: None,
            last_immersive_mix: 0.0,
            last_song: 0,
            last_light: true,
            last_cover_key: 0,
            palette6: [0x737373, 0x929292, 0xc4c4c4, 0x555860, 0x3b3f46, 0xadb3bc],
            palette_from: [0; 6],
            palette_started: None,
            last_gpu_frame: None,
            last_blur_update: None,
            cover_rgba: None,
            rain_time: 0.0,
            recovery: 8.0,
            mesh_time: 0.0,
            dither_time: 0.0,
            last_nebbia_time: -1.0,
            last_render_size: (0, 0),
            pending_resize: None,
            generation: 1,
            worker: None,
        }
    }
}

const BLUR_FEED_MAX_W: u32 = 480;
const BLUR_UPDATE_INTERVAL_MS: u64 = 140;
const CUSTOM_BLUR_INTERVAL_MS: u64 = 200;

/// Single-pass center-cropped BGRA → RGBA downsampler for custom wallpapers/video frames
/// (`ObjectFit::Cover` alignment without allocating a full-res RGBA copy or cropped clone).
fn crop_downsample_bgra_to_rgba(
    bgra: &[u8],
    sw: u32,
    sh: u32,
    out_w: u32,
    out_h: u32,
    aspect: f32,
) -> Vec<u8> {
    let src_aspect = sw as f32 / sh.max(1) as f32;
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > aspect {
        let cw = ((sh as f32 * aspect).round() as u32).clamp(1, sw);
        ((sw - cw) / 2, 0, cw, sh)
    } else {
        let ch = ((sw as f32 / aspect).round() as u32).clamp(1, sh);
        (0, (sh - ch) / 2, sw, ch)
    };
    let mut out = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let sx = crop_w as f32 / out_w.max(1) as f32;
    let sy = crop_h as f32 / out_h.max(1) as f32;
    let max_x = sw.saturating_sub(1);
    let max_y = sh.saturating_sub(1);
    let sw_u = sw as usize;
    for y in 0..out_h {
        let fy = crop_y as f32 + (y as f32 + 0.5) * sy - 0.5;
        let y0 = (fy.floor().max(0.0) as u32).min(max_y) as usize;
        let y1 = (y0 + 1).min(max_y as usize);
        let row0 = y0 * sw_u;
        let row1 = y1 * sw_u;
        for x in 0..out_w {
            let fx = crop_x as f32 + (x as f32 + 0.5) * sx - 0.5;
            let x0 = (fx.floor().max(0.0) as u32).min(max_x) as usize;
            let x1 = (x0 + 1).min(max_x as usize);
            let i00 = (row0 + x0) * 4;
            let i10 = (row0 + x1) * 4;
            let i01 = (row1 + x0) * 4;
            let i11 = (row1 + x1) * 4;
            let dst = ((y * out_w + x) * 4) as usize;
            // Source is BGRA8; swap R(2) and B(0) while 2x2 averaging into RGBA8.
            out[dst] = ((u16::from(bgra[i00 + 2])
                + u16::from(bgra[i10 + 2])
                + u16::from(bgra[i01 + 2])
                + u16::from(bgra[i11 + 2])
                + 2)
                >> 2) as u8;
            out[dst + 1] = ((u16::from(bgra[i00 + 1])
                + u16::from(bgra[i10 + 1])
                + u16::from(bgra[i01 + 1])
                + u16::from(bgra[i11 + 1])
                + 2)
                >> 2) as u8;
            out[dst + 2] = ((u16::from(bgra[i00])
                + u16::from(bgra[i10])
                + u16::from(bgra[i01])
                + u16::from(bgra[i11])
                + 2)
                >> 2) as u8;
            out[dst + 3] = 255;
        }
    }
    out
}

/// Fast 2x2-box / bilinear-like downsampler for feeding `KawaseBlur` at <= 480px wide,
/// keeping the Kawase D3D11 pyramid under ~1 MB VRAM regardless of stage resolution.
fn downsample_rgba_for_blur(rgba: &[u8], width: u32, height: u32, max_w: u32) -> (u32, u32, Vec<u8>) {
    let bw = max_w.min(width).max(16);
    let bh = ((height as f32 * (bw as f32 / width.max(1) as f32)).round() as u32).max(16);
    let mut out = vec![0u8; (bw as usize) * (bh as usize) * 4];
    let sx = width as f32 / bw as f32;
    let sy = height as f32 / bh as f32;
    let max_x = width.saturating_sub(1);
    let max_y = height.saturating_sub(1);
    let w_usize = width as usize;
    for y in 0..bh {
        let fy = (y as f32 + 0.5) * sy - 0.5;
        let y0 = (fy.floor().max(0.0) as u32).min(max_y) as usize;
        let y1 = (y0 + 1).min(max_y as usize);
        let row0 = y0 * w_usize;
        let row1 = y1 * w_usize;
        for x in 0..bw {
            let fx = (x as f32 + 0.5) * sx - 0.5;
            let x0 = (fx.floor().max(0.0) as u32).min(max_x) as usize;
            let x1 = (x0 + 1).min(max_x as usize);
            let i00 = (row0 + x0) * 4;
            let i10 = (row0 + x1) * 4;
            let i01 = (row1 + x0) * 4;
            let i11 = (row1 + x1) * 4;
            let dst = ((y * bw + x) * 4) as usize;
            out[dst] = ((u16::from(rgba[i00]) + u16::from(rgba[i10]) + u16::from(rgba[i01]) + u16::from(rgba[i11]) + 2) >> 2) as u8;
            out[dst + 1] = ((u16::from(rgba[i00 + 1]) + u16::from(rgba[i10 + 1]) + u16::from(rgba[i01 + 1]) + u16::from(rgba[i11 + 1]) + 2) >> 2) as u8;
            out[dst + 2] = ((u16::from(rgba[i00 + 2]) + u16::from(rgba[i10 + 2]) + u16::from(rgba[i01 + 2]) + u16::from(rgba[i11 + 2]) + 2) >> 2) as u8;
            out[dst + 3] = 255;
        }
    }
    (bw, bh, out)
}

#[inline]
fn ign_noise(x: f32, y: f32) -> f32 {
    let dot = x * 0.06711056 + y * 0.00583715;
    (52.9829189 * dot.fract()).fract()
}

#[inline]
fn tpdf_dither(x: u32, y: u32) -> f32 {
    let fx = x as f32;
    let fy = y as f32;
    (ign_noise(fx, fy) - ign_noise(fx + 17.0, fy + 31.0)) * (1.15 / 255.0)
}

#[inline]
fn mix_vec4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn hex_to_vec4(hex: u32, light: bool, alpha: f32) -> [f32; 4] {
    let mut c: Hsla = rgb(hex).into();
    c.s = c.s.min(0.84);
    c.l = if light {
        (0.68 + (c.l - 0.5) * 0.28).clamp(0.46, 0.94)
    } else {
        (0.28 + (c.l - 0.5) * 0.34).clamp(0.10, 0.58)
    };
    let rgba = Rgba::from(c);
    [rgba.r, rgba.g, rgba.b, alpha]
}

fn hex_to_raw_vec4(hex: u32, alpha: f32) -> [f32; 4] {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    [r, g, b, alpha]
}

fn cover_key(cover: Option<&Arc<RenderImage>>) -> usize {
    cover.map_or(0, |img| Arc::as_ptr(img) as usize)
}

impl StageBackdropCache {
    pub fn step_time(&mut self, env: AudioEnvelope, playing: bool, reduced: bool, dt: f32) {
        if reduced {
            return;
        }
        let dt = dt.clamp(0.0, 0.10);
        self.rain_time += dt;
        let speed_mul = if playing {
            1.0 + env.power * 0.85 + env.onset * 0.65
        } else {
            0.52 + env.power * 0.45
        };
        self.mesh_time = (self.mesh_time + dt * 0.42 * speed_mul) % 10000.0;
        self.dither_time = (self.dither_time + dt * (0.38 + env.bass * 0.55)) % 10000.0;
    }

    pub fn step_transition(&mut self, dt: f32, reduced: bool, window: &mut Window) -> bool {
        self.crossfade.set_reduced(reduced);
        let moving = self.crossfade.step(dt);
        if !moving && self.crossfade.is_settled()
            && let Some(old) = self.prev_image.take()
        {
            let _ = window.drop_image(old);
        }
        moving
    }

    fn discard_layers(&mut self, window: &mut Window) {
        #[cfg(windows)]
        self.night.clear();
        self.replace_image(None, window);
        if let Some(old) = self.prev_image.take() {
            let _ = window.drop_image(old);
        }
        self.crossfade.jump_to(1.0);
        self.ink = None;
        self.feed.clear(window);
        self.last_blur_update = None;
        self.last_gpu_frame = None;
    }

    fn begin_crossfade(&mut self, window: &mut Window) {
        if let Some(current) = self.image.take() {
            if let Some(older) = self.prev_image.replace(current) {
                let _ = window.drop_image(older);
            }
            self.crossfade.set_reduced(false);
            self.crossfade.jump_to(0.0);
            self.crossfade.retarget(1.0);
            window.request_animation_frame();
        }
    }

    fn replace_image(&mut self, new_image: Option<Arc<RenderImage>>, window: &mut Window) {
        if let Some(old) = self.image.take() {
            let _ = window.drop_image(old);
        }
        self.image = new_image;
    }

    fn ensure_worker(&mut self) -> &BackdropWorker {
        self.worker.get_or_insert_with(BackdropWorker::spawn)
    }

    pub(crate) fn ink_ready(&self, lyrics: &Arc<crate::lyrics_page::LoadedLyrics>, time: f64) -> bool {
        #[cfg(windows)]
        let native = self.night.presented();
        #[cfg(not(windows))]
        let native = false;
        (self.image.is_some() || native)
            && self.crossfade.value() >= 0.50
            && self.ink.as_ref().is_some_and(|stamp| stamp.matches(lyrics, time))
    }

    #[cfg(windows)]
    pub(crate) fn take_night_update(&self) -> bool {
        self.night.take_update()
    }

    #[cfg(all(windows, test))]
    pub(crate) fn presented_native_rain(&self) -> bool {
        self.night.presented()
    }

    pub fn has_inflight_work(&self) -> bool {
        self.pending_resize.is_some_and(|(_, since)| since.elapsed() < Duration::from_millis(160))
            || self.worker.as_ref().is_some_and(BackdropWorker::has_work)
    }

    pub(crate) fn poll_worker(&mut self, now: Instant, window: &mut Window) {
        #[cfg(windows)]
        if self.night.failed() {
            self.night_fallback = true;
            self.generation = self.generation.wrapping_add(1);
            self.discard_layers(window);
        } else if let Some(small) = self.night.take_glass() {
            self.feed.update(small, window);
            self.last_blur_update = Some(now);
        }
        let Some(res) = self.worker.as_ref().and_then(BackdropWorker::take_ready) else {
            return;
        };
        if res.generation != self.generation {
            return;
        }
        self.ink = res.ink;
        match res.pixels {
            BackdropPixels::Image(image) => {
                #[cfg(windows)]
                self.night.clear();
                self.replace_image(Some(image), window);
            }
            #[cfg(windows)]
            BackdropPixels::Night(frame) => {
                self.replace_image(None, window);
                self.night.submit(*frame);
            }
        }
        if let Some(frame) = res.blur {
            self.feed.update(frame, window);
            self.last_blur_update = Some(now);
        }
    }

    fn want_blur_now(&self, force_blur: bool, now: Instant) -> bool {
        force_blur
            || self.feed.frame().is_none()
            || self
                .last_blur_update
                .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(BLUR_UPDATE_INTERVAL_MS))
    }

    pub fn frame(&self) -> Option<&GlassBackdropFrame> {
        self.feed.frame()
    }

    pub fn clear(&mut self, window: &mut Window) {
        if self.last_mode.is_none() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.discard_layers(window);
        self.last_mode = None;
        self.pending_resize = None;
        self.cover_rgba = None;
        if let Some(w) = &self.worker {
            w.release(true, true);
        } else if let Some(gpu) = GpuBackdrop::try_get() {
            gpu.release_nebbia();
            gpu.release_stage_target();
        }
    }

    /// Read-only preview of the already-rendered stage backdrop (plus active
    /// crossfade) for secondary surfaces such as the Hub Play card, avoiding
    /// duplicate GPU dispatches or cache thrashing.
    pub fn render_cached_layer(&self, radius: Pixels) -> Option<AnyElement> {
        let base = self.compose_layers(radius).or_else(|| {
            // A matching neutral base also keeps the toolbar legible during
            // the very first frame or on machines without the GPU renderer.
            let color = match self.last_mode? {
                StageBackdropMode::Newsprint => 0xf3f0e6,
                StageBackdropMode::Midnight => 0x111625,
                StageBackdropMode::Duotone => 0x14121d,
                StageBackdropMode::Aqua => 0x091c31,
                StageBackdropMode::Resonance => 0x0a1617,
                StageBackdropMode::Travertine => 0xefe3cc,
                StageBackdropMode::Garden => 0xe0ecd9,
                StageBackdropMode::Spectrum => 0x171324,
                StageBackdropMode::Coast => 0x133059,
                StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight => 0x354c59,
                _ => return None,
            };
            Some(canvas(|_, _, _| (), move |area, _, window, _| {
                forma_ui::paint_squircle_fill(window, area, f32::from(radius), CONTINUOUS_RECT_SMOOTHNESS, rgb(color));
            }).size_full().into_any_element())
        })?;
        if let Some(mode) = self.last_mode.filter(|m| m.is_kinetic()) {
            let layer = self.light.layer(mode, radius);
            return Some(div().absolute().inset_0().child(base).child(layer).into_any_element());
        }
        Some(base)
    }

    fn compose_layers(&self, radius: Pixels) -> Option<AnyElement> {
        let current = self.image.clone();
        let prev = self.prev_image.clone();
        #[cfg(windows)]
        let native = self.night.active().then(|| self.night.layer(radius));
        #[cfg(not(windows))]
        let native: Option<AnyElement> = None;
        if current.is_none() && prev.is_none() && native.is_none() {
            return None;
        }
        let mix = self.crossfade.value().clamp(0.0, 1.0);
        let paint_layer = |img: Arc<RenderImage>| {
            canvas(
                |_, _, _| (),
                move |area, _, window, _| {
                    let _ = paint_squircle_image(
                        window,
                        area,
                        area,
                        f32::from(radius),
                        CONTINUOUS_RECT_SMOOTHNESS,
                        img,
                    );
                },
            )
            .size_full()
        };
        let mut container = div().absolute().inset_0().overflow_hidden();
        if let Some(prev_img) = prev.filter(|_| (current.is_none() && native.is_none()) || mix < 0.999) {
            container = container.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(paint_layer(prev_img)),
            );
        }
        if let Some(layer) = native.or_else(|| current.map(|img| paint_layer(img).into_any_element())) {
            let layer = div().absolute().inset_0().child(layer);
            let layer = if self.prev_image.is_some() && mix < 0.999 {
                layer.opacity(mix)
            } else {
                layer
            };
            container = container.child(layer);
        }
        Some(container.into_any_element())
    }

    pub fn recovery(&self) -> f32 {
        self.recovery
    }

    pub fn set_recovery(&mut self, seconds: f32) {
        self.recovery = seconds;
        self.last_gpu_frame = None;
    }

    pub(crate) const ORBIT_COLORS: [u32; 6] =
        [0x102944, 0x35618b, 0xffbd61, 0x07182d, 0x73b9cf, 0xfbf2da];
    pub(crate) const JOURNAL_COLORS: [u32; 6] =
        [0x72442b, 0x204d40, 0xcf8738, 0x372923, 0x93a58b, 0xf8edd7];

    pub(crate) fn album_colors(&self, style: crate::lyrics_page::LyricStyle) -> [u32; 6] {
        use crate::lyrics_page::LyricStyle;
        // A grey/black sleeve is still a deliberate palette. Only substitute
        // a house palette for a genuinely missing cover.
        match (self.last_cover_key, style) {
            (0, LyricStyle::Mad) => [0xd2fb21, 0xff4d21, 0x151517, 0xf8f4e9, 0x171719, 0xd2fb21],
            (0, LyricStyle::Album) => [0x133ca6, 0xf42f17, 0xfff3df, 0x111217, 0x123491, 0x17161b],
            (0, LyricStyle::Orbit) => Self::ORBIT_COLORS,
            (0, LyricStyle::Journal) => Self::JOURNAL_COLORS,
            _ => self.palette6,
        }
    }

    fn stage_palette(&self, now: Instant, reduced: bool) -> [u32; 6] {
        let Some(start) = self.palette_started.filter(|_| !reduced) else {
            return self.palette6;
        };
        let mix = (now.duration_since(start).as_secs_f32() / 0.9).min(1.0);
        std::array::from_fn(|i| {
            crate::visual::blend_oklch(self.palette_from[i], self.palette6[i], mix)
        })
    }

    fn resolve_render_size(
        &mut self,
        window: &Window,
        card_size: Option<(f32, f32)>,
        max_long_edge: u32,
        immediate: bool,
        now: Instant,
    ) -> ((u32, u32), bool) {
        let vs = window.viewport_size();
        let dpi = window.scale_factor().clamp(1.0, 2.5);
        let (width, height) = card_size.unwrap_or((vs.width.into(), vs.height.into()));
        let mut w = (width * dpi).round().max(160.0);
        let mut h = (height * dpi).round().max(120.0);
        let long = w.max(h);
        if long > max_long_edge as f32 {
            let s = max_long_edge as f32 / long;
            w *= s;
            h *= s;
        }
        let target = (
            ((w as u32 + 7) & !7).clamp(160, max_long_edge),
            ((h as u32 + 7) & !7).clamp(120, max_long_edge),
        );
        if self.last_render_size == (0, 0) || immediate {
            let changed = self.last_render_size != target;
            self.last_render_size = target;
            self.pending_resize = None;
            return (target, changed);
        }
        if target == self.last_render_size {
            self.pending_resize = None;
            return (target, false);
        }
        // Debounce live window-border drags by 100ms so GPU textures don't reallocate every frame.
        match self.pending_resize {
            Some((pending, since)) if pending == target => {
                if now.duration_since(since) >= Duration::from_millis(100) {
                    self.last_render_size = target;
                    self.pending_resize = None;
                    (target, true)
                } else {
                    (self.last_render_size, false)
                }
            }
            _ => {
                self.pending_resize = Some((target, now));
                (self.last_render_size, false)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_stage_element(
        &mut self,
        mode: StageBackdropMode,
        song_id: u64,
        composition: Composition,
        art_colors: [u32; 3],
        cover: Option<&Arc<RenderImage>>,
        light: bool,
        flow_t: f32,
        env: AudioEnvelope,
        reduced: bool,
        immersive_mix: f32,
        radius: Pixels,
        card_size: Option<(f32, f32)>,
        nebbia_lyrics: Option<(Arc<crate::lyrics_page::LoadedLyrics>, f64)>,
        window: &mut Window,
    ) -> AnyElement {
        let now = Instant::now();
        let mode = mode.for_renderer(cfg!(windows));
        let immersive_mix = immersive_mix.clamp(0.0, 1.0);
        let ckey = cover_key(cover);
        let theme_changed = self.last_mode.is_some() && self.last_light != light;
        let song_or_theme_changed =
            self.last_song != song_id || self.last_light != light || self.last_cover_key != ckey;
        let mode_changed = self.last_mode != Some(mode);
        let mix_moved = (immersive_mix - self.last_immersive_mix).abs() > 0.002;
        let contrast_flip = (mode_changed || theme_changed) && self.last_mode.is_some_and(|old| {
            old.uses_dark_paper(self.last_light) != mode.uses_dark_paper(light)
        });
        let stale_ink = self.ink.as_ref().is_some_and(|frame| {
            nebbia_lyrics.as_ref().is_none_or(|(lyrics, time)| !frame.matches(lyrics, *time))
        });

        let needs_cover_rgba = mode == StageBackdropMode::NebbiaCover;
        let mut raw_cover: Option<(u32, u32, Vec<u8>)> = None;
        if song_or_theme_changed {
            raw_cover = cover.and_then(|img| crate::visual::render_image_to_rgba(img));
            let extracted = raw_cover
                .as_ref()
                .map(|(w, h, rgba)| crate::visual::palette6_from_rgba(rgba, *w, *h));
            let target = extracted.unwrap_or([
                art_colors[0],
                art_colors[1],
                art_colors[2],
                art_colors[0],
                art_colors[1],
                art_colors[2],
            ]);
            if target != self.palette6 {
                self.palette_from = self.stage_palette(now, reduced);
                self.palette_started = (self.last_mode.is_some() && !reduced).then_some(now);
                self.palette6 = target;
            }
            self.cover_rgba = None;
            self.last_song = song_id;
            self.last_light = light;
            self.last_cover_key = ckey;
        }
        if needs_cover_rgba {
            if self.cover_rgba.is_none() {
                let raw = raw_cover
                    .take()
                    .or_else(|| cover.and_then(|img| crate::visual::render_image_to_rgba(img)));
                self.cover_rgba = raw.and_then(|(w, h, rgba)| {
                    if w.max(h) <= 384 {
                        Some((w, h, Arc::from(rgba)))
                    } else {
                        let scale = 384.0 / w.max(h) as f32;
                        let image = image::RgbaImage::from_raw(w, h, rgba)?;
                        let nw = (w as f32 * scale).round().max(1.0) as u32;
                        let nh = (h as f32 * scale).round().max(1.0) as u32;
                        let resized = image::imageops::resize(
                            &image,
                            nw,
                            nh,
                            image::imageops::FilterType::Triangle,
                        );
                        Some((nw, nh, Arc::from(resized.into_raw())))
                    }
                });
            }
        } else {
            self.cover_rgba = None;
        }
        let was_nebbia = matches!(
            self.last_mode,
            Some(StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight)
        );
        let is_nebbia = matches!(
            mode,
            StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight
        );
        if mode_changed && self.last_mode.is_some() {
            let rel_nebbia = was_nebbia;
            let rel_stage = is_nebbia || mode == StageBackdropMode::Gradient || mode.is_kinetic();
            if (rel_nebbia || rel_stage)
                && let Some(w) = &self.worker
            {
                w.release(rel_nebbia, rel_stage);
            }
        }
        let static_mode = mode.is_static();
        let transition = self.last_mode.is_some()
            && (mode_changed || theme_changed || (static_mode && song_or_theme_changed));
        // The toolbar and lyric ink already use the incoming palette. A previous
        // sheet with the opposite contrast, or an old line baked into the rain,
        // cannot be used as the base while the new render is in flight.
        if stale_ink || contrast_flip || (transition && (reduced || was_nebbia)) {
            self.discard_layers(window);
        } else if transition {
            self.begin_crossfade(window);
        }
        self.last_mode = Some(mode);
        self.last_immersive_mix = immersive_mix;

        let max_edge = match mode {
            mode if mode.is_kinetic() => 1024,
            StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight
                if nebbia_lyrics.is_some() =>
            {
                1280
            }
            StageBackdropMode::FlutedGlass
            | StageBackdropMode::Gradient => 1280,
            _ => 960,
        };
        #[cfg(windows)]
        let native = self.night.active();
        #[cfg(not(windows))]
        let native = false;
        let ((render_w, render_h), size_changed) =
            self.resolve_render_size(window, card_size, max_edge, (self.image.is_none() && !native) || mode_changed, now);
        let force_blur = mode_changed || song_or_theme_changed || size_changed || stale_ink;
        if force_blur {
            if mode_changed || song_or_theme_changed {
                self.ink = None;
            }
            self.generation = self.generation.wrapping_add(1);
        }
        let want_blur = self.want_blur_now(force_blur, now);
        let generation = self.generation;

        match mode {
            StageBackdropMode::Newsprint | StageBackdropMode::Midnight | StageBackdropMode::Duotone
            | StageBackdropMode::Aqua | StageBackdropMode::Resonance
            | StageBackdropMode::Travertine | StageBackdropMode::Garden | StageBackdropMode::Spectrum | StageBackdropMode::Coast => {
                // The animated toolbar tint may still belong to the previous
                // song. Print the cached paper with the same ink as the type.
                use crate::lyrics_page::LyricStyle;
                let (album, tint) = match mode {
                    StageBackdropMode::Midnight | StageBackdropMode::Newsprint => {
                        let style = if mode == StageBackdropMode::Midnight {
                            LyricStyle::Orbit
                        } else {
                            LyricStyle::Journal
                        };
                        let colors = self.album_colors(style);
                        (colors, colors[2])
                    }
                    _ => (self.palette6, art_colors[2]),
                };
                // Cache the detailed grain, animate the lighting over it in
                // render_cached_layer without texture uploads on every beat.
                if self.last_gpu_frame.is_none() || mode_changed || song_or_theme_changed || size_changed {
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur: true,
                        kind: BackdropJobKind::Typography(mode, tint, album, song_id),
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
            StageBackdropMode::Gradient => {
                if self.last_gpu_frame.is_none() || mode_changed || song_or_theme_changed || size_changed {
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur: true,
                        kind: BackdropJobKind::Gradient {
                            composition,
                            art_colors,
                            light,
                        },
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
            StageBackdropMode::Latent | StageBackdropMode::LatentDither => {
                let show_dither = mode == StageBackdropMode::LatentDither;
                let interval_ms = if mix_moved { 22 } else { 33 };
                let should_update = self.last_gpu_frame.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || size_changed
                    || (!reduced
                        && self
                            .last_gpu_frame
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms)));
                if should_update {
                    let bg_hex = if light { 0xfaf9f5 } else { 0x0b0d12 };
                    let overlay_color = hex_to_raw_vec4(bg_hex, 1.0);
                    let colors = self.stage_palette(now, reduced);
                    let accent_hex =
                        crate::visual::oklch_contrast_accent(colors[2], bg_hex, light);
                    let normal_mesh = [
                        colors[0], colors[1], colors[2], colors[3], bg_hex, accent_hex,
                    ]
                    .map(|color| hex_to_vec4(color, light, 1.0));
                    let immersive_mesh = colors.map(|color| hex_to_vec4(color, light, 1.0));
                    let mesh = std::array::from_fn(|i| {
                        mix_vec4(normal_mesh[i], immersive_mesh[i], immersive_mix)
                    });
                    let dynamics = mix_value(1.0, 1.6, immersive_mix);
                    let normal_overlay = if light { 0.30 } else { 0.22 };
                    let immersive_overlay = if light { 0.14 } else { 0.10 };
                    let uniforms = LatentUniforms {
                        resolution: [render_w as f32, render_h as f32],
                        mesh_time: self.mesh_time,
                        dither_time: self.dither_time,
                        distortion: (0.48 + (env.power * 0.56 + env.onset * 0.12) * dynamics)
                            .clamp(0.25, 1.65),
                        swirl: (0.34 + (env.mid * 0.36 + env.bass * 0.12) * dynamics)
                            .clamp(0.1, 1.3),
                        dither_size: (4.2 - env.bass * 1.4).clamp(2.2, 5.0),
                        dither_opacity: if show_dither {
                            (0.20 + env.bass * 0.14).clamp(0.15, 0.40)
                        } else {
                            0.0
                        },
                        show_dither: if show_dither { 1.0 } else { 0.0 },
                        overlay: mix_value(normal_overlay, immersive_overlay, immersive_mix),
                        mesh_scale: 1.02 + env.power * 0.018,
                        dither_scale: 1.015 + env.bass * 0.02,
                        saturate: (1.08 + env.mid * 0.26).clamp(0.92, 1.45),
                        brightness: if light {
                            1.02 + env.power * 0.04
                        } else {
                            0.94 + env.power * 0.14
                        },
                        vignette: if light { 0.16 } else { 0.28 },
                        _pad0: 0.0,
                        dither_back: overlay_color,
                        dither_front: hex_to_vec4(accent_hex, light, 1.0),
                        overlay_color,
                        mesh,
                    };
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur,
                        kind: BackdropJobKind::Latent { uniforms },
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
            StageBackdropMode::CinemaBokeh => {
                let interval_ms = if mix_moved { 22 } else { 33 };
                let should_update = self.last_gpu_frame.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || size_changed
                    || (!reduced
                        && self
                            .last_gpu_frame
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms)));
                if should_update {
                    let bg_hex = if light { 0xf7f4ec } else { 0x0a0c10 };
                    let colors = self.stage_palette(now, reduced);
                    let palette = colors.map(|color| hex_to_vec4(color, light, 1.0));
                    let normal_overlay = if light { 0.28 } else { 0.22 };
                    let immersive_overlay = if light { 0.14 } else { 0.10 };
                    let uniforms = CinemaBokehUniforms {
                        resolution: [render_w as f32, render_h as f32],
                        time: self.rain_time,
                        bass: env.bass,
                        onset: env.onset,
                        vocal: env.vocal,
                        light_mode: if light { 1.0 } else { 0.0 },
                        overlay: mix_value(normal_overlay, immersive_overlay, immersive_mix),
                        overlay_color: hex_to_raw_vec4(bg_hex, 1.0),
                        palette,
                    };
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur,
                        kind: BackdropJobKind::CinemaBokeh { uniforms },
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
            StageBackdropMode::LiquidChrome => {
                let interval_ms = if mix_moved { 22 } else { 33 };
                let should_update = self.last_gpu_frame.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || size_changed
                    || (!reduced
                        && self
                            .last_gpu_frame
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms)));
                if should_update {
                    let bg_hex = if light { 0xf6f6f3 } else { 0x090b10 };
                    let colors = self.stage_palette(now, reduced);
                    let palette = colors.map(|color| hex_to_vec4(color, light, 1.0));
                    let normal_overlay = if light { 0.30 } else { 0.22 };
                    let immersive_overlay = if light { 0.14 } else { 0.10 };
                    let uniforms = LiquidChromeUniforms {
                        resolution: [render_w as f32, render_h as f32],
                        time: self.mesh_time * 1.45,
                        bass: env.bass,
                        mid: env.mid,
                        vocal: env.vocal,
                        light_mode: if light { 1.0 } else { 0.0 },
                        overlay: mix_value(normal_overlay, immersive_overlay, immersive_mix),
                        overlay_color: hex_to_raw_vec4(bg_hex, 1.0),
                        palette,
                    };
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur,
                        kind: BackdropJobKind::LiquidChrome { uniforms },
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
            StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight => {
                let writing = nebbia_lyrics;
                let interval_ms = if writing.is_some() { 28 } else { 33 };
                let time_jumped =
                    writing.as_ref().is_some_and(|(_, t)| (t - self.last_nebbia_time).abs() > 0.25);
                let elapsed = self
                    .last_gpu_frame
                    .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms));
                if self.last_gpu_frame.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || size_changed
                    || time_jumped
                    || (!reduced && elapsed)
                {
                    let cover_payload = self.cover_rgba.as_ref().map(|(width, height, rgba)| {
                        (
                            *width,
                            *height,
                            Arc::clone(rgba),
                            song_id ^ (ckey as u64).rotate_left(23),
                        )
                    });
                    let settings = NebbiaSettings {
                        mode: if mode == StageBackdropMode::NebbiaCover {
                            NebbiaMode::CoverBokeh
                        } else {
                            NebbiaMode::RainyNight
                        },
                        seconds: self.rain_time,
                        bass: env.bass,
                        onset: env.onset,
                        fog_recovery: self.recovery,
                    };
                    let wipe_payload = writing.map(|(lyrics, lyric_time)| {
                        self.last_nebbia_time = lyric_time;
                        (lyrics, lyric_time, self.recovery)
                    });
                    #[cfg(windows)]
                    let native = mode == StageBackdropMode::NebbiaNight && !self.night_fallback;
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur,
                        kind: BackdropJobKind::Nebbia {
                            #[cfg(windows)]
                            native,
                            settings,
                            cover: cover_payload,
                            wipe: wipe_payload,
                        },
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
            StageBackdropMode::FlutedGlass => {
                if self.last_gpu_frame.is_none() || mode_changed || song_or_theme_changed || size_changed {
                    let cover_raw = raw_cover
                        .take()
                        .or_else(|| cover.and_then(|img| crate::visual::render_image_to_rgba(img)));
                    let uniforms = cover_raw.as_ref().map(|(cw, ch, _)| {
                        let bg_hex = if light { 0xfaf9f5 } else { 0x0b0e14 };
                        FlutedGlassUniforms {
                            out_size: [render_w as f32, render_h as f32],
                            cover_size: [*cw as f32, *ch as f32],
                            ridges: 36.0,
                            distortion: 0.48,
                            blur_radius: 0.022,
                            overlay: if light { 0.50 } else { 0.42 },
                            grain: 0.026,
                            light_mode: if light { 1.0 } else { 0.0 },
                            _pad0: 0.0,
                            _pad1: 0.0,
                            overlay_color: hex_to_raw_vec4(bg_hex, 1.0),
                        }
                    });
                    self.ensure_worker().submit(BackdropJob {
                        generation,
                        width: render_w,
                        height: render_h,
                        want_blur: true,
                        kind: BackdropJobKind::FlutedGlass {
                            cover: cover_raw,
                            uniforms,
                            fallback: (composition, art_colors, light),
                        },
                    });
                    self.last_gpu_frame = Some(now);
                }
            }
        }

        if let Some(layers) = self.render_cached_layer(radius) {
            return layers;
        }

        // Instant zero-cost analytical fallback with live ambient drift.
        stage(composition, art_colors, light, flow_t, env.bass, radius).into_any_element()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Composition {
    axis: f32,
    phase: [f32; 2],
    reach: f32,
}

impl Composition {
    pub(crate) fn from_seed(seed: u64) -> Self {
        let sample = |shift: u32| ((seed >> shift) & 255) as f32 / 255.0;
        let (sin, cos) = (std::f32::consts::TAU * sample(16)).sin_cos();
        Self {
            axis: 70.0 + 240.0 * sample(0),
            phase: [cos, sin],
            reach: 0.56 + 0.25 * sample(24),
        }
    }

    fn interpolate(self, to: Self, mix: f32) -> Self {
        let axis_delta = (to.axis - self.axis + 540.0).rem_euclid(360.0) - 180.0;
        Self {
            axis: self.axis + axis_delta * mix,
            phase: std::array::from_fn(|index| mix_value(self.phase[index], to.phase[index], mix)),
            reach: mix_value(self.reach, to.reach, mix),
        }
    }
}

pub(crate) struct StageFlow {
    seed: u64,
    from: Composition,
    to: Composition,
    mix: MotionValue,
}

impl Default for StageFlow {
    fn default() -> Self {
        let composition = Composition::from_seed(0);
        Self {
            seed: 0,
            from: composition,
            to: composition,
            mix: MotionValue::new(1.0, MotionPreset::Natural).with_bounded_spring(),
        }
    }
}

impl StageFlow {
    pub(crate) fn composition(&self) -> Option<Composition> {
        (self.seed != 0).then(|| {
            self.from
                .interpolate(self.to, self.mix.value().clamp(0.0, 1.0))
        })
    }

    pub(crate) fn update(&mut self, seed: u64, dt: f32, reduced: bool) -> bool {
        self.mix.set_reduced(reduced);
        let changed = seed != self.seed;
        if changed {
            let destination = Composition::from_seed(seed);
            self.from = self.composition().unwrap_or(destination);
            self.to = destination;
            self.seed = seed;
            self.mix.jump_to(0.0);
            self.mix.retarget(1.0);
        }
        self.mix.step(dt) || changed
    }
}

const LOOP_SECONDS: f32 = 96.0;

#[derive(Clone, Copy)]
struct Flow {
    offset: [[f32; 2]; 2],
    reach: [f32; 2],
}

impl Composition {
    fn flow(self, seconds: f32) -> Flow {
        let phase = (seconds.rem_euclid(LOOP_SECONDS) / LOOP_SECONDS) * std::f32::consts::TAU;
        let (first_sin, first_cos) = (3.0 * phase).sin_cos();
        let (second_sin, second_cos) = (2.0 * phase).sin_cos();
        let [cos, sin] = self.phase;
        let first = [
            first_cos * cos - first_sin * sin,
            first_sin * cos + first_cos * sin,
        ];
        let second = [
            second_cos * cos + second_sin * sin,
            second_sin * cos - second_cos * sin,
        ];
        Flow {
            offset: [
                [0.23 * first[0] + 0.05 * second[1], 0.17 * first[1]],
                [0.20 * second[1], -0.19 * second[0] + 0.05 * first[0]],
            ],
            reach: [self.reach + 0.11 * second[0], 0.73 + 0.11 * first[1]],
        }
    }
}

fn mix_value(from: f32, to: f32, mix: f32) -> f32 {
    from + (to - from) * mix
}

fn tint(color: u32, lightness: f32, opacity: f32) -> Hsla {
    let mut ink: Hsla = rgb(color).into();
    // Adjust exposure for readable lyrics and keep the hue and chroma
    // sampled from the actual artwork.
    ink.l = (lightness + (ink.l - 0.5) * 0.12).clamp(0.06, 0.98);
    ink.s = ink.s.min(0.74);
    ink.a = opacity;
    ink
}

fn bake_gradient(composition: Composition, colors: [u32; 3], light: bool, width: u32, height: u32) -> Vec<u8> {
    let lightness = if light { [0.72, 0.84, 0.97] } else { [0.07, 0.28, 0.26] };
    let stops = std::array::from_fn::<_, 3, _>(|i| Rgba::from(tint(colors[i], lightness[i], 1.0)));
    let glow_tint = Rgba::from(tint(colors[1], if light { 0.88 } else { 0.34 }, 1.0));
    let (sin, cos) = (composition.axis - 90.0).to_radians().sin_cos();
    let span = (cos.abs() + sin.abs()).max(f32::EPSILON);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let fx = (x as f32 + 0.5) / width.max(1) as f32;
        let fy = (y as f32 + 0.5) / height.max(1) as f32;
        let cx = fx - 0.5;
        let cy = fy - 0.5;
        let t = ((0.5 + (cx * cos + cy * sin) / span) * 2.0).clamp(0.0, 2.0);
        let segment = usize::from(t >= 1.0);
        let s = t - segment as f32;
        // Smoothstep easing prevents a linear crease at the middle color stop.
        let eased = s * s * (3.0 - 2.0 * s);
        let a = stops[segment];
        let b = stops[segment + 1];
        // Subtle radial atmospheric highlight off-center.
        let gx = (fx - (0.5 + composition.phase[0] * 0.22)) * 1.25;
        let gy = fy - (0.5 + composition.phase[1] * 0.22);
        let glow = (1.0 - (gx * gx + gy * gy).sqrt() / 0.85).clamp(0.0, 1.0).powi(2) * 0.22;
        let dither = tpdf_dither(x, y);
        let channel = |from: f32, to: f32, g: f32| {
            let base = from + (to - from) * eased;
            let lit = base * (1.0 - glow) + g * glow + dither;
            (lit.clamp(0.0, 1.0) * 255.0).round() as u8
        };
        image::Rgba([
            channel(a.r, b.r, glow_tint.r),
            channel(a.g, b.g, glow_tint.g),
            channel(a.b, b.b, glow_tint.b),
            255,
        ])
    })
    .into_raw()
}

pub fn lyric_accent(cover: u32, light_theme: bool) -> u32 {
    let background = if light_theme { 0xfafaf6 } else { 0x101318 };
    crate::visual::oklch_contrast_accent(cover, background, light_theme)
}

pub(crate) fn stage(
    composition: Composition,
    colors: [u32; 3],
    light: bool,
    seconds: f32,
    bass_energy: f32,
    radius: Pixels,
) -> impl IntoElement {
    let axis = composition.axis;
    let flow = composition.flow(seconds);
    let bass = bass_energy.clamp(0.0, 1.0);
    canvas(
        |_, _, _| (),
        move |area, _, window, _| {
            let outline = (f32::from(radius) > 0.0)
                .then(|| squircle_fill_path(area, f32::from(radius), CONTINUOUS_RECT_SMOOTHNESS))
                .flatten();
            let paint = |window: &mut Window, background| {
                if let Some(outline) = &outline {
                    window.paint_path(outline.clone(), background);
                } else {
                    window.paint_quad(fill(area, background));
                }
            };
            let (pale, deep, middle, accent) = if light {
                (0.98, 0.71, 0.76, 0.91)
            } else {
                (0.29, 0.07, 0.35, 0.19)
            };
            let [start, end] = projected_gradient_stops(area.size, axis, [0.0, 0.0], [0.0, 1.0]);
            let base = linear_gradient(
                axis,
                linear_color_stop(tint(colors[0], deep, 1.0), start),
                linear_color_stop(tint(colors[2], pale, 1.0), end),
            );
            paint(window, base);
            for (index, (angle, color, lightness, alpha, offset, reach)) in [
                (
                    axis + 108.0,
                    colors[1],
                    middle,
                    0.58 + 0.08 * bass,
                    flow.offset[0],
                    flow.reach[0] + 0.08 * bass,
                ),
                (
                    axis + 242.0,
                    colors[2],
                    accent,
                    0.48 + 0.08 * bass,
                    flow.offset[1],
                    flow.reach[1] + 0.07 * bass,
                ),
                (
                    axis + 174.0,
                    colors[0],
                    if light { 0.86 } else { 0.24 },
                    0.30 + 0.08 * bass,
                    [-flow.offset[0][1], flow.offset[1][0]],
                    0.68 + 0.06 * bass,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let _ = index;
                const SCALE: f32 = 1.76;
                let start = (1.0 - SCALE) * 0.5;
                let [start, end] = projected_gradient_stops(
                    area.size,
                    angle,
                    offset,
                    [start, start + SCALE * reach],
                );
                let wash = linear_gradient(
                    angle,
                    linear_color_stop(tint(color, lightness, alpha.clamp(0.0, 0.85)), start),
                    linear_color_stop(tint(color, lightness, 0.0), end),
                );
                paint(window, wash);
            }
            // Subtle top & bottom atmosphere vignette for lyric readability.
            let edge_color = if light {
                gpui::rgba(0xffffff38)
            } else {
                gpui::rgba(0x05070a58)
            };
            let transparent = if light {
                gpui::rgba(0xffffff00)
            } else {
                gpui::rgba(0x05070a00)
            };
            let top_vignette = linear_gradient(
                180.0,
                linear_color_stop(edge_color, 0.0),
                linear_color_stop(transparent, 0.26),
            );
            let bottom_vignette = linear_gradient(
                0.0,
                linear_color_stop(edge_color, 0.0),
                linear_color_stop(transparent, 0.30),
            );
            paint(window, top_vignette);
            paint(window, bottom_vignette);
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_release_survives_coalescing_background_frames() {
        let mut pending = BackdropInbox::default();
        pending.release(true, false);
        pending.release(false, true);
        for generation in [1, 2] {
            pending.frame = Some(BackdropJob {
                generation,
                width: 8,
                height: 8,
                want_blur: false,
                kind: BackdropJobKind::Gradient {
                    composition: Composition::from_seed(0),
                    art_colors: [0; 3],
                    light: false,
                },
            });
        }
        assert!(pending.release_nebbia && pending.release_stage);
        assert_eq!(pending.frame.as_ref().map(|frame| frame.generation), Some(2));
        pending.release(true, true);
        assert!(pending.frame.is_none());
    }

    #[test]
    fn classic_gradient_is_opaque_and_uses_the_track_palette() {
        let composition = Composition::from_seed(21);
        let art = [0x224466, 0x885544, 0xd4a860];
        let frame = bake_gradient(composition, art, false, 64, 36);
        assert_eq!(frame.len(), 64 * 36 * 4);
        assert!(frame.chunks_exact(4).all(|p| p[3] == 255));
        assert_ne!(frame, bake_gradient(composition, art, true, 64, 36));
        assert_ne!(frame, bake_gradient(composition, [0x777777; 3], false, 64, 36));
    }

    #[test]
    fn shading_preserves_grayscale_and_cover_hue() {
        for lightness in [0.14, 0.48, 0.90] {
            let gray = Rgba::from(tint(0x808080, lightness, 1.0));
            assert_eq!(gray.r, gray.g);
            assert_eq!(gray.g, gray.b);
            let cover: Hsla = rgb(0xbc502a).into();
            let shaded = tint(0xbc502a, lightness, 1.0);
            assert_eq!(shaded.h, cover.h);
        }
    }

    #[test]
    fn tracks_sharing_grayscale_art_keep_distinct_compositions() {
        let first = 0x0101_6050_4030;
        let second = 0x0000_9070_4120;
        let a = Composition::from_seed(first);
        let b = Composition::from_seed(second);
        assert_ne!(a.phase, b.phase);
        assert_ne!(a.reach, b.reach);
    }

    #[test]
    fn handwriting_frame_must_match_lyrics_time_and_stroke_epoch() {
        let make = || Arc::new(crate::lyrics_page::LoadedLyrics { lines: vec![], word_timed: false });
        let lyrics = make();
        let other = make();
        let stamp = InkFrame {
            lyrics: Arc::downgrade(&lyrics),
            time: 2.5,
            epoch: crate::nebbia_ink::strokes_epoch(),
        };
        assert!(!stamp.matches(&other, 2.5));
        assert!(!stamp.matches(&lyrics, 10.0));
        assert!(!StageBackdropCache::default().ink_ready(&lyrics, 2.5));
        assert_eq!(Arc::strong_count(&lyrics), 1);
    }

    #[test]
    fn stage_contrast_follows_the_scene_when_the_outer_theme_changes() {
        use StageBackdropMode::*;
        for light in [true, false] {
            assert!(NebbiaNight.uses_dark_paper(light));
            assert!(Midnight.uses_dark_paper(light));
            assert!(!Newsprint.uses_dark_paper(light));
            assert!(Aqua.uses_dark_paper(light));
            assert_eq!(Gradient.uses_dark_paper(light), !light);
        }
    }

    #[test]
    fn kinetic_modes_preserve_contrast_for_white_or_black_covers() {
        for tint in [0xffffff, 0x000000, 0x00ff66] {
            for mode in StageBackdropMode::ALL.into_iter().filter(|m| m.is_kinetic()) {
                let paper = type_paper(mode, tint, 120, 72);
                for pixel in paper.chunks_exact(4) {
                    assert_eq!(pixel[3], 255);
                    if matches!(mode,StageBackdropMode::Garden | StageBackdropMode::Travertine) {
                        // Pigmented edges frame a light reading area (tested in pigment).
                        continue;
                    }
                    if mode == StageBackdropMode::Newsprint {
                        assert!(pixel[..3].iter().all(|&c| c > 200));
                    } else {
                        assert!(pixel[..3].iter().all(|&c| c < 100));
                    }
                }
            }
        }
    }

    #[test]
    fn fallback_mad_palette_is_only_for_missing_covers() {
        use crate::lyrics_page::LyricStyle::{Album, Mad};
        let mut stage = StageBackdropCache::default();
        assert_eq!(stage.album_colors(Mad)[0], 0xd2fb21);
        assert_ne!(stage.album_colors(Mad),stage.album_colors(Album));
        stage.last_cover_key = 37;
        stage.palette6=[0x181818;6];
        assert_eq!(stage.album_colors(Mad),stage.palette6);
        assert_eq!(stage.album_colors(Mad),stage.album_colors(Album));
        stage.last_cover_key = 0;
        assert_eq!(stage.album_colors(Mad)[0],0xd2fb21);
    }

    #[test]
    fn missing_art_never_reuses_the_outgoing_sleeve_for_type_scenes() {
        use crate::lyrics_page::LyricStyle::{Journal, Orbit};
        let mut stage = StageBackdropCache::default();
        let defaults = [stage.album_colors(Orbit), stage.album_colors(Journal)];
        assert_ne!(defaults[0], defaults[1]);
        // Both a pending load and an absent cover have a zero key. At this
        // point the UI may have cached a triplet from its ongoing crossfade.
        stage.palette6 = [0xab0011, 0x987654, 0x0011ff, 0xab0011, 0x987654, 0x0011ff];
        assert_eq!([stage.album_colors(Orbit), stage.album_colors(Journal)], defaults);
        stage.last_cover_key = 42;
        stage.palette6 = [0x202020, 0xaaaaaa, 0x080808, 0x474747, 0xfafafa, 0x939393];
        for style in [Orbit, Journal] {
            assert_eq!(stage.album_colors(style), stage.palette6);
        }
        stage.last_cover_key = 0;
        assert_eq!([stage.album_colors(Orbit), stage.album_colors(Journal)], defaults);
    }

    #[test]
    fn stage_backdrop_modes_roundtrip() {
        assert_eq!(StageBackdropMode::ALL.len(), 17);
        assert_eq!(StageBackdropMode::from_id("monet"), StageBackdropMode::Latent);
        assert_eq!(StageBackdropMode::CinemaBokeh.id(), "cinema-bokeh");
        assert_eq!(StageBackdropMode::LiquidChrome.id(), "liquid-chrome");
        for mode in StageBackdropMode::ALL {
            assert_eq!(StageBackdropMode::from_id(mode.id()), mode);
            assert!(!mode.name_zh().is_empty());
        }
    }

    #[test]
    fn portable_stage_uses_gradient_when_cinematic_shaders_are_unavailable() {
        for mode in StageBackdropMode::ALL {
            assert_eq!(mode.for_renderer(true), mode);
            let portable = mode.for_renderer(false);
            if matches!(mode, StageBackdropMode::CinemaBokeh | StageBackdropMode::LiquidChrome) {
                assert_eq!(portable, StageBackdropMode::Gradient);
            } else {
                assert_eq!(portable, mode);
            }
            assert_eq!(portable.for_renderer(false), portable);
        }
    }

    #[test]
    fn audio_envelope_separates_playing_and_pause_breathing() {
        let mut env = AudioEnvelope::default();
        let active = env.step(&[0.0; 128], false, false, 0.5, 0.016);
        assert!(active);
        assert!(env.power > 0.0);

        let samples: Vec<f32> = (0..256).map(|i| (i as f32 * 0.08).sin() * 0.7).collect();
        let mut playing_env = AudioEnvelope::default();
        assert!(playing_env.step(&samples, true, false, 0.5, 0.1));
        assert!(playing_env.bass > 0.0);
    }

    #[test]
    fn tpdf_dither_is_bounded_and_mix_vec4_interpolates_continuously() {
        for y in 0..16 {
            for x in 0..16 {
                let d = tpdf_dither(x, y);
                assert!(d.is_finite() && d.abs() <= 1.2 / 255.0, "dither out of range: {d}");
            }
        }
        let a = [0.0, 0.2, 0.4, 1.0];
        let b = [1.0, 0.8, 0.6, 1.0];
        assert_eq!(mix_vec4(a, b, 0.0), a);
        assert_eq!(mix_vec4(a, b, 1.0), b);
        let mid = mix_vec4(a, b, 0.5);
        assert!((mid[0] - 0.5).abs() < 1e-6 && (mid[1] - 0.5).abs() < 1e-6 && (mid[2] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn downsample_rgba_for_blur_preserves_aspect_and_opacity() {
        let src = vec![120u8; 1280 * 720 * 4];
        let (bw, bh, out) = downsample_rgba_for_blur(&src, 1280, 720, BLUR_FEED_MAX_W);
        assert_eq!(bw, BLUR_FEED_MAX_W);
        assert_eq!(bh, 270);
        assert_eq!(out.len(), (bw * bh * 4) as usize);
        assert!(out.chunks_exact(4).all(|p| p == [120, 120, 120, 255]));
    }
}

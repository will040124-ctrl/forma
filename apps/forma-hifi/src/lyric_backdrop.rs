//! Track-specific lighting and GPU/baked backdrop engine for the lyric stage.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use forma_gpu::{
    CinemaBokehUniforms, FlutedGlassUniforms, GpuBackdrop, LatentUniforms, LiquidChromeUniforms,
    NebbiaCover, NebbiaMode, NebbiaSettings,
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
    MonetPoster,
    FlutedGlass,
    Gradient,
}

impl StageBackdropMode {
    pub const ALL: [Self; 9] = [
        Self::Latent,
        Self::LatentDither,
        Self::CinemaBokeh,
        Self::LiquidChrome,
        Self::NebbiaCover,
        Self::NebbiaNight,
        Self::MonetPoster,
        Self::FlutedGlass,
        Self::Gradient,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Latent => "latent",
            Self::LatentDither => "latent-dither",
            Self::CinemaBokeh => "cinema-bokeh",
            Self::LiquidChrome => "liquid-chrome",
            Self::NebbiaCover => "nebbia-cover",
            Self::NebbiaNight => "nebbia-night",
            Self::MonetPoster => "monet",
            Self::FlutedGlass => "fluted-glass",
            Self::Gradient => "gradient",
        }
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            Self::Latent => "隐现流体",
            Self::LatentDither => "隐现抖动",
            Self::CinemaBokeh => "胶片暗房",
            Self::LiquidChrome => "液态铬光",
            Self::NebbiaCover => "雾笺·封面",
            Self::NebbiaNight => "雾笺·雨夜",
            Self::MonetPoster => "莫奈水彩",
            Self::FlutedGlass => "长虹玻璃",
            Self::Gradient => "经典渐变",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|mode| mode.id() == id)
            .unwrap_or_default()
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

/// Manages offscreen GPU/baked `RenderImage` caching, smooth crossfades, and cleanup for `AppState`.
pub struct StageBackdropCache {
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
    cover_rgba: Option<(u32, u32, Vec<u8>)>,
    rain_time: f32,
    recovery: f32,
    mesh_time: f32,
    dither_time: f32,
}

impl Default for StageBackdropCache {
    fn default() -> Self {
        Self {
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
            cover_rgba: None,
            rain_time: 0.0,
            recovery: 8.0,
            mesh_time: 0.0,
            dither_time: 0.0,
        }
    }
}

const DYNAMIC_BACKDROP_W: u32 = 960;
const DYNAMIC_BACKDROP_H: u32 = 540;
const FLUTED_BACKDROP_W: u32 = 1280;
const FLUTED_BACKDROP_H: u32 = 720;
const MONET_BACKDROP_W: u32 = 1024;
const MONET_BACKDROP_H: u32 = 576;
const GRADIENT_BACKDROP_W: u32 = 960;
const GRADIENT_BACKDROP_H: u32 = 540;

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

/// CPU Monet watercolor poster baker (`out_w × out_h` RGBA8).
pub fn bake_monet_poster(
    cover_rgba: Option<(&[u8], u32, u32)>,
    art3: [u32; 3],
    pal6: [u32; 6],
    light: bool,
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let bg_hex = if light { 0xf5f3ec } else { 0x0e1218 };
    let wash_hex = pal6[0];
    let accent_hex = pal6[2];
    let counter_hex = pal6[4];
    let base_img = if let Some((rgba, cw, ch)) = cover_rgba
        && let Some(src) =
            image::RgbaImage::from_raw(cw, ch, rgba[..(cw * ch * 4) as usize].to_vec())
    {
        let resized =
            image::imageops::resize(&src, out_w, out_h, image::imageops::FilterType::CatmullRom);
        let sigma = (out_w as f32 / 64.0).clamp(6.0, 18.0);
        image::imageops::fast_blur(&resized, sigma)
    } else {
        let mut fallback = image::RgbaImage::new(out_w, out_h);
        let c0 = hex_to_raw_vec4(art3[0], 1.0);
        let c1 = hex_to_raw_vec4(art3[1], 1.0);
        let c2 = hex_to_raw_vec4(art3[2], 1.0);
        for y in 0..out_h {
            let fy = y as f32 / out_h.max(1) as f32;
            for x in 0..out_w {
                let fx = x as f32 / out_w.max(1) as f32;
                let t = (fx * 0.55 + fy * 0.45).clamp(0.0, 1.0);
                let mid = (1.0 - ((fx - 0.5).powi(2) + (fy - 0.45).powi(2)).sqrt() * 1.4).clamp(0.0, 1.0);
                let p = fallback.get_pixel_mut(x, y);
                let mix = |a: f32, b: f32, c: f32| {
                    let base = a * (1.0 - t) + c * t;
                    ((base * (1.0 - mid * 0.35) + b * (mid * 0.35)) * 255.0).clamp(0.0, 255.0) as u8
                };
                p.0 = [mix(c0[0], c1[0], c2[0]), mix(c0[1], c1[1], c2[1]), mix(c0[2], c1[2], c2[2]), 255];
            }
        }
        fallback
    };

    let bg = hex_to_raw_vec4(bg_hex, 1.0);
    let wash = hex_to_vec4(wash_hex, light, 1.0);
    let accent = hex_to_vec4(accent_hex, light, 1.0);
    let counter = hex_to_vec4(counter_hex, light, 1.0);
    let mut out = base_img.into_raw();

    for y in 0..out_h {
        let fy = (y as f32 + 0.5) / out_h.max(1) as f32;
        for x in 0..out_w {
            let fx = (x as f32 + 0.5) / out_w.max(1) as f32;
            let idx = ((y * out_w + x) * 4) as usize;
            let mut r = f32::from(out[idx]) / 255.0;
            let mut g = f32::from(out[idx + 1]) / 255.0;
            let mut b = f32::from(out[idx + 2]) / 255.0;

            // Gentle saturation boost + watercolor luminance tint.
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            r = (lum + (r - lum) * 1.18).clamp(0.0, 1.0);
            g = (lum + (g - lum) * 1.18).clamp(0.0, 1.0);
            b = (lum + (b - lum) * 1.18).clamp(0.0, 1.0);

            let wash_mix = if light { 0.30 } else { 0.25 };
            r = r * (1.0 - wash_mix) + wash[0] * wash_mix;
            g = g * (1.0 - wash_mix) + wash[1] * wash_mix;
            b = b * (1.0 - wash_mix) + wash[2] * wash_mix;

            // Dual atmospheric watercolor blooms for balanced organic depth.
            let d1 = (((fx - 0.22) * 1.25).powi(2) + (fy - 0.32).powi(2)).sqrt();
            let glow1 = (1.0 - d1 / 0.62).clamp(0.0, 1.0).powi(2) * 0.24;
            let d2 = (((fx - 0.80) * 1.25).powi(2) + (fy - 0.72).powi(2)).sqrt();
            let glow2 = (1.0 - d2 / 0.68).clamp(0.0, 1.0).powi(2) * 0.18;
            r = r * (1.0 - glow1) + accent[0] * glow1;
            g = g * (1.0 - glow1) + accent[1] * glow1;
            b = b * (1.0 - glow1) + accent[2] * glow1;
            r = r * (1.0 - glow2) + counter[0] * glow2;
            g = g * (1.0 - glow2) + counter[1] * glow2;
            b = b * (1.0 - glow2) + counter[2] * glow2;

            // Fine watercolor paper fiber tooth + readability veil + TPDF anti-banding.
            let tooth = (ign_noise(x as f32 * 0.5, y as f32 * 0.5) - 0.5) * 0.016
                + (ign_noise(x as f32 * 0.18 + 11.0, y as f32 * 0.75) - 0.5) * 0.010;
            let read_veil = if light {
                0.50 + fx * 0.14
            } else {
                0.42 + fx * 0.16
            };
            let dither = tpdf_dither(x, y);
            r = (r * (1.0 - read_veil) + bg[0] * read_veil + tooth + dither).clamp(0.0, 1.0);
            g = (g * (1.0 - read_veil) + bg[1] * read_veil + tooth + dither).clamp(0.0, 1.0);
            b = (b * (1.0 - read_veil) + bg[2] * read_veil + tooth + dither).clamp(0.0, 1.0);

            out[idx] = (r * 255.0).round() as u8;
            out[idx + 1] = (g * 255.0).round() as u8;
            out[idx + 2] = (b * 255.0).round() as u8;
            out[idx + 3] = 255;
        }
    }
    out
}

impl StageBackdropCache {
    pub fn step_time(&mut self, env: AudioEnvelope, playing: bool, reduced: bool, dt: f32) {
        if reduced {
            return;
        }
        let dt = dt.clamp(0.0, 0.05);
        self.rain_time += dt;
        let speed_mul = if playing {
            1.0 + env.power * 0.85 + env.onset * 0.65
        } else {
            0.16 + env.power * 0.45
        };
        self.mesh_time = (self.mesh_time + dt * 0.36 * speed_mul) % 10000.0;
        self.dither_time = (self.dither_time + dt * (0.28 + env.bass * 0.55)) % 10000.0;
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

    fn begin_crossfade(&mut self, reduced: bool, window: &mut Window) {
        if reduced {
            if let Some(old) = self.prev_image.take() {
                let _ = window.drop_image(old);
            }
            self.crossfade.jump_to(1.0);
            return;
        }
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

    fn replace_rgba(&mut self, rgba: &[u8], width: u32, height: u32, window: &mut Window) {
        static NEXT_STAMP: AtomicU64 = AtomicU64::new(1);
        let Some(image) = crate::visual::rgba_to_render_image(rgba, width, height) else {
            return;
        };
        self.replace_image(Some(image), window);
        let stamp = NEXT_STAMP.fetch_add(1, Ordering::Relaxed);
        if let Some(frame) =
            GpuBackdrop::shared().and_then(|gpu| gpu.blur_rgba(rgba, width, height, stamp))
        {
            self.feed.update(frame, window);
        } else {
            self.feed.clear(window);
        }
    }

    pub fn frame(&self) -> Option<&GlassBackdropFrame> {
        self.feed.frame()
    }

    pub fn clear(&mut self, window: &mut Window) {
        self.replace_image(None, window);
        if let Some(old) = self.prev_image.take() {
            let _ = window.drop_image(old);
        }
        self.crossfade.jump_to(1.0);
        self.feed.clear(window);
        self.last_mode = None;
        self.last_gpu_frame = None;
    }

    /// Read-only preview of the already-rendered stage backdrop (plus active
    /// crossfade) for secondary surfaces such as the Hub Play card, avoiding
    /// duplicate GPU dispatches or cache thrashing.
    pub fn render_cached_layer(&self, radius: Pixels) -> Option<AnyElement> {
        self.compose_layers(radius)
    }

    fn compose_layers(&self, radius: Pixels) -> Option<AnyElement> {
        let current = self.image.clone();
        let prev = self.prev_image.clone();
        if current.is_none() && prev.is_none() {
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
        if let Some(prev_img) = prev.filter(|_| current.is_none() || mix < 0.999) {
            container = container.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(paint_layer(prev_img)),
            );
        }
        if let Some(img) = current {
            let layer = div().absolute().inset_0().child(paint_layer(img));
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

    fn stage_palette(&self, now: Instant, reduced: bool) -> [u32; 6] {
        let Some(start) = self.palette_started.filter(|_| !reduced) else {
            return self.palette6;
        };
        let mix = (now.duration_since(start).as_secs_f32() / 0.9).min(1.0);
        std::array::from_fn(|i| {
            crate::visual::blend_oklch(self.palette_from[i], self.palette6[i], mix)
        })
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
        window: &mut Window,
    ) -> AnyElement {
        let immersive_mix = immersive_mix.clamp(0.0, 1.0);
        let ckey = cover_key(cover);
        let theme_changed = self.last_mode.is_some() && self.last_light != light;
        let song_or_theme_changed =
            self.last_song != song_id || self.last_light != light || self.last_cover_key != ckey;
        let mode_changed = self.last_mode != Some(mode);
        let mix_moved = (immersive_mix - self.last_immersive_mix).abs() > 0.002;
        let now = Instant::now();

        if song_or_theme_changed {
            let raw = cover.and_then(|img| crate::visual::render_image_to_rgba(img));
            let extracted = raw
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
            self.cover_rgba = raw.and_then(|(w, h, rgba)| {
                let scale = (512.0 / w.max(h) as f32).min(1.0);
                let image = image::RgbaImage::from_raw(w, h, rgba)?;
                let w = (w as f32 * scale).round().max(1.0) as u32;
                let h = (h as f32 * scale).round().max(1.0) as u32;
                let resized =
                    image::imageops::resize(&image, w, h, image::imageops::FilterType::CatmullRom);
                Some((w, h, resized.into_raw()))
            });
            self.last_song = song_id;
            self.last_light = light;
            self.last_cover_key = ckey;
        }
        let static_mode = matches!(
            mode,
            StageBackdropMode::FlutedGlass | StageBackdropMode::MonetPoster | StageBackdropMode::Gradient
        );
        if (mode_changed && self.last_mode.is_some())
            || theme_changed
            || (static_mode && song_or_theme_changed && self.last_mode.is_some())
        {
            self.begin_crossfade(reduced, window);
        }
        self.last_mode = Some(mode);
        self.last_immersive_mix = immersive_mix;

        match mode {
            StageBackdropMode::Gradient => {
                if self.image.is_none() || mode_changed || song_or_theme_changed {
                    let frame = bake_gradient(
                        composition,
                        art_colors,
                        light,
                        GRADIENT_BACKDROP_W,
                        GRADIENT_BACKDROP_H,
                    );
                    self.replace_rgba(&frame, GRADIENT_BACKDROP_W, GRADIENT_BACKDROP_H, window);
                }
            }
            StageBackdropMode::Latent | StageBackdropMode::LatentDither => {
                let show_dither = mode == StageBackdropMode::LatentDither;
                let interval_ms = if mix_moved { 22 } else { 33 };
                let should_update = self.image.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || (!reduced
                        && self
                            .last_gpu_frame
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms)));
                if should_update {
                    if let Some(gpu) = GpuBackdrop::shared() {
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
                            resolution: [DYNAMIC_BACKDROP_W as f32, DYNAMIC_BACKDROP_H as f32],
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
                        if let Some(rgba) =
                            gpu.render_latent(DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, &uniforms)
                        {
                            self.replace_rgba(&rgba, DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, window);
                            self.last_gpu_frame = Some(now);
                        }
                    }
                }
            }
            StageBackdropMode::CinemaBokeh => {
                let interval_ms = if mix_moved { 22 } else { 33 };
                let should_update = self.image.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || (!reduced
                        && self
                            .last_gpu_frame
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms)));
                if should_update
                    && let Some(gpu) = GpuBackdrop::shared()
                {
                    let bg_hex = if light { 0xf7f4ec } else { 0x0a0c10 };
                    let colors = self.stage_palette(now, reduced);
                    let palette = colors.map(|color| hex_to_vec4(color, light, 1.0));
                    let normal_overlay = if light { 0.28 } else { 0.22 };
                    let immersive_overlay = if light { 0.14 } else { 0.10 };
                    let uniforms = CinemaBokehUniforms {
                        resolution: [DYNAMIC_BACKDROP_W as f32, DYNAMIC_BACKDROP_H as f32],
                        time: self.rain_time,
                        bass: env.bass,
                        onset: env.onset,
                        vocal: env.vocal,
                        light_mode: if light { 1.0 } else { 0.0 },
                        overlay: mix_value(normal_overlay, immersive_overlay, immersive_mix),
                        overlay_color: hex_to_raw_vec4(bg_hex, 1.0),
                        palette,
                    };
                    if let Some(rgba) =
                        gpu.render_cinema_bokeh(DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, &uniforms)
                    {
                        self.replace_rgba(&rgba, DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, window);
                        self.last_gpu_frame = Some(now);
                    }
                }
            }
            StageBackdropMode::LiquidChrome => {
                let interval_ms = if mix_moved { 22 } else { 33 };
                let should_update = self.image.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || (!reduced
                        && self
                            .last_gpu_frame
                            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(interval_ms)));
                if should_update
                    && let Some(gpu) = GpuBackdrop::shared()
                {
                    let bg_hex = if light { 0xf6f6f3 } else { 0x090b10 };
                    let colors = self.stage_palette(now, reduced);
                    let palette = colors.map(|color| hex_to_vec4(color, light, 1.0));
                    let normal_overlay = if light { 0.30 } else { 0.22 };
                    let immersive_overlay = if light { 0.14 } else { 0.10 };
                    let uniforms = LiquidChromeUniforms {
                        resolution: [DYNAMIC_BACKDROP_W as f32, DYNAMIC_BACKDROP_H as f32],
                        time: self.mesh_time * 1.45,
                        bass: env.bass,
                        mid: env.mid,
                        vocal: env.vocal,
                        light_mode: if light { 1.0 } else { 0.0 },
                        overlay: mix_value(normal_overlay, immersive_overlay, immersive_mix),
                        overlay_color: hex_to_raw_vec4(bg_hex, 1.0),
                        palette,
                    };
                    if let Some(rgba) =
                        gpu.render_liquid_chrome(DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, &uniforms)
                    {
                        self.replace_rgba(&rgba, DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, window);
                        self.last_gpu_frame = Some(now);
                    }
                }
            }
            StageBackdropMode::NebbiaCover | StageBackdropMode::NebbiaNight => {
                let elapsed = self
                    .last_gpu_frame
                    .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(33));
                if (self.image.is_none()
                    || mode_changed
                    || song_or_theme_changed
                    || self.last_gpu_frame.is_none()
                    || (!reduced && elapsed))
                    && let Some(gpu) = GpuBackdrop::shared()
                {
                    let cover = self
                        .cover_rgba
                        .as_ref()
                        .map(|(width, height, rgba)| NebbiaCover {
                            width: *width,
                            height: *height,
                            rgba,
                            stamp: song_id ^ (ckey as u64).rotate_left(23),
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
                    if let Some(rgba) =
                        gpu.render_nebbia(DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, settings, cover)
                    {
                        self.replace_rgba(&rgba, DYNAMIC_BACKDROP_W, DYNAMIC_BACKDROP_H, window);
                        self.last_gpu_frame = Some(now);
                    }
                }
            }
            StageBackdropMode::FlutedGlass => {
                if self.image.is_none() || mode_changed || song_or_theme_changed {
                    let baked = cover
                        .and_then(|img| crate::visual::render_image_to_rgba(img))
                        .and_then(|(cw, ch, rgba)| {
                            let gpu = GpuBackdrop::shared()?;
                            let bg_hex = if light { 0xfaf9f5 } else { 0x0b0e14 };
                            let u = FlutedGlassUniforms {
                                out_size: [FLUTED_BACKDROP_W as f32, FLUTED_BACKDROP_H as f32],
                                cover_size: [cw as f32, ch as f32],
                                ridges: 36.0,
                                distortion: 0.48,
                                blur_radius: 0.022,
                                overlay: if light { 0.50 } else { 0.42 },
                                grain: 0.026,
                                light_mode: if light { 1.0 } else { 0.0 },
                                _pad0: 0.0,
                                _pad1: 0.0,
                                overlay_color: hex_to_raw_vec4(bg_hex, 1.0),
                            };
                            gpu.render_fluted_glass(
                                &rgba,
                                cw,
                                ch,
                                FLUTED_BACKDROP_W,
                                FLUTED_BACKDROP_H,
                                &u,
                            )
                        });
                    if let Some(rgba) = baked {
                        self.replace_rgba(&rgba, FLUTED_BACKDROP_W, FLUTED_BACKDROP_H, window);
                    } else if self.image.is_none() {
                        // Graceful high-res gradient fallback when no cover is available yet.
                        let frame = bake_gradient(
                            composition,
                            art_colors,
                            light,
                            GRADIENT_BACKDROP_W,
                            GRADIENT_BACKDROP_H,
                        );
                        self.replace_rgba(&frame, GRADIENT_BACKDROP_W, GRADIENT_BACKDROP_H, window);
                    }
                }
            }
            StageBackdropMode::MonetPoster => {
                if self.image.is_none() || mode_changed || song_or_theme_changed {
                    let raw = cover.and_then(|img| crate::visual::render_image_to_rgba(img));
                    let rgba = bake_monet_poster(
                        raw.as_ref().map(|(w, h, buf)| (buf.as_slice(), *w, *h)),
                        art_colors,
                        self.palette6,
                        light,
                        MONET_BACKDROP_W,
                        MONET_BACKDROP_H,
                    );
                    self.replace_rgba(&rgba, MONET_BACKDROP_W, MONET_BACKDROP_H, window);
                }
            }
        }

        if let Some(layers) = self.compose_layers(radius) {
            return layers;
        }

        // Graceful fallback when GPU adapter is unavailable or cover is still decoding.
        stage(composition, art_colors, light, if static_mode { 0.0 } else { flow_t },
            if static_mode { 0.0 } else { env.bass }, radius).into_any_element()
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
    fn stage_backdrop_modes_roundtrip_and_bake_monet() {
        assert_eq!(StageBackdropMode::ALL.len(), 9);
        assert_eq!(StageBackdropMode::CinemaBokeh.id(), "cinema-bokeh");
        assert_eq!(StageBackdropMode::LiquidChrome.id(), "liquid-chrome");
        for mode in StageBackdropMode::ALL {
            assert_eq!(StageBackdropMode::from_id(mode.id()), mode);
            assert!(!mode.name_zh().is_empty());
        }
        let poster = bake_monet_poster(
            None,
            [0x224466, 0x885544, 0xd4a860],
            [0x224466, 0x885544, 0xd4a860, 0x445577, 0x112233, 0xaabbcc],
            false,
            64,
            36,
        );
        assert_eq!(poster.len(), 64 * 36 * 4);
        assert!(poster.chunks_exact(4).all(|p| p[3] == 255));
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
}

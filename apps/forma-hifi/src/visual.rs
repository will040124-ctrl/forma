//! Spectrum analyser element + peak hold + cover raster conversion.

use std::sync::Arc;

use gpui::{
    App, Bounds, Element, GlobalElementId, InspectorElementId, LayoutId, PathBuilder, Pixels,
    RenderImage, Style, Window, point, px, rgba,
};

pub const BANDS: usize = 48;

pub struct Spectrum {
    width: f32,
    height: f32,
    bands: Vec<f32>,
    peaks: Vec<f32>,
    bar_color: u32,
    peak_color: u32,
    grid_color: u32,
    active: bool,
}

impl Spectrum {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            bands: vec![0.0; BANDS],
            peaks: vec![0.0; BANDS],
            bar_color: 0x8a919bff,
            peak_color: 0xf4f2ecff,
            grid_color: 0x252a32ff,
            active: false,
        }
    }

    pub fn colors(mut self, bar: u32, peak: u32, grid: u32) -> Self {
        self.bar_color = bar;
        self.peak_color = peak;
        self.grid_color = grid;
        self
    }

    pub fn data(mut self, bands: Vec<f32>, peaks: Vec<f32>, active: bool) -> Self {
        self.bands = bands;
        self.peaks = peaks;
        self.active = active;
        self
    }
}

impl Element for Spectrum {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size = gpui::Size { width: px(self.width).into(), height: px(self.height).into() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let ox = f32::from(bounds.origin.x);
        let oy = f32::from(bounds.origin.y);
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        let floor = oy + h;

        let mut grid = PathBuilder::fill();
        for db in [-12.0_f32, -24.0, -36.0] {
            let ratio = 1.0 - (db / -48.0);
            let y = floor - h * ratio;
            grid.add_polygon(
                &[
                    point(px(ox), px(y)),
                    point(px(ox + w), px(y)),
                    point(px(ox + w), px(y + 0.5)),
                    point(px(ox), px(y + 0.5)),
                ],
                true,
            );
        }
        window.paint_path(grid.build().unwrap(), rgba(self.grid_color));

        let count = self.bands.len().max(1);
        let slot = w / count as f32;
        let bar_w = (slot - 2.0).max(1.0);
        let mut bars = PathBuilder::fill();
        let mut caps = PathBuilder::fill();
        for i in 0..count {
            let x = ox + slot * i as f32 + 1.0;
            let level = self.bands[i].clamp(0.0, 1.0);
            let bar_h = if self.active { h * level } else { 1.0 };
            if bar_h > 0.5 {
                bars.add_polygon(
                    &[
                        point(px(x), px(floor - bar_h)),
                        point(px(x + bar_w), px(floor - bar_h)),
                        point(px(x + bar_w), px(floor)),
                        point(px(x), px(floor)),
                    ],
                    true,
                );
            }
            let peak = self.peaks.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            if self.active && peak > 0.01 {
                let py = floor - h * peak;
                caps.add_polygon(
                    &[
                        point(px(x), px(py - 1.5)),
                        point(px(x + bar_w), px(py - 1.5)),
                        point(px(x + bar_w), px(py)),
                        point(px(x), px(py)),
                    ],
                    true,
                );
            }
        }
        window.paint_path(bars.build().unwrap(), rgba(self.bar_color));
        window.paint_path(caps.build().unwrap(), rgba(self.peak_color));
    }
}


/// Fast attack, slow release peak envelope.
pub struct PeakHold {
    peaks: Vec<f32>,
}

impl PeakHold {
    pub fn new(bands: usize) -> Self {
        Self { peaks: vec![0.0; bands] }
    }

    pub fn values(&self) -> &[f32] {
        &self.peaks
    }

    pub fn step(&mut self, bands: &[f32], dt: f32) -> &[f32] {
        if self.peaks.len() != bands.len() {
            self.peaks = vec![0.0; bands.len()];
        }
        let decay = (-dt * 1.6).exp();
        for (peak, &level) in self.peaks.iter_mut().zip(bands) {
            if level > *peak {
                *peak = level;
            } else {
                *peak *= decay;
            }
        }
        &self.peaks
    }
}

pub fn cover_image(cover: &forma_library::Cover) -> Arc<RenderImage> {
    let buffer = image::RgbaImage::from_raw(cover.width, cover.height, cover.rgba.to_vec())
        .expect("cover size mismatch");
    render_cover(buffer)
}

fn render_cover(mut image: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in image.as_mut().chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let frame = image::Frame::new(image);
    let frames: smallvec::SmallVec<[image::Frame; 1]> = vec![frame].into();
    Arc::new(RenderImage::new(frames))
}

/// Decode a cached cover file (NetEase) into a GPUI image.
pub fn load_cover_file(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let bytes = std::fs::read(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(render_cover(image))
}

const BACKDROP_EDGE: u32 = 2560;
const ANIMATED_BACKDROP_EDGE: u32 = 1280;
const ANIMATED_FRAME_LIMIT: usize = 96;
const ANIMATED_BYTE_BUDGET: usize = 64 * 1024 * 1024;

/// Decode a backdrop. Animated GIF/APNG keeps its frames and per-frame delay so
/// the image element drives playback; other formats become a single frame.
pub fn load_backdrop_file(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let bytes = std::fs::read(path).ok()?;
    load_backdrop_bytes(&bytes)
}

pub fn load_backdrop_bytes(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    use image::{AnimationDecoder, ImageDecoder};
    use std::io::Cursor;

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(160 * 1024 * 1024);

    if bytes.starts_with(b"GIF8") {
        let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
        decoder.set_limits(limits).ok()?;
        return load_animated_backdrop(decoder.into_frames());
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut decoder = image::codecs::png::PngDecoder::new(Cursor::new(bytes)).ok()?;
        decoder.set_limits(limits.clone()).ok()?;
        if decoder.is_apng().ok()? {
            return load_animated_backdrop(decoder.apng().ok()?.into_frames());
        }
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    reader.limits(limits);
    let image = reader.decode().ok()?.into_rgba8();
    Some(render_cover(bound_edge(image, BACKDROP_EDGE)))
}

fn load_animated_backdrop(frames: image::Frames<'_>) -> Option<Arc<RenderImage>> {
    let mut out = smallvec::SmallVec::<[image::Frame; 1]>::new();
    let mut used = 0;
    for frame in frames.take(ANIMATED_FRAME_LIMIT) {
        let frame = frame.ok()?;
        let delay = frame.delay();
        let mut image = bound_edge(frame.into_buffer(), ANIMATED_BACKDROP_EDGE);
        let bytes = image.as_raw().len();
        if used + bytes > ANIMATED_BYTE_BUDGET {
            break;
        }
        used += bytes;
        for pixel in image.as_mut().chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        out.push(image::Frame::from_parts(image, 0, 0, delay));
    }
    (!out.is_empty()).then(|| Arc::new(RenderImage::new(out)))
}

fn bound_edge(image: image::RgbaImage, max: u32) -> image::RgbaImage {
    let (width, height) = image.dimensions();
    let edge = width.max(height);
    if edge <= max {
        return image;
    }
    let scale = max as f32 / edge as f32;
    image::imageops::thumbnail(
        &image,
        ((width as f32 * scale) as u32).max(1),
        ((height as f32 * scale) as u32).max(1),
    )
}

/// Three distinct cover colours by coarse histogram, for per-song washes.
pub fn palette_from_rgba(buf: &[u8], w: u32, h: u32) -> [u32; 3] {
    use std::collections::HashMap;
    let total = (w as usize) * (h as usize);
    if total == 0 || buf.len() < total * 4 {
        return crate::state::NEUTRAL_ART_LIGHT;
    }
    let step = (total / 6000).max(1);
    let mut counts: HashMap<u32, u32> = HashMap::new();
    let mut sampled = 0;
    let mut chromatic = 0;
    let mut rgb_sum = [0u32; 3];
    for pixel in buf[..total * 4].chunks_exact(4).step_by(step) {
        if pixel[3] < 128 {
            continue;
        }
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]];
        sampled += 1;
        if r.max(g).max(b) - r.min(g).min(b) > 12 {
            chromatic += 1;
        }
        rgb_sum[0] += u32::from(r);
        rgb_sum[1] += u32::from(g);
        rgb_sum[2] += u32::from(b);
        let sum = u32::from(r) + u32::from(g) + u32::from(b);
        if (80..=720).contains(&sum) {
            let key = u32::from(r >> 4) << 8 | u32::from(g >> 4) << 4 | u32::from(b >> 4);
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    if sampled == 0 {
        return crate::state::NEUTRAL_ART_LIGHT;
    }
    let monochrome = chromatic * 25 < sampled;
    let gray = |color: u32| {
        let lum = (((color >> 16) & 255) * 54 + ((color >> 8) & 255) * 183 + (color & 255) * 19) / 256;
        lum * 0x010101
    };
    let mut sorted: Vec<(u32, u32)> = counts.into_iter().collect();
    sorted.sort_by_key(|&(color, count)| (std::cmp::Reverse(count), color));
    let mut out: Vec<u32> = Vec::new();
    for (key, count) in sorted {
        if !out.is_empty() && count * 100 < sampled { break; }
        let r = ((key >> 8) & 0xf) * 16 + 8;
        let g = ((key >> 4) & 0xf) * 16 + 8;
        let b = (key & 0xf) * 16 + 8;
        let color = (r << 16) | (g << 8) | b;
        if out.iter().all(|c| {
            let dr = ((c >> 16) & 0xff) as i32 - r as i32;
            let dg = ((c >> 8) & 0xff) as i32 - g as i32;
            let db = (c & 0xff) as i32 - b as i32;
            dr * dr + dg * dg + db * db > 2500
        }) {
            out.push(color);
        }
        if out.len() == 3 {
            break;
        }
    }
    // Sparse palettes reuse their source color. The renderer supplies the
    // difference in lightness between layers.
    let mean = (rgb_sum[0] / sampled) << 16 | (rgb_sum[1] / sampled) << 8 | (rgb_sum[2] / sampled);
    let primary = out.first().copied().unwrap_or(mean);
    let colors = [
        primary,
        out.get(1).copied().unwrap_or(primary),
        out.get(2).copied().unwrap_or(primary),
    ];
    if monochrome { colors.map(gray) } else { colors }

}

#[cfg(test)]
mod palette_tests {
    use super::*;

    #[test]
    fn monochrome_cover_does_not_pick_up_color_noise() {
        let mut pixels = [123, 123, 123, 255].repeat(100);
        pixels[..4].copy_from_slice(&[250, 35, 19, 255]);
        for color in palette_from_rgba(&pixels, 10, 10) {
            assert_eq!(color >> 16, color & 255);
            assert_eq!((color >> 8) & 255, color & 255);
        }
    }

    #[test]
    fn single_color_cover_supplies_all_gradient_stops() {
        let pixels = [202, 38, 24, 255].repeat(9);
        assert_eq!(palette_from_rgba(&pixels, 3, 3), [0xc82818; 3]);
    }
}

pub fn load_cover_file_palette(
    path: &std::path::Path,
) -> Option<(Arc<RenderImage>, [u32; 3])> {
    let bytes = std::fs::read(path).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (w, h) = image.dimensions();
    let palette = palette_from_rgba(image.as_raw(), w, h);
    Some((render_cover(image), palette))
}

pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// Own-scene RGBA for Aether surfaces: the album cover resampled to the slot,
/// or a neutral two-tone ramp when no cover exists.
pub fn cover_scene(cover: Option<&forma_library::Cover>, w: usize, h: usize, base: u32) -> Vec<u8> {
    if let Some(c) = cover {
        if let Some(img) = image::RgbaImage::from_raw(c.width, c.height, c.rgba.to_vec()) {
            let resized = image::imageops::resize(&img, w as u32, h as u32, image::imageops::FilterType::Triangle);
            return resized.into_raw();
        }
    }
    let r = ((base >> 16) & 0xff) as f32;
    let g = ((base >> 8) & 0xff) as f32;
    let b = (base & 0xff) as f32;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let t = (x as f32 / w as f32 + y as f32 / h as f32) * 0.5;
            let i = (y * w + x) * 4;
            out[i] = (r * (0.6 + 0.5 * t)).min(255.0) as u8;
            out[i + 1] = (g * (0.6 + 0.5 * t)).min(255.0) as u8;
            out[i + 2] = (b * (0.6 + 0.5 * t)).min(255.0) as u8;
            out[i + 3] = 255;
        }
    }
    out
}

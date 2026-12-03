//! Aether optical material: screen-space 2D approximation.
//!
//! This is the verified Phase 0/1 path: the background is a real pixel buffer
//! owned by Forma, and every optical effect below is computed from those
//! sampled pixels. It does not sample arbitrary GPUI widget trees; that needs a
//! renderer patch (see docs/phase0-tech-report.md).

use forma_core::color::{linear_to_srgb, srgb_to_linear};
use forma_geometry::Superellipse;

const EXP_LUT_SIZE: usize = 1024;
const EXP_LUT_MAX: f32 = 20.0;

/// `exp(-x)` sampled from a once-built table. Beer–Lambert only needs 8-bit
/// output precision, so a 1024-entry lerped LUT is visually indistinguishable.
fn exp_neg(x: f32) -> f32 {
    use std::sync::OnceLock;
    static LUT: OnceLock<Vec<f32>> = OnceLock::new();
    let lut = LUT.get_or_init(|| {
        (0..=EXP_LUT_SIZE)
            .map(|i| {
                let v = i as f32 / EXP_LUT_SIZE as f32 * EXP_LUT_MAX;
                (-v).exp()
            })
            .collect()
    });
    if x <= 0.0 {
        return 1.0;
    }
    let t = (x / EXP_LUT_MAX * EXP_LUT_SIZE as f32).min(EXP_LUT_SIZE as f32);
    let i = t as usize;
    let f = t - i as f32;
    let a = lut[i];
    let b = lut[(i + 1).min(EXP_LUT_SIZE)];
    a + (b - a) * f
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AetherQuality {
    /// Static transmission color with a cheap geometric mask.
    Lite,
    /// Shared background sampling, local refraction, limited diffusion.
    Standard,
    /// Multi-scale sampling, depth-weighted diffusion and light scattering.
    Ultra,
}

impl AetherQuality {
    fn scale(self) -> f32 {
        match self {
            AetherQuality::Lite => 0.35,
            AetherQuality::Standard => 0.6,
            AetherQuality::Ultra => 1.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AetherQuality::Lite => "Lite",
            AetherQuality::Standard => "Standard",
            AetherQuality::Ultra => "Ultra",
        }
    }
}

/// Material parameters. All values are normalized `0..=1` unless noted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AetherParams {
    /// How much of the sampled background passes through.
    pub transmission: f32,
    /// Refraction strength, mapped to a bounded pixel displacement.
    pub refraction: f32,
    /// Diffusion (multi-scale light spreading).
    pub diffusion: f32,
    /// Absorption strength, Beer–Lambert style.
    pub absorption: f32,
    /// Weight of far-field diffusion.
    pub optical_depth: f32,
    /// Soft in-material light scattering.
    pub light_scattering: f32,
    /// Linear RGB transmittance tint.
    pub tint: [f32; 3],
    /// Background light position in normalized surface coordinates.
    pub light_position: [f32; 2],
}

impl Default for AetherParams {
    fn default() -> Self {
        Self {
            transmission: 0.85,
            refraction: 0.12,
            diffusion: 0.24,
            absorption: 0.08,
            optical_depth: 0.4,
            light_scattering: 0.18,
            tint: [0.88, 0.93, 1.0],
            light_position: [0.32, 0.24],
        }
    }
}

impl AetherParams {
    pub fn clamped(mut self) -> Self {
        for v in [
            &mut self.transmission,
            &mut self.refraction,
            &mut self.diffusion,
            &mut self.absorption,
            &mut self.optical_depth,
            &mut self.light_scattering,
        ] {
            *v = v.clamp(0.0, 1.0);
        }
        for c in &mut self.tint {
            *c = c.clamp(0.0, 1.0);
        }
        self.light_position[0] = self.light_position[0].clamp(0.0, 1.0);
        self.light_position[1] = self.light_position[1].clamp(0.0, 1.0);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AetherPreset {
    Clear,
    Nebula,
    Void,
    Lumen,
    Orbit,
}

impl AetherPreset {
    pub fn all() -> [AetherPreset; 5] {
        [
            AetherPreset::Clear,
            AetherPreset::Nebula,
            AetherPreset::Void,
            AetherPreset::Lumen,
            AetherPreset::Orbit,
        ]
    }

    pub fn name_zh(self) -> &'static str {
        match self {
            AetherPreset::Clear => "澄澈",
            AetherPreset::Nebula => "星云",
            AetherPreset::Void => "虚空",
            AetherPreset::Lumen => "流明",
            AetherPreset::Orbit => "轨道",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AetherPreset::Clear => "Aether Clear",
            AetherPreset::Nebula => "Aether Nebula",
            AetherPreset::Void => "Aether Void",
            AetherPreset::Lumen => "Aether Lumen",
            AetherPreset::Orbit => "Aether Orbit",
        }
    }

    pub fn params(self) -> AetherParams {
        match self {
            AetherPreset::Clear => AetherParams {
                transmission: 0.94,
                refraction: 0.07,
                diffusion: 0.08,
                absorption: 0.04,
                optical_depth: 0.2,
                light_scattering: 0.06,
                tint: [0.94, 0.97, 1.0],
                light_position: [0.35, 0.3],
            },
            AetherPreset::Nebula => AetherParams {
                transmission: 0.66,
                refraction: 0.05,
                diffusion: 0.62,
                absorption: 0.22,
                optical_depth: 0.72,
                light_scattering: 0.34,
                tint: [0.72, 0.78, 0.94],
                light_position: [0.4, 0.28],
            },
            AetherPreset::Void => AetherParams {
                transmission: 0.4,
                refraction: 0.04,
                diffusion: 0.3,
                absorption: 0.62,
                optical_depth: 0.55,
                light_scattering: 0.1,
                tint: [0.3, 0.34, 0.42],
                light_position: [0.5, 0.18],
            },
            AetherPreset::Lumen => AetherParams {
                transmission: 0.88,
                refraction: 0.05,
                diffusion: 0.45,
                absorption: 0.12,
                optical_depth: 0.3,
                light_scattering: 0.5,
                tint: [0.98, 0.97, 0.93],
                light_position: [0.28, 0.2],
            },
            AetherPreset::Orbit => AetherParams {
                transmission: 0.78,
                refraction: 0.2,
                diffusion: 0.3,
                absorption: 0.18,
                optical_depth: 0.5,
                light_scattering: 0.22,
                tint: [0.84, 0.9, 1.0],
                light_position: [0.62, 0.34],
            },
        }
    }
}

/// Surface placement in background pixel coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl SurfaceRect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width: width.max(1.0),
            height: height.max(1.0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LinearImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
}

impl LinearImage {
    fn empty(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![[0.0; 3]; width * height],
        }
    }

    fn from_srgb(width: usize, height: usize, rgba: &[u8]) -> Self {
        let mut data = Vec::with_capacity(width * height);
        for px in rgba.chunks_exact(4).take(width * height) {
            data.push([
                srgb_to_linear(px[0] as f32 / 255.0),
                srgb_to_linear(px[1] as f32 / 255.0),
                srgb_to_linear(px[2] as f32 / 255.0),
            ]);
        }
        data.resize(width * height, [0.0; 3]);
        Self {
            width,
            height,
            data,
        }
    }
}

fn sample_bilinear(img: &LinearImage, x: f32, y: f32) -> [f32; 3] {
    if img.width == 0 || img.height == 0 {
        return [0.0; 3];
    }
    let x = x.clamp(0.0, (img.width - 1) as f32);
    let y = y.clamp(0.0, (img.height - 1) as f32);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(img.width - 1);
    let y1 = (y0 + 1).min(img.height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let mut out = [0.0f32; 3];
    for c in 0..3 {
        let top = img.data[y0 * img.width + x0][c]
            + (img.data[y0 * img.width + x1][c] - img.data[y0 * img.width + x0][c]) * fx;
        let bottom = img.data[y1 * img.width + x0][c]
            + (img.data[y1 * img.width + x1][c] - img.data[y1 * img.width + x0][c]) * fx;
        out[c] = top + (bottom - top) * fy;
    }
    out
}

fn downsample(src: &LinearImage, factor: usize) -> LinearImage {
    let factor = factor.max(1);
    let w = (src.width / factor).max(1);
    let h = (src.height / factor).max(1);
    let mut dst = LinearImage::empty(w, h);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            let mut n = 0.0f32;
            for dy in 0..factor {
                for dx in 0..factor {
                    let sx = (x * factor + dx).min(src.width - 1);
                    let sy = (y * factor + dy).min(src.height - 1);
                    let px = src.data[sy * src.width + sx];
                    for c in 0..3 {
                        acc[c] += px[c];
                    }
                    n += 1.0;
                }
            }
            dst.data[y * w + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
        }
    }
    dst
}

fn box_blur(src: &LinearImage, radius: usize) -> LinearImage {
    if radius == 0 || src.width == 0 || src.height == 0 {
        return src.clone();
    }
    let r = radius as isize;
    let w = src.width;
    let h = src.height;
    let mut tmp = LinearImage::empty(w, h);

    for y in 0..h {
        let mut acc = [0.0f32; 3];
        for i in -r..=r {
            let xx = i.clamp(0, w as isize - 1) as usize;
            let px = src.data[y * w + xx];
            for c in 0..3 {
                acc[c] += px[c];
            }
        }
        let n = (2 * r + 1) as f32;
        for x in 0..w {
            tmp.data[y * w + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            let out_x = (x as isize - r).clamp(0, w as isize - 1) as usize;
            let in_x = (x as isize + r + 1).clamp(0, w as isize - 1) as usize;
            let out_px = src.data[y * w + out_x];
            let in_px = src.data[y * w + in_x];
            for c in 0..3 {
                acc[c] += in_px[c] - out_px[c];
            }
        }
    }

    let mut dst = LinearImage::empty(w, h);
    for x in 0..w {
        let mut acc = [0.0f32; 3];
        for i in -r..=r {
            let yy = i.clamp(0, h as isize - 1) as usize;
            let px = tmp.data[yy * w + x];
            for c in 0..3 {
                acc[c] += px[c];
            }
        }
        let n = (2 * r + 1) as f32;
        for y in 0..h {
            dst.data[y * w + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            let out_y = (y as isize - r).clamp(0, h as isize - 1) as usize;
            let in_y = (y as isize + r + 1).clamp(0, h as isize - 1) as usize;
            let out_px = tmp.data[out_y * w + x];
            let in_px = tmp.data[in_y * w + x];
            for c in 0..3 {
                acc[c] += in_px[c] - out_px[c];
            }
        }
    }
    dst
}

/// Cached multi-scale representation of the background.
#[derive(Clone, Debug)]
pub struct BackgroundPyramid {
    pub base: LinearImage,
    pub mid: LinearImage,
    pub far: LinearImage,
    mid_factor: usize,
    far_factor: usize,
}

impl BackgroundPyramid {
    pub fn build(width: usize, height: usize, srgb_rgba: &[u8]) -> Self {
        let base = LinearImage::from_srgb(width, height, srgb_rgba);
        let mid_factor = 4;
        let far_factor = 16;
        let mid = box_blur(&downsample(&base, mid_factor), 2);
        let far = box_blur(&downsample(&base, far_factor), 3);
        Self {
            base,
            mid,
            far,
            mid_factor,
            far_factor,
        }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.base.width, self.base.height)
    }

    fn sample_base(&self, x: f32, y: f32) -> [f32; 3] {
        sample_bilinear(&self.base, x, y)
    }

    fn sample_mid(&self, x: f32, y: f32) -> [f32; 3] {
        sample_bilinear(&self.mid, x / self.mid_factor as f32, y / self.mid_factor as f32)
    }

    fn sample_far(&self, x: f32, y: f32) -> [f32; 3] {
        sample_bilinear(&self.far, x / self.far_factor as f32, y / self.far_factor as f32)
    }

    /// Optical-depth weighted sample: near content stays sharper, distant content diffuses.
    pub fn sample_depth(&self, x: f32, y: f32, depth: f32) -> [f32; 3] {
        self.sample_depth_with_base(x, y, depth, self.sample_base(x, y))
    }

    /// Same as [`Self::sample_depth`] but reuses an already sampled base pixel.
    pub fn sample_depth_with_base(
        &self,
        x: f32,
        y: f32,
        depth: f32,
        near: [f32; 3],
    ) -> [f32; 3] {
        let mid = self.sample_mid(x, y);
        let far = self.sample_far(x, y);
        let mut out = [0.0f32; 3];
        for c in 0..3 {
            let shallow = near[c] + (mid[c] - near[c]) * depth;
            out[c] = shallow + (far[c] - shallow) * (depth * depth * 0.6);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MaskKey {
    width: usize,
    height: usize,
    exponent: f32,
    scale: f32,
}

#[derive(Clone, Debug)]
struct GeometryMask {
    width: usize,
    height: usize,
    scale: f32,
    coverage: Vec<f32>,
    normal: Vec<[f32; 2]>,
    thickness: Vec<f32>,
    planar: bool,
}

impl GeometryMask {
    fn empty() -> Self {
        Self {
            width: 0,
            height: 0,
            scale: 1.0,
            coverage: Vec::new(),
            normal: Vec::new(),
            thickness: Vec::new(),
            planar: false,
        }
    }

    fn build(rect: SurfaceRect, exponent: f32, scale: f32) -> Self {
        let w = ((rect.width * scale).round() as usize).max(1);
        let h = ((rect.height * scale).round() as usize).max(1);
        let geometry = Superellipse::new(rect.width * 0.5, rect.height * 0.5, exponent);
        let mut coverage = vec![0.0f32; w * h];
        let mut normal = vec![[0.0f32; 2]; w * h];
        let mut thickness = vec![0.0f32; w * h];

        for y in 0..h {
            for x in 0..w {
                let lx = (x as f32 + 0.5) / scale - rect.width * 0.5;
                let ly = (y as f32 + 0.5) / scale - rect.height * 0.5;
                let p = geometry.radial(lx, ly);
                let sdf = (p - 1.0) * geometry.half_width.min(geometry.half_height);
                let idx = y * w + x;
                coverage[idx] = (0.5 - sdf * scale).clamp(0.0, 1.0);
                normal[idx] = {
                    let (nx, ny) = geometry.normal(lx, ly);
                    [nx, ny]
                };
                thickness[idx] = (1.0 - (p * p)).max(0.0).sqrt();
            }
        }

        Self {
            width: w,
            height: h,
            scale,
            coverage,
            normal,
            thickness,
            // Rectangles use stable planar transmission; edge normals are only
            // meaningful for visibly curved superellipses.
            planar: exponent >= 12.0,
        }
    }
}

/// Renders Aether surfaces. Keeps caches so per-frame work stays light.
pub struct AetherRenderer {
    pyramid: BackgroundPyramid,
    mask: GeometryMask,
    mask_key: Option<MaskKey>,
    output: Vec<u8>,
    out_width: usize,
    out_height: usize,
}

impl AetherRenderer {
    pub fn new(width: usize, height: usize, srgb_rgba: &[u8]) -> Self {
        Self {
            pyramid: BackgroundPyramid::build(width, height, srgb_rgba),
            mask: GeometryMask::empty(),
            mask_key: None,
            output: Vec::new(),
            out_width: 0,
            out_height: 0,
        }
    }

    pub fn set_background(&mut self, width: usize, height: usize, srgb_rgba: &[u8]) {
        self.pyramid = BackgroundPyramid::build(width, height, srgb_rgba);
    }

    pub fn background_size(&self) -> (usize, usize) {
        self.pyramid.size()
    }

    /// Renders the surface into an RGBA8 (sRGB, straight alpha) buffer.
    /// Returns `(width, height, pixels)`.
    pub fn render(
        &mut self,
        rect: SurfaceRect,
        exponent: f32,
        params: &AetherParams,
        quality: AetherQuality,
    ) -> (usize, usize, &[u8]) {
        let params = params.clamped();
        let scale = quality.scale();
        let key = MaskKey {
            width: rect.width.round() as usize,
            height: rect.height.round() as usize,
            exponent,
            scale,
        };
        if self.mask_key != Some(key) {
            self.mask = GeometryMask::build(rect, exponent, scale);
            self.mask_key = Some(key);
        }

        let w = self.mask.width;
        let h = self.mask.height;
        if self.output.len() != w * h * 4 {
            self.output.resize(w * h * 4, 0);
        }
        self.out_width = w;
        self.out_height = h;

        match quality {
            AetherQuality::Lite => self.render_lite(rect, &params),
            AetherQuality::Standard => self.render_full(rect, &params, false),
            AetherQuality::Ultra => self.render_full(rect, &params, true),
        }

        (self.out_width, self.out_height, &self.output)
    }

    fn render_lite(&mut self, rect: SurfaceRect, params: &AetherParams) {
        let mask = &self.mask;
        let tint = params.tint;
        let transmission = params.transmission.clamp(0.0, 1.0);

        // One representative transmission color instead of per-pixel sampling.
        let mut acc = [0.0f32; 3];
        let mut n = 0.0f32;
        for (sx, sy) in [(0.25f32, 0.3f32), (0.5, 0.5), (0.75, 0.7)] {
            let px = rect.x + rect.width * sx;
            let py = rect.y + rect.height * sy;
            let c = self.pyramid.sample_mid(px, py);
            for i in 0..3 {
                acc[i] += c[i];
            }
            n += 1.0;
        }
        let base = [acc[0] / n, acc[1] / n, acc[2] / n];
        // Lite keeps the same energy model at one scale: transmitted radiance,
        // then a uniform Beer–Lambert tint approximation.
        let mut col = [0.0f32; 3];
        for c in 0..3 {
            let sigma = -(tint[c].max(1e-3)).ln();
            col[c] = base[c] * transmission * (-sigma * params.absorption * 0.9).exp();
        }

        for idx in 0..mask.width * mask.height {
            let alpha = (mask.coverage[idx] * 255.0).round() as u8;
            let px = &mut self.output[idx * 4..idx * 4 + 4];
            px[0] = (linear_to_srgb(col[0].clamp(0.0, 1.0)) * 255.0).round() as u8;
            px[1] = (linear_to_srgb(col[1].clamp(0.0, 1.0)) * 255.0).round() as u8;
            px[2] = (linear_to_srgb(col[2].clamp(0.0, 1.0)) * 255.0).round() as u8;
            px[3] = alpha;
        }
    }

    fn render_full(&mut self, rect: SurfaceRect, params: &AetherParams, ultra: bool) {
        let mask = &self.mask;
        let scale = mask.scale;
        // Refraction is mapped to a bounded screen-space displacement:
        // full strength 0..1 corresponds to at most 240 px of edge deflection.
        let disp_strength = 240.0 * params.refraction * if ultra { 1.15 } else { 1.0 };
        let diffusion = params.diffusion;
        let depth = params.optical_depth;
        let transmission = params.transmission.clamp(0.0, 1.0);
        let lx_norm = params.light_position[0];
        let ly_norm = params.light_position[1];
        let sigma = [
            -(params.tint[0].max(1e-3)).ln(),
            -(params.tint[1].max(1e-3)).ln(),
            -(params.tint[2].max(1e-3)).ln(),
        ];

        let width = mask.width;
        let pyramid = &self.pyramid;
        let scattering = params.light_scattering;
        let absorption = params.absorption;
        let diffusion = diffusion.clamp(0.0, 1.0);
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .clamp(1, 8);
        let rows_per_chunk = mask.height.div_ceil(threads).max(1);

        std::thread::scope(|scope| {
            for (chunk_index, chunk) in self
                .output
                .chunks_mut(rows_per_chunk * width * 4)
                .enumerate()
            {
                let row_base = chunk_index * rows_per_chunk;
                scope.spawn(move || {
                    for (local_y, row) in chunk.chunks_mut(width * 4).enumerate() {
                        let y = row_base + local_y;
                        for x in 0..width {
                            let idx = y * width + x;
                            let dst = &mut row[x * 4..x * 4 + 4];
                            let coverage = mask.coverage[idx];
                            if coverage <= 0.0 {
                                dst.copy_from_slice(&[0, 0, 0, 0]);
                                continue;
                            }
                            let u = (x as f32 + 0.5) / scale;
                            let v = (y as f32 + 0.5) / scale;
                            let thickness = mask.thickness[idx];
                            let p = (1.0 - thickness * thickness).max(0.0).sqrt();
                            let [nx, ny] = mask.normal[idx];

                            let disp = if mask.planar {
                                0.0
                            } else {
                                disp_strength * p * p
                            };
                            let bx = rect.x + u - nx * disp;
                            let by = rect.y + v - ny * disp;

                            let base = pyramid.sample_base(bx, by);
                            let mut col = if diffusion > 0.001 {
                                let diffused =
                                    pyramid.sample_depth_with_base(bx, by, depth, base);
                                [
                                    base[0] + (diffused[0] - base[0]) * diffusion,
                                    base[1] + (diffused[1] - base[1]) * diffusion,
                                    base[2] + (diffused[2] - base[2]) * diffusion,
                                ]
                            } else {
                                base
                            };

                            if ultra && scattering > 0.001 {
                                let far = pyramid.sample_far(bx, by);
                                let lum =
                                    0.2126 * far[0] + 0.7152 * far[1] + 0.0722 * far[2];
                                let dx = u / rect.width - lx_norm;
                                let dy = v / rect.height - ly_norm;
                                let field = exp_neg((dx * dx + dy * dy) * 3.2);
                                let k = scattering * field * (0.25 + lum * 0.5);
                                for c in 0..3 {
                                    col[c] += far[c] * k;
                                }
                            }

                            // Transmitted radiance loses energy according to transmission.
                            for c in 0..3 {
                                col[c] *= transmission;
                            }

                            // Beer–Lambert absorption with tint-derived coefficients.
                            let tau = absorption * 2.4 * thickness;
                            for c in 0..3 {
                                col[c] *= exp_neg(sigma[c] * tau);
                            }

                            // The optical surface replaces the backdrop inside coverage;
                            // transmission and absorption are energy terms, not opacity.
                            dst[0] = (linear_to_srgb(col[0].clamp(0.0, 1.0)) * 255.0).round() as u8;
                            dst[1] = (linear_to_srgb(col[1].clamp(0.0, 1.0)) * 255.0).round() as u8;
                            dst[2] = (linear_to_srgb(col[2].clamp(0.0, 1.0)) * 255.0).round() as u8;
                            dst[3] = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkerboard(w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if (x / 24 + y / 24) % 2 == 0 { 230 } else { 30 };
                let i = (y * w + x) * 4;
                out[i] = v;
                out[i + 1] = v;
                out[i + 2] = v;
                out[i + 3] = 255;
            }
        }
        out
    }

    #[test]
    fn output_dimensions_and_mask_alpha() {
        let bg = checkerboard(320, 200);
        let mut r = AetherRenderer::new(320, 200, &bg);
        let rect = SurfaceRect::new(40.0, 30.0, 200.0, 120.0);
        let (w, h, px) = r.render(rect, 3.5, &AetherParams::default(), AetherQuality::Standard);
        assert_eq!(w, (200.0 * 0.6) as usize);
        assert_eq!(h, (120.0 * 0.6) as usize);
        assert_eq!(px.len(), w * h * 4);
        // Corner alpha must be zero (outside the superellipse).
        assert_eq!(px[3], 0);
        // Center alpha must be positive.
        let center = (h / 2 * w + w / 2) * 4;
        assert!(px[center + 3] > 0);
    }

    #[test]
    fn lite_is_cheap_and_visible() {
        let bg = checkerboard(200, 120);
        let mut r = AetherRenderer::new(200, 120, &bg);
        let rect = SurfaceRect::new(20.0, 10.0, 120.0, 80.0);
        let (_, _, px) = r.render(rect, 4.0, &AetherPreset::Void.params(), AetherQuality::Lite);
        assert!(px.chunks_exact(4).any(|p| p[3] > 0));
    }

    #[test]
    fn material_replaces_the_backdrop_physically() {
        let (w, h) = (240, 160);
        let bg = checkerboard(w, h);
        let mut r = AetherRenderer::new(w, h, &bg);
        let rect = SurfaceRect::new(0.0, 0.0, w as f32, h as f32);
        let preset = AetherPreset::Nebula.params();
        let (ow, oh, px) = r.render(rect, 3.5, &preset, AetherQuality::Standard);
        let idx = ((oh / 2) * ow + ow / 2) * 4;
        let out_lum = 0.2126 * px[idx] as f32 + 0.7152 * px[idx + 1] as f32 + 0.0722 * px[idx + 2] as f32;
        let bg_idx = ((h / 2) * w + w / 2) * 4;
        let bg_lum = 0.2126 * bg[bg_idx] as f32
            + 0.7152 * bg[bg_idx + 1] as f32
            + 0.0722 * bg[bg_idx + 2] as f32;
        assert!(px[idx + 3] > 240, "surface must be opaque inside coverage");
        assert!(
            out_lum < bg_lum * 0.92,
            "material must attenuate the backdrop: out={out_lum} bg={bg_lum}"
        );
    }

    #[test]
    fn presets_are_distinct() {
        let all = AetherPreset::all().map(|p| p.params());
        assert!(all[0].transmission > all[2].transmission);
        assert!(all[2].absorption > all[0].absorption);
        assert!(all[1].diffusion > all[0].diffusion);
    }

    #[test]
    fn light_position_moves_ultra_scattering() {
        let bg = checkerboard(320, 200);
        let mut r = AetherRenderer::new(320, 200, &bg);
        let rect = SurfaceRect::new(40.0, 30.0, 200.0, 120.0);

        let mut params = AetherPreset::Nebula.params();
        params.light_scattering = 0.8;
        params.light_position = [0.2, 0.2];
        let (_, _, px) = r.render(rect, 3.5, &params, AetherQuality::Ultra);
        let near_left = px.to_vec();

        params.light_position = [0.8, 0.8];
        let (_, _, px) = r.render(rect, 3.5, &params, AetherQuality::Ultra);
        let near_right = px.to_vec();

        let changed = near_left
            .chunks_exact(4)
            .zip(near_right.chunks_exact(4))
            .filter(|(a, b)| {
                a[3] > 0 && (0..3).any(|i| a[i].abs_diff(b[i]) > 6)
            })
            .count();
        assert!(
            changed > 500,
            "moving the internal light must change the scattering field, changed={changed}"
        );
    }
}

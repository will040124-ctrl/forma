use anyhow::Result;
use forma_material::{MaterialSpec, SurfaceRect};
use gpui::{RenderImage, Window};
use std::sync::Arc;

/// A captured frame of the window behind a material layer, in physical pixels.
///
/// `capture` uses the patched GPUI Windows readback path (`render_to_image`).
/// The image includes everything that was in the rendered scene, so callers
/// should capture a frame in which the glass layers are hidden.
#[derive(Clone, Debug)]
pub struct Backdrop {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    logical_width: f32,
    logical_height: f32,
}

impl Backdrop {
    pub fn from_rgba(
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        logical_width: f32,
        logical_height: f32,
    ) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            return None;
        }
        Some(Self {
            width,
            height,
            rgba,
            logical_width: logical_width.max(1.0),
            logical_height: logical_height.max(1.0),
        })
    }

    /// Captures a logical window rect as a GPU-ready image. The image comes from
    /// the window's most recently rendered scene, so the caller can snapshot
    /// the state *before* starting a layout animation.
    pub fn capture_image(window: &Window, rect: SurfaceRect) -> Result<Option<Arc<RenderImage>>> {
        let backdrop = Self::capture(window)?;
        let physical = backdrop.physical_rect(rect);
        let Some((width, height, rgba)) = backdrop.crop(physical) else {
            return Ok(None);
        };
        if width == 0 || height == 0 {
            return Ok(None);
        }
        // GPUI RenderImage is BGRA; the readback is RGBA.
        let mut bgra = Vec::with_capacity(rgba.len());
        for pixel in rgba.chunks_exact(4) {
            bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
        let Some(buffer) = image::RgbaImage::from_raw(width as u32, height as u32, bgra) else {
            return Ok(None);
        };
        let frames: smallvec::SmallVec<[image::Frame; 1]> =
            vec![image::Frame::new(buffer)].into();
        Ok(Some(Arc::new(RenderImage::new(frames))))
    }

    /// Captures the window's most recently rendered scene without presenting a
    /// new frame. Hide glass layers before requesting the capture.
    pub fn capture(window: &Window) -> Result<Self> {
        let image = window.render_to_image()?;
        let (width, height) = image.dimensions();
        let scale = window.scale_factor().max(0.1) as f32;
        Ok(Self {
            width: width as usize,
            height: height as usize,
            rgba: image.into_raw(),
            logical_width: width as f32 / scale,
            logical_height: height as f32 / scale,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    pub fn scale_x(&self) -> f32 {
        self.width as f32 / self.logical_width
    }

    pub fn scale_y(&self) -> f32 {
        self.height as f32 / self.logical_height
    }

    /// Converts a logical panel rect (window coordinates) to backdrop pixels.
    pub fn physical_rect(&self, rect: SurfaceRect) -> SurfaceRect {
        let x = (rect.x * self.scale_x()).floor().max(0.0);
        let y = (rect.y * self.scale_y()).floor().max(0.0);
        let width = (rect.width * self.scale_x()).round().max(1.0);
        let height = (rect.height * self.scale_y()).round().max(1.0);
        let width = width.min((self.width as f32 - x).max(1.0));
        let height = height.min((self.height as f32 - y).max(1.0));
        SurfaceRect::new(x, y, width, height)
    }

    /// Crops the physical rect and returns an RGBA scene sized to it.
    pub fn crop(&self, rect: SurfaceRect) -> Option<(usize, usize, Vec<u8>)> {
        let x = rect.x.round().max(0.0) as usize;
        let y = rect.y.round().max(0.0) as usize;
        let w = rect.width.round().max(1.0) as usize;
        let h = rect.height.round().max(1.0) as usize;
        if x >= self.width || y >= self.height {
            return None;
        }
        let w = w.min(self.width - x);
        let h = h.min(self.height - y);
        let mut pixels = Vec::with_capacity(w * h * 4);
        for row in 0..h {
            let start = ((y + row) * self.width + x) * 4;
            pixels.extend_from_slice(&self.rgba[start..start + w * 4]);
        }
        Some((w, h, pixels))
    }

    /// Builds a material surface that samples this captured frame at the given
    /// logical window rect. The full frame is kept so refraction near panel
    /// edges samples the real neighboring pixels instead of clamped crop edges.
    pub fn material_surface(
        &self,
        logical_rect: SurfaceRect,
        spec: MaterialSpec,
        exponent: f32,
    ) -> Option<MaterialSurfaceData> {
        let physical = self.physical_rect(logical_rect);
        if physical.width <= 0.0 || physical.height <= 0.0 {
            return None;
        }
        Some(MaterialSurfaceData {
            scene: self.rgba.clone(),
            width: self.width,
            height: self.height,
            rect: physical,
            spec,
            exponent,
        })
    }
}

/// Ready-to-construct scene data for a `MaterialSurface`.
pub struct MaterialSurfaceData {
    pub scene: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub rect: SurfaceRect,
    pub spec: MaterialSpec,
    pub exponent: f32,
}

impl MaterialSurfaceData {
    pub fn into_surface(self) -> crate::MaterialSurface {
        crate::MaterialSurface::new(
            self.scene,
            self.width,
            self.height,
            self.spec,
            self.exponent,
            self.rect,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(width: usize, height: usize) -> Vec<u8> {
        let mut pixels = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) * 4;
                pixels[i] = (x * 10) as u8;
                pixels[i + 1] = (y * 10) as u8;
                pixels[i + 2] = 40;
                pixels[i + 3] = 255;
            }
        }
        pixels
    }

    #[test]
    fn scale_and_crop_follow_logical_rect() {
        let backdrop = Backdrop::from_rgba(200, 100, gradient(200, 100), 100.0, 50.0).unwrap();
        assert_eq!(backdrop.scale_x(), 2.0);
        assert_eq!(backdrop.scale_y(), 2.0);
        let physical = backdrop.physical_rect(SurfaceRect::new(10.0, 5.0, 30.0, 20.0));
        assert_eq!(physical, SurfaceRect::new(20.0, 10.0, 60.0, 40.0));
        let (w, h, pixels) = backdrop.crop(physical).unwrap();
        assert_eq!((w, h), (60, 40));
        assert_eq!(pixels.len(), 60 * 40 * 4);
        assert_eq!(pixels[0], 200);
        assert_eq!(pixels[1], 100);
    }

    #[test]
    fn zero_sized_image_is_rejected() {
        assert!(Backdrop::from_rgba(0, 10, Vec::new(), 10.0, 10.0).is_none());
        assert!(Backdrop::from_rgba(2, 2, vec![0; 3], 2.0, 2.0).is_none());
    }
}
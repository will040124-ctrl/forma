//! A soft, tintable shadow built once from the platform's own glyph coverage.

use crate::{
    AtlasKey, Bounds, DevicePixels, FontId, GlyphId, Hsla, MonochromeSprite, Pixels, Point,
    RenderGlyphParams, ScaledPixels, Size, SpriteAnimationId, TransformationMatrix, Window, size,
};
use anyhow::Result;
use std::borrow::Cow;

impl Window {
    /// Paint the soft shadow of a shaped monochrome glyph at its baseline.
    /// Use the same origin and font as [`Self::paint_glyph`]. Paint all shadows
    /// before any foreground glyphs in the line. Skip color emoji.
    pub fn paint_glyph_shadow(
        &mut self,
        origin: Point<Pixels>,
        font_id: FontId,
        glyph_id: GlyphId,
        font_size: Pixels,
        color: Hsla,
    ) -> Result<()> {
        self.invalidator.debug_assert_paint();
        let color = color.opacity(self.element_opacity());
        let scale_factor = self.scale_factor();
        let glyph_origin = origin.scale(scale_factor);
        if !glyph_origin.x.0.is_finite() || !glyph_origin.y.0.is_finite() || color.a <= 0. {
            return Ok(());
        }
        let Some(profile) = Profile::new(font_size.0, scale_factor) else {
            return Ok(());
        };
        let (subpixel_variant, integer_origin) =
            Self::glyph_raster_origin(glyph_origin, self.next_frame.scene.has_sprite_transform());
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size,
            subpixel_variant,
            scale_factor,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        };
        let raster = self.text_system().raster_bounds(&params)?;
        if !valid_size(raster.size) {
            return Ok(());
        }
        let Some(tile) = self.sprite_atlas.get_or_insert_with(
            AtlasKey::GlyphShadow(params.clone()),
            &mut || {
                let (extent, pixels) = self.text_system().rasterize_glyph(&params)?;
                Ok(profile
                    .mask(extent, &pixels)
                    .map(|(extent, mask)| (extent, Cow::Owned(mask))))
            },
        )?
        else {
            return Ok(());
        };
        let bounds = Bounds {
            origin: integer_origin
                + raster
                    .origin
                    .map(|v| ScaledPixels(v.0 as f32 - profile.pad as f32)),
            size: tile.bounds.size.map(Into::into),
        };
        let content_mask = self.snapped_content_mask();
        self.next_frame.scene.insert_primitive(MonochromeSprite {
            order: 0,
            animation: SpriteAnimationId::NONE,
            bounds,
            content_mask,
            color,
            tile,
            transformation: TransformationMatrix::unit(),
        });
        Ok(())
    }
}

// Skip whitespace and cap temporary storage even for unusually large font bounds.
fn valid_size(extent: Size<DevicePixels>) -> bool {
    (1..=768).contains(&extent.width.0) && (1..=768).contains(&extent.height.0)
}

struct Profile {
    contact: f32,
    diffuse: f32,
    drop: f32,
    pad: usize,
}

impl Profile {
    fn new(em: f32, scale: f32) -> Option<Self> {
        if !em.is_finite() || !scale.is_finite() || scale <= 0. || em <= 0. || em * scale > 512. {
            return None;
        }
        // Narrow contact follows the ink, while only the diffused light
        // shifts down. All three distances are in physical pixels.
        let contact = ((0.32 + em * 0.019).clamp(0.61, 1.02) * scale).clamp(0.60, 2.8);
        let diffuse = (em.clamp(17., 36.) * 0.065 * scale).clamp(1., 6.);
        let drop = (em.clamp(17., 36.) * 0.043 * scale).min(4.);
        let pad = (diffuse * 3. + drop).ceil() as usize + 1;
        Some(Self {
            contact,
            diffuse,
            drop,
            pad,
        })
    }

    fn mask(
        &self,
        extent: Size<DevicePixels>,
        pixels: &[u8],
    ) -> Option<(Size<DevicePixels>, Vec<u8>)> {
        if !valid_size(extent) {
            return None;
        }
        let (w, h) = (extent.width.0 as usize, extent.height.0 as usize);
        if pixels.len() != w * h {
            return None;
        }
        let near = self.blur(pixels, w, h, self.contact, 0.);
        let soft = self.blur(pixels, w, h, self.diffuse, self.drop);
        let mask = near
            .into_iter()
            .zip(soft)
            .map(|(coverage, penumbra)| {
                // Smooth optical density lifts thin strokes on a bright desktop.
                // No binary expansion that would close counters in small type.
                let contact = 0.91 * (1. - (1. - coverage).powi(4));
                let alpha = contact + (1. - contact) * 0.58 * penumbra;
                (alpha * 255.).round() as u8
            })
            .collect();
        let padded = |length| DevicePixels((length + 2 * self.pad) as i32);
        Some((size(padded(w), padded(h)), mask))
    }

    // Separable Gaussian splat with a transparent border. Fractional offsets
    // are part of the kernel, so scaling never rounds the shadow to a new row.
    fn blur(&self, pixels: &[u8], w: usize, h: usize, sigma: f32, drop: f32) -> Vec<f32> {
        let kernel = |shift: f32| {
            let radius = (3. * sigma + shift).ceil() as i32;
            let mut weights: Vec<_> = (-radius..=radius)
                .map(|i| (-0.5 * ((i as f32 - shift) / sigma).powi(2)).exp())
                .collect();
            let sum = weights.iter().sum::<f32>();
            for weight in &mut weights {
                *weight /= sum;
            }
            (self.pad - radius as usize, weights)
        };
        let stride = w + 2 * self.pad;
        let mut rows = vec![0.; stride * h];
        let (left, horizontal) = kernel(0.);
        for (row, input) in rows.chunks_exact_mut(stride).zip(pixels.chunks_exact(w)) {
            for (x, &value) in input.iter().enumerate() {
                if value != 0 {
                    let coverage = f32::from(value) / 255.;
                    for (dest, &weight) in row[x + left..].iter_mut().zip(&horizontal) {
                        *dest += coverage * weight;
                    }
                }
            }
        }
        let mut output = vec![0.; stride * (h + 2 * self.pad)];
        let (top, vertical) = kernel(drop);
        for (y, row) in rows.chunks_exact(stride).enumerate() {
            for (i, &weight) in vertical.iter().enumerate() {
                let start = (top + y + i) * stride;
                for (dest, &value) in output[start..start + stride].iter_mut().zip(row) {
                    *dest += value * weight;
                }
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_has_a_soft_contact_a_lower_tail_and_a_clear_border() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let profile = Profile::new(26., scale).unwrap();
            let edge = DevicePixels(5);
            let (extent, data) = profile.mask(size(edge, edge), &[255; 25]).unwrap();
            let stride = extent.width.0 as usize;
            let pad = profile.pad;
            assert_eq!(data.len(), stride * stride);
            let at = |x: usize, y: usize| data[y * stride + x];
            let mid = pad + 2;
            assert!(at(pad - 1, mid) > 115);
            assert!(at(pad - 1, mid) > at(pad - 2, mid));
            assert!(at(pad - 2, mid) > at(pad - 3, mid));
            assert!(at(mid, mid + 4) > at(mid, mid - 4));
            for i in 0..stride {
                assert_eq!(at(i, 0), 0);
                assert_eq!(at(i, stride - 1), 0);
                assert_eq!(at(i, mid), at(stride - 1 - i, mid));
            }
        }
    }

    #[test]
    fn mask_rejects_malformed_rasters_and_preserves_empty_coverage() {
        assert!(Profile::new(f32::NAN, 1.).is_none());
        assert!(Profile::new(22., 0.).is_none());
        let profile = Profile::new(14., 1.).unwrap();
        let extent = |w| size(DevicePixels(w), DevicePixels(2));
        assert!(profile.mask(extent(-1), &[]).is_none());
        assert!(profile.mask(extent(i32::MAX), &[]).is_none());
        assert!(profile.mask(extent(2), &[0; 16]).is_none());
        let (_, empty) = profile.mask(extent(2), &[0; 4]).unwrap();
        assert!(empty.iter().all(|&v| v == 0));
    }
}

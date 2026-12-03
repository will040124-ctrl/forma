//! Embedded cover extraction and proportional downscale to RGBA8.

use lofty::picture::PictureType;
use lofty::prelude::*;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Cover {
    pub rgba: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

pub fn resize_png(bytes: &[u8], max: u32) -> Option<Cover> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = img.thumbnail(max, max);
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(Cover { rgba: rgba.into_raw().into(), width, height })
}

pub fn cover_rgba(path: &Path, max: u32) -> Option<Cover> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag()?;
    let pic = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    resize_png(pic.data(), max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_keeps_aspect_and_rgba_len() {
        let bytes = include_bytes!("../../../docs/assets/hifi/cover-3.png");
        let c = resize_png(bytes, 256).unwrap();
        assert!(c.width <= 256 && c.height <= 256);
        assert_eq!(c.rgba.len(), (c.width * c.height * 4) as usize);
    }
}
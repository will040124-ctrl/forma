//! Embedded cover extraction and proportional downscale to RGBA8.

use lofty::{config::ParseOptions, probe::Probe};
use lofty::picture::PictureType;
use lofty::prelude::*;
use std::io::{BufRead, Cursor, Seek};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Cover {
    pub rgba: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

pub fn resize_png(bytes: &[u8], max: u32) -> Option<Cover> {
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    decode_cover(reader, max)
}

pub fn file_cover_rgba(path: &Path, max: u32) -> Option<Cover> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    decode_cover(reader, max)
}

fn decode_cover(mut reader: image::ImageReader<impl BufRead + Seek>, max: u32) -> Option<Cover> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let img = img.thumbnail(max, max);
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(Cover { rgba: rgba.into_raw().into(), width, height })
}

pub fn cover_rgba(path: &Path, max: u32) -> Option<Cover> {
    if let Some(embedded) = Probe::open(path)
        .ok()
        .and_then(|probe| probe.options(ParseOptions::new().read_properties(false)).read().ok())
        .and_then(|tagged| {
            let tag = tagged.primary_tag()?;
            let pic = tag
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first())?;
            resize_png(pic.data(), max)
        })
    {
        return Some(embedded);
    }
    // Fallback to same-stem sidecar image (e.g. `Artist - Song.jpg`) or folder cover.
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        && let Some(parent) = path.parent()
    {
        for ext in ["jpg", "jpeg", "png", "webp"] {
            let sidecar = parent.join(format!("{stem}.{ext}"));
            if sidecar.is_file()
                && let Some(cover) = file_cover_rgba(&sidecar, max)
            {
                return Some(cover);
            }
        }
        for name in ["cover.png", "cover.jpg", "cover.jpeg", "folder.jpg", "folder.png"] {
            let sibling = parent.join(name);
            if sibling.is_file()
                && let Some(cover) = file_cover_rgba(&sibling, max)
            {
                return Some(cover);
            }
        }
    }
    None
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

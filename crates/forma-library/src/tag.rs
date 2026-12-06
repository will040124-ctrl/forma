//! Audio tag and embedded cover artwork writing backed by `lofty`.

use std::io::Cursor;
use std::path::Path;

use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::Tag;

fn picture_from_bytes(bytes: &[u8]) -> Result<Picture, String> {
    if let Ok(mut pic) = Picture::from_reader(&mut Cursor::new(bytes)) {
        pic.set_pic_type(PictureType::CoverFront);
        return Ok(pic);
    }
    // Re-encode WebP or non-standard image formats as JPEG so FLAC/MP3/M4A players
    // can display the embedded cover universally.
    let img = image::load_from_memory(bytes).map_err(|e| format!("无法解码封面图片: {e}"))?;
    let rgb = img.to_rgb8();
    let mut encoded = Vec::new();
    rgb.write_to(&mut Cursor::new(&mut encoded), image::ImageFormat::Jpeg)
        .map_err(|e| format!("无法编码内嵌封面: {e}"))?;
    Ok(Picture::unchecked(encoded)
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::Jpeg)
        .build())
}

/// Embeds basic track metadata (`title`, `artist`, `album`) and front cover artwork
/// into an audio file in-place. Preserves existing tags where omitted.
pub fn embed_track_metadata(
    path: &Path,
    title: Option<&str>,
    artist: Option<&str>,
    album: Option<&str>,
    cover_bytes: Option<&[u8]>,
) -> Result<(), String> {
    let mut tagged = Probe::open(path)
        .map_err(|e| format!("无法打开音频文件: {e}"))?
        .read()
        .map_err(|e| format!("无法读取音频标签容器: {e}"))?;

    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag_mut().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "音频容器不支持可写主标签".to_string())?;

    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_title(t.to_string());
    }
    if let Some(a) = artist.map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_artist(a.to_string());
    }
    if let Some(al) = album.map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_album(al.to_string());
    }
    if let Some(bytes) = cover_bytes.filter(|b| !b.is_empty()) {
        let pic = picture_from_bytes(bytes)?;
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(pic);
    }

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("写入音频标签失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_minimal_wav(path: &Path) {
        let mut f = std::fs::File::create(path).unwrap();
        let data = vec![0u8; 4410 * 4];
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&44100u32.to_le_bytes()).unwrap();
        f.write_all(&(44100u32 * 4).to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(&data).unwrap();
    }

    #[test]
    fn embeds_cover_and_tags_roundtrip_on_wav_and_sidecar_fallback() {
        let dir = std::env::temp_dir().join("forma_library_tag_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cover_bytes = include_bytes!("../../../docs/assets/hifi/cover-3.png");

        // 1. Embedded tags + cover roundtrip on WAV (ID3v2 in RIFF)
        let wav = dir.join("sample.wav");
        write_minimal_wav(&wav);
        embed_track_metadata(
            &wav,
            Some("夜航船"),
            Some("林岸"),
            Some("胶片暗房"),
            Some(cover_bytes),
        )
        .expect("embed metadata into wav");
        let track = crate::read_track(&wav).expect("read back tagged wav");
        assert_eq!(track.title, "夜航船");
        assert_eq!(track.artist, "林岸");
        assert_eq!(track.album, "胶片暗房");
        let embedded = crate::cover_rgba(&wav, 128).expect("extract embedded cover");
        assert!(embedded.width > 0 && embedded.height > 0);

        // 2. Same-stem sidecar cover fallback when audio file has no embedded cover
        let bare = dir.join("bare_song.wav");
        write_minimal_wav(&bare);
        std::fs::write(dir.join("bare_song.png"), cover_bytes).unwrap();
        let sidecar = crate::cover_rgba(&bare, 128).expect("resolve sidecar cover");
        assert!(sidecar.width > 0 && sidecar.height > 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

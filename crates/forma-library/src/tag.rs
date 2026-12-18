//! Audio tag, embedded cover artwork, and ReplayGain/DR metadata writing backed by `lofty`.

use std::borrow::Cow;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use lofty::ape::{ApeItem, ApeTag};
use lofty::config::WriteOptions;
use lofty::id3::v2::Id3v2Tag;
use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
use lofty::ogg::tag::VorbisComments;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, ItemValue, Tag, TagType};

/// Album-level suggestions for a non-destructive edit. This deliberately
/// avoids probing audio properties or loading artwork in the tag pass.
#[derive(Default, Debug)]
pub struct AlbumTags {
    pub year: Option<u16>,
    pub genre: Option<String>,
    pub label: Option<String>,
}

pub fn album_tags(path: &Path) -> Option<AlbumTags> {
    let opts = lofty::config::ParseOptions::new().read_properties(false).read_cover_art(false);
    let file = Probe::open(path).ok()?.options(opts).read().ok()?;
    let tags = file.primary_tag().or_else(|| file.first_tag())?;
    let year = |key| {
        tags.get_string(key)?.trim().get(..4)?.parse::<u16>().ok()
            .filter(|year| (1000..=9999).contains(year))
    };
    let text = |key| tags.get_string(key).map(str::trim)
        .filter(|value| !value.is_empty()).map(str::to_owned);
    Some(AlbumTags {
        year: year(ItemKey::ReleaseDate)
            .or_else(|| tags.date().map(|date| date.year).filter(|year| (1000..=9999).contains(year)))
            .or_else(|| year(ItemKey::OriginalReleaseDate)),
        genre: tags.genre().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
        label: text(ItemKey::Label).or_else(|| text(ItemKey::Publisher)),
    })
}

/// Partial metadata patch written in-place to an audio file.
/// `None` fields leave existing embedded tags untouched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackTagPatch {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<u32>,
    pub cover_bytes: Option<Vec<u8>>,
    pub rg_track_gain: Option<f32>,
    pub rg_track_peak: Option<f32>,
    pub rg_album_gain: Option<f32>,
    pub rg_album_peak: Option<f32>,
    pub dr: Option<u8>,
}

impl TrackTagPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.album_artist.is_none()
            && self.genre.is_none()
            && self.track_no.is_none()
            && self.disc_no.is_none()
            && self.year.is_none()
            && self.cover_bytes.is_none()
            && self.rg_track_gain.is_none()
            && self.rg_track_peak.is_none()
            && self.rg_album_gain.is_none()
            && self.rg_album_peak.is_none()
            && self.dr.is_none()
    }
}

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

/// Writes a [`TrackTagPatch`] into an audio file in-place via `lofty`.
pub fn write_track_tags(path: &Path, patch: &TrackTagPatch) -> Result<(), String> {
    if patch.is_empty() {
        return Ok(());
    }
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

    if let Some(t) = patch.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_title(t.to_string());
    }
    if let Some(a) = patch.artist.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_artist(a.to_string());
    }
    if let Some(al) = patch.album.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tag.set_album(al.to_string());
    }
    if let Some(aa) = patch.album_artist.as_deref().map(str::trim) {
        if aa.is_empty() {
            tag.remove_key(ItemKey::AlbumArtist);
        } else {
            tag.insert_text(ItemKey::AlbumArtist, aa.to_string());
        }
    }
    if let Some(g) = patch.genre.as_deref().map(str::trim) {
        if g.is_empty() {
            tag.remove_genre();
        } else {
            tag.set_genre(g.to_string());
        }
    }
    if let Some(no) = patch.track_no {
        if no == 0 {
            tag.remove_track();
        } else {
            tag.set_track(no);
        }
    }
    if let Some(disc) = patch.disc_no {
        if disc == 0 {
            tag.remove_disk();
        } else {
            tag.set_disk(disc);
        }
    }
    if let Some(year) = patch.year {
        if year == 0 {
            tag.remove_key(ItemKey::RecordingDate);
            tag.remove_key(ItemKey::Year);
        } else {
            tag.insert_text(ItemKey::RecordingDate, year.to_string());
        }
    }
    if let Some(bytes) = patch.cover_bytes.as_deref().filter(|b| !b.is_empty()) {
        let pic = picture_from_bytes(bytes)?;
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(pic);
    }
    if let Some(gain) = patch.rg_track_gain.filter(|v| v.is_finite()) {
        tag.insert_text(ItemKey::ReplayGainTrackGain, format!("{gain:+.2} dB"));
    }
    if let Some(peak) = patch.rg_track_peak.filter(|v| v.is_finite() && *v > 0.0) {
        tag.insert_text(ItemKey::ReplayGainTrackPeak, format!("{peak:.6}"));
    }
    if let Some(gain) = patch.rg_album_gain.filter(|v| v.is_finite()) {
        tag.insert_text(ItemKey::ReplayGainAlbumGain, format!("{gain:+.2} dB"));
    }
    if let Some(peak) = patch.rg_album_peak.filter(|v| v.is_finite() && *v > 0.0) {
        tag.insert_text(ItemKey::ReplayGainAlbumPeak, format!("{peak:.6}"));
    }
    if let Some(dr) = patch.dr.filter(|&v| v > 0) {
        let dr_str = dr.to_string();
        match tag_type {
            TagType::VorbisComments => {
                let mut vc: VorbisComments = tag.clone().into();
                vc.insert("DR".to_string(), dr_str);
                return vc
                    .save_to_path(path, WriteOptions::default())
                    .map_err(|e| format!("写入音频标签失败: {e}"));
            }
            TagType::Id3v2 => {
                let mut id3: Id3v2Tag = tag.clone().into();
                let _ = id3.insert_user_text("DR".to_string(), dr_str);
                return id3
                    .save_to_path(path, WriteOptions::default())
                    .map_err(|e| format!("写入音频标签失败: {e}"));
            }
            TagType::Ape => {
                let mut ape: ApeTag = tag.clone().into();
                if let Ok(item) = ApeItem::new("DR".to_string(), ItemValue::Text(dr_str)) {
                    ape.insert(item);
                }
                return ape
                    .save_to_path(path, WriteOptions::default())
                    .map_err(|e| format!("写入音频标签失败: {e}"));
            }
            TagType::Mp4Ilst => {
                let mut ilst: Ilst = tag.clone().into();
                ilst.replace_atom(Atom::new(
                    AtomIdent::Freeform {
                        mean: Cow::Borrowed("com.apple.iTunes"),
                        name: Cow::Borrowed("DR"),
                    },
                    AtomData::UTF8(dr_str),
                ));
                return ilst
                    .save_to_path(path, WriteOptions::default())
                    .map_err(|e| format!("写入音频标签失败: {e}"));
            }
            _ => {}
        }
    }

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| format!("写入音频标签失败: {e}"))
}

/// Applies one shared metadata patch (e.g. album name, album artist, genre, year,
/// or embedded cover) across multiple files, deduplicating shared container paths.
/// Returns `(succeeded_count, failures)`.
pub fn batch_write_album_tags(
    paths: &[PathBuf],
    patch: &TrackTagPatch,
) -> (usize, Vec<(PathBuf, String)>) {
    let mut seen = std::collections::HashSet::new();
    let mut ok = 0usize;
    let mut errs = Vec::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        match write_track_tags(path, patch) {
            Ok(()) => ok += 1,
            Err(e) => errs.push((path.clone(), e)),
        }
    }
    (ok, errs)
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
    write_track_tags(
        path,
        &TrackTagPatch {
            title: title.map(str::to_owned),
            artist: artist.map(str::to_owned),
            album: album.map(str::to_owned),
            cover_bytes: cover_bytes.map(|b| b.to_vec()),
            ..Default::default()
        },
    )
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

        let wav = dir.join("sample.wav");
        write_minimal_wav(&wav);
        write_track_tags(
            &wav,
            &TrackTagPatch {
                title: Some("夜航船".into()),
                artist: Some("林岸".into()),
                album: Some("胶片暗房".into()),
                album_artist: Some("北岛群星".into()),
                genre: Some("Ambient".into()),
                track_no: Some(3),
                disc_no: Some(1),
                year: Some(2025),
                cover_bytes: Some(cover_bytes.to_vec()),
                rg_track_gain: Some(-6.45),
                rg_track_peak: Some(0.912345),
                rg_album_gain: Some(-5.80),
                rg_album_peak: Some(0.955000),
                dr: Some(12),
            },
        )
        .expect("write full tag patch");

        let tags = album_tags(&wav).expect("read album suggestions");
        assert_eq!(tags.year, Some(2025));
        assert_eq!(tags.genre.as_deref(), Some("Ambient"));
        let track = crate::read_track(&wav).expect("read back tagged wav");
        assert_eq!(track.title, "夜航船");
        assert_eq!(track.artist, "林岸");
        assert_eq!(track.album, "胶片暗房");
        assert_eq!(track.album_artist.as_deref(), Some("北岛群星"));
        assert_eq!(track.genre.as_deref(), Some("Ambient"));
        assert_eq!(track.track_no, 3);
        assert_eq!(track.disc_no, 1);
        assert!((track.rg_track_gain.unwrap() - (-6.45)).abs() < 0.02);
        assert!((track.rg_track_peak.unwrap() - 0.912345).abs() < 1e-4);
        assert!((track.rg_album_gain.unwrap() - (-5.80)).abs() < 0.02);
        assert_eq!(track.dr, Some(12));
        let embedded = crate::cover_rgba(&wav, 128).expect("extract embedded cover");
        assert!(embedded.width > 0 && embedded.height > 0);

        // Same-stem sidecar cover fallback when audio file has no embedded cover
        let bare = dir.join("bare_song.wav");
        write_minimal_wav(&bare);
        std::fs::write(dir.join("bare_song.png"), cover_bytes).unwrap();
        let sidecar = crate::cover_rgba(&bare, 128).expect("resolve sidecar cover");
        assert!(sidecar.width > 0 && sidecar.height > 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

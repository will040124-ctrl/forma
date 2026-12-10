//! Local ncm (NetEase offline DRM container) decryption for personal use.
//!
//! ncm wrapping is applied client-side after download; the key material lives
//! in the file header, so decryption is fully offline — no packet capture, no
//! network, no account needed. Only convert files you obtained yourself; do
//! not redistribute decrypted audio.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use ncmdump::Ncmdump;

pub const MAGIC: &[u8; 8] = b"CTENFDAM";

pub fn is_ncm(path: &Path) -> bool {
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ncm"))
    {
        return false;
    }
    let Ok(mut f) = File::open(path) else { return false };
    let mut head = [0u8; 8];
    f.read_exact(&mut head).is_ok() && &head == MAGIC
}

#[derive(Clone, Debug, Default)]
pub struct NcmMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub format: String,
    pub duration_ms: u64,
    pub bitrate: u64,
}

/// Decrypt into `out_dir/<stem>.<format>` (cache hit returns early), then embed
/// tags and cover so the normal library scan can index the result.
pub fn decode_to(path: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut ncm = Ncmdump::from_reader(file).map_err(|e| format!("{e:?}"))?;
    let meta = match ncm.get_info() {
        Ok(i) => NcmMeta {
            title: i.name,
            artist: i.artist.first().map(|a| a.0.clone()).unwrap_or_default(),
            album: i.album,
            format: i.format,
            duration_ms: i.duration,
            bitrate: i.bitrate,
        },
        Err(_) => NcmMeta::default(),
    };
    let ext = if meta.format.is_empty() { "mp3".to_string() } else { meta.format.clone() };
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("decoded");
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let out = out_dir.join(format!("{stem}.{ext}"));
    if out.exists() {
        return Ok(out);
    }
    let data = ncm.get_data().map_err(|e| format!("{e:?}"))?;
    std::fs::write(&out, &data).map_err(|e| e.to_string())?;

    let image = ncm.get_image().ok();
    if let Ok(mut tagged) = lofty::read_from_path(&out) {
        if tagged.first_tag_mut().is_none() {
            let kind = if ext == "flac" {
                lofty::tag::TagType::VorbisComments
            } else {
                lofty::tag::TagType::Id3v2
            };
            tagged.insert_tag(lofty::tag::Tag::new(kind));
        }
        if let Some(tag) = tagged.first_tag_mut() {
            if !meta.title.is_empty() {
                tag.set_title(meta.title.clone());
            }
            if !meta.artist.is_empty() {
                tag.set_artist(meta.artist.clone());
            }
            if !meta.album.is_empty() {
                tag.set_album(meta.album.clone());
            }
            if let Some(bytes) = image {
                if !bytes.is_empty() {
                    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                        MimeType::Png
                    } else {
                        MimeType::Jpeg
                    };
                    let pic: Picture = Picture::unchecked(bytes)
                        .pic_type(PictureType::CoverFront)
                        .mime_type(mime)
                        .into();
                    tag.push_picture(pic);
                }
            }
        }
        let _ = tagged.save_to_path(&out, lofty::config::WriteOptions::default());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_detection() {
        let dir = std::env::temp_dir().join("forma_ncm_magic");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.ncm");
        std::fs::write(&p, b"CTENFDAMrest").unwrap();
        assert!(is_ncm(&p));
        let q = dir.join("y.ncm");
        std::fs::write(&q, b"RIFFxxxx").unwrap();
        assert!(!is_ncm(&q));
    }

    #[test]
    fn garbage_fails_gracefully() {
        let dir = std::env::temp_dir().join("forma_ncm_bad");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("bad.ncm");
        std::fs::write(&p, b"CTENFDAMnot-a-real-keybox").unwrap();
        let out = dir.join("cache");
        assert!(decode_to(&p, &out).is_err());
    }
}
//! Lyric *source* extraction only: sidecar files first, embedded tags second.
//! Parsing belongs to the app crate (AGPL boundary: folia-lyrics).

use lofty::prelude::*;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct LyricSource {
    pub extension: String,
    pub content: String,
    pub translation: String,
}

/// Sidecars are checked in this order both by playback and by local search.
pub const SIDECARS: [&str; 7] = ["lrc", "vtt", "ttml", "yrc", "qrc", "krc", "srt"];
pub const MAX_LYRIC_BYTES: u64 = 2 * 1024 * 1024;

/// Share decoding across the picker, library index and playback. Read at most
/// one byte past the caller's budget even when the file grows after opening.
pub fn read_text(path: &Path, limit: u64) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind::InvalidData, Read};
    let file = std::fs::File::open(path)?;
    let info = file.metadata()?;
    if !info.is_file() || info.len() > limit {
        return Err(Error::new(InvalidData, "Lyric file exceeds size limit"));
    }
    let mut bytes = Vec::with_capacity(info.len().min(32768) as usize);
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Error::new(InvalidData, "Lyric file exceeds size limit"));
    }
    let u16_order = match bytes.get(..2) {
        Some([0xff, 0xfe]) => Some(u16::from_le_bytes as fn([u8; 2]) -> u16),
        Some([0xfe, 0xff]) => Some(u16::from_be_bytes as fn([u8; 2]) -> u16),
        _ => None,
    };
    if let Some(decode) = u16_order {
        if bytes.len() % 2 != 0 {
            return Err(Error::new(InvalidData, "Incomplete UTF-16 code unit"));
        }
        char::decode_utf16(bytes[2..].chunks_exact(2).map(|b| decode([b[0], b[1]])))
            .collect::<Result<String, _>>()
            .map_err(|e| Error::new(InvalidData, e))
    } else {
        let mut text = String::from_utf8(bytes).map_err(|e| Error::new(InvalidData, e))?;
        if text.starts_with('\u{feff}') {
            text.drain(..3);
        }
        Ok(text)
    }
}

pub fn lyrics_source(audio: &Path) -> Option<LyricSource> {
    for ext in SIDECARS {
        if let Ok(content) = read_text(&audio.with_extension(ext), MAX_LYRIC_BYTES)
            && !content.trim().is_empty()
        {
            let translation = read_text(&audio.with_extension("translation.lrc"), MAX_LYRIC_BYTES)
                .unwrap_or_default();
            return Some(LyricSource {
                extension: ext.into(),
                content,
                translation,
            });
        }
    }
    embedded_source(audio)
}

/// Only consult tags on actual playback, never open every audio file while
/// building a directory's sidecar index.
pub fn embedded_source(audio: &Path) -> Option<LyricSource> {
    let tagged = lofty::read_from_path(audio).ok()?;
    let text = tagged
        .primary_tag()
        .into_iter()
        .chain(tagged.tags())
        .find_map(|tag| {
            tag.get_string(lofty::tag::ItemKey::Lyrics)
                .filter(|t| !t.trim().is_empty() && t.len() as u64 <= MAX_LYRIC_BYTES)
        })?;
    Some(LyricSource {
        extension: "lrc".into(),
        content: text.to_string(),
        translation: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_wins_and_missing_is_none() {
        let dir = std::env::temp_dir().join("forma_lyrics_src");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("song.wav");
        forma_audio::decode::tests_support::write_wav(&wav, 44100, 0.1);
        let _ = std::fs::remove_file(dir.join("song.lrc"));
        assert!(lyrics_source(&wav).is_none());
        std::fs::write(dir.join("song.lrc"), "[00:01.00]甲\n").unwrap();
        let s = lyrics_source(&wav).unwrap();
        assert_eq!(s.extension, "lrc");
        assert!(s.content.contains("[00:01.00]"));
    }
}

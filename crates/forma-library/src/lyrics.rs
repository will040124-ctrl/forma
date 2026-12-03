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

const SIDECARS: [&str; 6] = ["lrc", "vtt", "ttml", "yrc", "qrc", "krc"];

pub fn lyrics_source(audio: &Path) -> Option<LyricSource> {
    let stem = audio.file_stem()?.to_str()?;
    let dir = audio.parent()?;
    for ext in SIDECARS {
        let p = dir.join(format!("{stem}.{ext}"));
        if let Ok(content) = std::fs::read_to_string(&p) {
            let translation =
                std::fs::read_to_string(dir.join(format!("{stem}.translation.lrc"))).unwrap_or_default();
            return Some(LyricSource { extension: ext.into(), content, translation });
        }
    }
    let tagged = lofty::read_from_path(audio).ok()?;
    let tag = tagged.primary_tag()?;
    let text = tag.get_string(lofty::tag::ItemKey::Lyrics)?;
    Some(LyricSource { extension: "lrc".into(), content: text.to_string(), translation: String::new() })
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
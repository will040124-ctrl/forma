//! Recursive library scan with lofty tags and a filename fallback.

use crate::cover::cover_rgba;
use crate::Track;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use lofty::prelude::*;
use std::path::{Path, PathBuf};

const THUMBNAIL_EDGE: u32 = 384;

const EXTS: [&str; 8] = ["flac", "wav", "mp3", "m4a", "aac", "ogg", "opus", "alac"];

pub fn read_track(path: &Path) -> Result<Track, String> {
    let pr = forma_audio::probe(path).map_err(|e| format!("{e:?}"))?;
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut track_no = 0u32;
    if let Ok(tagged) = lofty::read_from_path(path) {
        if let Some(t) = tagged.primary_tag() {
            title = t.title().map(|s| s.to_string()).unwrap_or_default();
            artist = t.artist().map(|s| s.to_string()).unwrap_or_default();
            album = t.album().map(|s| s.to_string()).unwrap_or_default();
            track_no = t.track().unwrap_or(0);
        }
    }
    if title.is_empty() {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("未知曲目");
        let parts: Vec<&str> = stem.splitn(3, " - ").collect();
        match parts.len() {
            3 => {
                track_no = parts[0].parse().unwrap_or(0);
                artist = parts[1].into();
                title = parts[2].into();
            }
            2 => {
                artist = parts[0].into();
                title = parts[1].into();
            }
            _ => title = stem.into(),
        }
    }
    let lossless = !matches!(
        pr.spec.codec.to_ascii_lowercase().as_str(),
        "mp3" | "aac" | "vorbis" | "opus"
    );
    Ok(Track {
        path: path.into(),
        title,
        artist,
        album,
        online_album_id: None,
        album_artist: None,
        published: None,
        track_no,
        duration: pr.duration,
        spec: pr.spec,
        lossless,
        cover: None,
    })
}

pub fn scan(dir: &Path) -> Vec<Track> {
    let mut out = Vec::new();
    let mut covers = HashMap::<(u32, u32, u64), Arc<[u8]>>::new();
    let mut load_cover = |path: &Path| {
        let mut cover = cover_rgba(path, THUMBNAIL_EDGE)?;
        let mut hash = DefaultHasher::new();
        cover.rgba.hash(&mut hash);
        let key = (cover.width, cover.height, hash.finish());
        let shared = covers.entry(key).or_insert_with(|| cover.rgba.clone());
        if shared.as_ref() == cover.rgba.as_ref() {
            cover.rgba = shared.clone();
        }
        Some(cover)
    };
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let manifest = std::fs::read(d.join("forma-album.json")).ok()
            .and_then(|bytes| serde_json::from_slice::<crate::AlbumManifest>(&bytes).ok());
        let entries: HashMap<_, _> = manifest.iter().flat_map(|album| album.tracks.iter().enumerate())
            .map(|(index, entry)| (entry.file.as_str(), (index, entry))).collect();
        let album_cover = manifest.as_ref().and_then(|_| std::fs::read(d.join("cover.png")).ok())
            .and_then(|bytes| crate::resize_png(&bytes, THUMBNAIL_EDGE));
        for e in rd.flatten() {
            let p: PathBuf = e.path();
            if p.is_dir() {
                // Hidden folders are app-private (converted ncm cache, online
                // audio cache), never part of the user's library.
                if p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'))
                {
                    continue;
                }
                stack.push(p);
                continue;
            }
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if ext == "ncm" {
                // Personal offline conversion; cached next to the library.
                let cache = d.join(".forma-cache");
                if let Ok(dec) = crate::ncm::decode_to(&p, &cache) {
                    if let Ok(mut t) = read_track(&dec) {
                        t.cover = load_cover(&dec);
                        out.push(t);
                    }
                }
                continue;
            }
            if EXTS.contains(&ext.as_str()) {
                if let Ok(mut t) = read_track(&p) {
                    if let Some((album, (index, entry))) = manifest.as_ref().zip(
                        p.file_name().and_then(|v| v.to_str()).and_then(|name| entries.get(name))) {
                        t.title.clone_from(&entry.title);
                        t.artist.clone_from(&entry.artist);
                        t.album.clone_from(&album.name);
                        t.album_artist = Some(album.artist.clone());
                        t.published = album.published;
                        t.online_album_id = Some(album.id.clone());
                        t.track_no = *index as u32 + 1;
                        t.cover = album_cover.clone();
                    }
                    if t.cover.is_none() { t.cover = load_cover(&p); }
                    out.push(t);
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.album, a.track_no).cmp(&(&b.album, b.track_no)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_fallback_and_scan() {
        let dir = std::env::temp_dir().join("forma_lib_scan");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("07 - 测试艺术家 - 无标签.wav");
        forma_audio::decode::tests_support::write_wav(&p, 48000, 0.1);
        let t = read_track(&p).unwrap();
        assert_eq!(t.title, "无标签");
        assert_eq!(t.artist, "测试艺术家");
        assert_eq!(t.spec.sample_rate, 48000);
        assert!(t.lossless);
        let all = scan(&dir);
        assert!(all.iter().any(|x| x.path == p));
    }

    #[test]
    fn hidden_cache_dirs_are_not_scanned() {
        let dir = std::env::temp_dir().join("forma_lib_hidden");
        let hidden = dir.join(".forma-online");
        std::fs::create_dir_all(&hidden).unwrap();
        let p = hidden.join("cached.wav");
        forma_audio::decode::tests_support::write_wav(&p, 44100, 0.05);
        let all = scan(&dir);
        assert!(!all.iter().any(|x| x.path == p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn album_manifest_supplies_metadata_and_cover() {
        let dir = std::env::temp_dir().join("forma_lib_album");
        let album = dir.join("网易云专辑").join("42");
        std::fs::create_dir_all(&album).unwrap();
        forma_audio::decode::tests_support::write_wav(&album.join("001 - a.wav"), 44100, 0.05);
        forma_audio::decode::tests_support::write_wav(&album.join("002 - b.wav"), 44100, 0.05);
        std::fs::write(
            album.join("cover.png"),
            include_bytes!("../../../docs/assets/hifi/cover-3.png"),
        )
        .unwrap();
        let manifest = r#"{
            "id": "42", "name": "回声", "artist": "北岛电台", "published": 1710460800000,
            "tracks": [
                {"id": "1001", "file": "001 - a.wav", "title": "玻璃雨", "artist": "北岛电台"},
                {"id": "1002", "file": "002 - b.wav", "title": "慢速城", "artist": "林岸"}
            ]
        }"#;
        std::fs::write(album.join("forma-album.json"), manifest).unwrap();
        let all = scan(&dir);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].album, "回声");
        assert_eq!(all[0].title, "玻璃雨");
        assert_eq!(all[0].track_no, 1);
        assert_eq!(all[0].album_artist.as_deref(), Some("北岛电台"));
        assert_eq!(all[0].online_album_id.as_deref(), Some("42"));
        assert_eq!(all[0].published, Some(1_710_460_800_000));
        assert_eq!(all[1].title, "慢速城");
        assert_eq!(all[1].artist, "林岸");
        assert_eq!(all[1].track_no, 2);
        assert!(all.iter().all(|t| t.cover.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tags_roundtrip() {
        let dir = std::env::temp_dir().join("forma_lib_tags");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("base.wav");
        forma_audio::decode::tests_support::write_wav(&wav, 44100, 0.1);
        let mut tagged = lofty::read_from_path(&wav).unwrap();
        tagged.insert_tag(lofty::tag::Tag::new(lofty::tag::TagType::Id3v2));
        if let Some(t) = tagged.tag_mut(lofty::tag::TagType::Id3v2) {
            t.set_title("玻璃雨".into());
            t.set_artist("北岛电台".into());
            t.set_album("回声".into());
        }
        tagged.save_to_path(&wav, lofty::config::WriteOptions::default()).unwrap();
        let t = read_track(&wav).unwrap();
        assert_eq!(t.title, "玻璃雨");
        assert_eq!(t.album, "回声");
    }
}
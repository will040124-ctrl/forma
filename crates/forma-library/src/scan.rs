//! Recursive library scan with lofty tags and a filename fallback.

use crate::cover::cover_rgba;
use crate::Track;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use lofty::{config::ParseOptions, file::FileType, probe::Probe};
use lofty::prelude::*;
use std::path::{Path, PathBuf};

const THUMBNAIL_EDGE: u32 = 384;

const EXTS: &[&str] = &[
    "flac", "wav", "aif", "aiff", "aifc", "mp3", "m4a", "aac", "ogg", "opus", "alac", "dsf", "dff",
];

fn read_dr_tag(t: &lofty::tag::Tag) -> Option<u8> {
    use lofty::id3::v2::Id3v2Tag;
    use lofty::mp4::{AtomData, AtomIdent, Ilst};
    use lofty::tag::TagType;
    use std::borrow::Cow;

    let parse_dr = |s: &str| {
        s.trim()
            .trim_start_matches("DR")
            .trim_start_matches("dr")
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|&v| v > 0)
    };

    // Fast zero-clone path for VorbisComments / APE / generic tags.
    let tag_type = t.tag_type();
    for item in t.items() {
        let Some(k) = item.key().map_key(tag_type) else {
            continue;
        };
        if k.eq_ignore_ascii_case("DR")
            || k.eq_ignore_ascii_case("DYNAMIC RANGE")
            || k.eq_ignore_ascii_case("TXXX:DR")
            || k.eq_ignore_ascii_case("TXXX:DYNAMIC RANGE")
        {
            if let Some(v) = item.value().text().and_then(parse_dr) {
                return Some(v);
            }
        }
    }

    // Format-specific fallback for ID3v2 TXXX user-text and MP4 freeform atoms.
    match tag_type {
        TagType::Id3v2 => {
            let id3: Id3v2Tag = t.clone().into();
            id3.get_user_text("DR")
                .or_else(|| id3.get_user_text("DYNAMIC RANGE"))
                .or_else(|| id3.get_user_text("Dynamic Range"))
                .and_then(parse_dr)
        }
        TagType::Mp4Ilst => {
            let ilst: Ilst = t.clone().into();
            let dr_ident = AtomIdent::Freeform {
                mean: Cow::Borrowed("com.apple.iTunes"),
                name: Cow::Borrowed("DR"),
            };
            let long_ident = AtomIdent::Freeform {
                mean: Cow::Borrowed("com.apple.iTunes"),
                name: Cow::Borrowed("DYNAMIC RANGE"),
            };
            let atom_str = |ident: &AtomIdent<'_>| {
                ilst.get(ident).and_then(|atom| {
                    atom.data().find_map(|d| match d {
                        AtomData::UTF8(s) | AtomData::UTF16(s) => Some(s.as_str()),
                        _ => None,
                    })
                })
            };
            atom_str(&dr_ident)
                .or_else(|| atom_str(&long_ident))
                .and_then(parse_dr)
        }
        _ => None,
    }
}

fn parse_gain_db(s: &str) -> Option<f32> {
    s.split_whitespace().next()?.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_peak(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

pub fn read_track(path: &Path) -> Result<Track, String> {
    read_track_metadata(path, false)
}

pub(crate) fn read_track_metadata(path: &Path, catalog: bool) -> Result<Track, String> {
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut album_artist = None;
    let mut genre = None;
    let mut track_no = 0u32;
    let mut disc_no = 0u32;
    let mut rg_track_gain = None;
    let mut rg_track_peak = None;
    let mut rg_album_gain = None;
    let mut rg_album_peak = None;
    let mut dr = None;
    let catalog_flac = catalog && path.extension().and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("flac"));
    let tags = ParseOptions::new().read_cover_art(false).read_properties(catalog_flac);
    let tagged = Probe::open(path).ok().and_then(|probe| probe.options(tags).read().ok());
    // The FLAC stream header already supplies the catalogue's duration and format.
    // Opening the full demuxer here can also read its embedded picture blocks.
    let flac_probe = tagged.as_ref().filter(|file| catalog_flac && file.file_type() == FileType::Flac)
        .and_then(|file| {
            let properties = file.properties();
            let duration = properties.duration().as_secs_f64();
            if duration <= 0.0 { return None; }
            Some(forma_audio::Probe {
                spec: forma_audio::AudioSpec {
                    sample_rate: properties.sample_rate().filter(|value| *value > 0)?,
                    channels: u16::from(properties.channels().filter(|value| *value > 0)?),
                    bit_depth: u16::from(properties.bit_depth().filter(|value| *value > 0)?),
                    codec: "FLAC".into(),
                },
                duration,
            })
        });
    let pr = match flac_probe {
        Some(probe) => probe,
        None => forma_audio::probe(path).map_err(|e| format!("{e:?}"))?,
    };
    if let Some(tagged) = tagged {
        if let Some(t) = tagged.primary_tag() {
            title = t.title().map(|s| s.to_string()).unwrap_or_default();
            artist = t.artist().map(|s| s.to_string()).unwrap_or_default();
            album = t.album().map(|s| s.to_string()).unwrap_or_default();
            album_artist = t
                .get_string(lofty::tag::ItemKey::AlbumArtist)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            genre = t
                .genre()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            track_no = t.track().unwrap_or(0);
            disc_no = t.disk().unwrap_or(0);
            rg_track_gain = t.get_string(lofty::tag::ItemKey::ReplayGainTrackGain).and_then(parse_gain_db);
            rg_track_peak = t.get_string(lofty::tag::ItemKey::ReplayGainTrackPeak).and_then(parse_peak);
            rg_album_gain = t.get_string(lofty::tag::ItemKey::ReplayGainAlbumGain).and_then(parse_gain_db);
            rg_album_peak = t.get_string(lofty::tag::ItemKey::ReplayGainAlbumPeak).and_then(parse_peak);
            dr = read_dr_tag(t);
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
    let lossless = pr.spec.is_lossless();
    Ok(Track {
        path: path.into(),
        title,
        artist,
        album,
        online_album_id: None,
        album_artist,
        published: None,
        track_no,
        disc_no,
        genre,
        cue_start: None,
        cue_end: None,
        rg_track_gain,
        rg_track_peak,
        rg_album_gain,
        rg_album_peak,
        dr,
        duration: pr.duration,
        spec: pr.spec,
        lossless,
        cover: None,
    })
}

pub fn scan(dir: &Path) -> Vec<Track> {
    scan_inner(dir, true, || false, |_, path| read_track_metadata(path, false))
        .unwrap_or_default()
}

/// Index tracks and album metadata without retaining or decoding artwork.
pub fn scan_catalog(dir: &Path) -> Vec<Track> {
    scan_catalog_until_cancelled(dir, || false).unwrap_or_default()
}

/// Stops between files when superseded. A cancelled scan never returns a partial catalogue.
pub fn scan_catalog_until_cancelled(dir: &Path, cancelled: impl Fn() -> bool) -> Option<Vec<Track>> {
    scan_inner(dir, false, cancelled, |_, path| read_track_metadata(path, true))
}

/// Scans multiple library root folders into one deduplicated catalog.
pub fn scan_multi_catalog_until_cancelled(
    dirs: &[PathBuf],
    cancelled: impl Fn() -> bool,
) -> Option<Vec<Track>> {
    let mut merged = Vec::new();
    let mut seen: HashSet<(PathBuf, i64)> = HashSet::new();
    for dir in dirs {
        if cancelled() {
            return None;
        }
        if !dir.is_dir() {
            continue;
        }
        let batch = scan_inner(dir, false, &cancelled, |_, path| read_track_metadata(path, true))?;
        for track in batch {
            let key_path = track.path.canonicalize().unwrap_or_else(|_| track.path.clone());
            let cue_ms = track
                .cue_start
                .map_or(-1, |s| (s * 1000.0).round() as i64);
            if seen.insert((key_path, cue_ms)) {
                merged.push(track);
            }
        }
    }
    if cancelled() {
        return None;
    }
    merged.sort_by(|a, b| (&a.album, a.track_no).cmp(&(&b.album, b.track_no)));
    Some(merged)
}

/// Read one ordinary library file without decoding artwork.
pub fn read_catalog_track(path: &Path) -> Option<Track> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !EXTS.contains(&extension.as_str()) { return None; }
    let mut track = read_track_metadata(path, true).ok()?;
    if let Some(album) = path.parent().and_then(read_manifest)
        && let Some(name) = path.file_name().and_then(|name| name.to_str())
        && let Some((index, entry)) = album.tracks.iter().enumerate().find(|(_, entry)| entry.file == name) {
        apply_album_metadata(&mut track, &album, index, entry);
    }
    Some(track)
}

fn read_manifest(directory: &Path) -> Option<crate::AlbumManifest> {
    let bytes = std::fs::read(directory.join("forma-album.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn apply_album_metadata(track: &mut Track, album: &crate::AlbumManifest, index: usize, entry: &crate::AlbumEntry) {
    track.title.clone_from(&entry.title);
    track.artist.clone_from(&entry.artist);
    track.album.clone_from(&album.name);
    track.album_artist = Some(album.artist.clone());
    track.published = album.published;
    track.online_album_id = Some(album.id.clone());
    track.track_no = index as u32 + 1;
}

pub(crate) fn scan_inner(
    dir: &Path,
    load_covers: bool,
    cancelled: impl Fn() -> bool,
    mut read_audio: impl FnMut(Option<&std::fs::DirEntry>, &Path) -> Result<Track, String>,
) -> Option<Vec<Track>> {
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
    let mut stack = vec![(dir.to_path_buf(), false)];
    let mut links = Vec::new();
    let mut visited = HashSet::new();
    while let Some((d, linked)) = stack.pop().or_else(|| links.pop()) {
        if cancelled() { return None; }
        match d.canonicalize() {
            Ok(identity) => {
                if linked && identity.components().any(|part| {
                    part.as_os_str().to_str().is_some_and(|name| {
                        name.eq_ignore_ascii_case(".forma-cache") || name.eq_ignore_ascii_case(".forma-online")
                    })
                }) { continue; }
                if !visited.insert(identity) { continue; }
            }
            Err(_) if linked => continue,
            Err(_) => {}
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let dir_entries: Vec<std::fs::DirEntry> = rd.flatten().collect();
        let manifest = read_manifest(&d);
        let entries: HashMap<_, _> = manifest.iter().flat_map(|album| album.tracks.iter().enumerate())
            .map(|(index, entry)| (entry.file.as_str(), (index, entry))).collect();
        let album_cover = (load_covers && manifest.is_some())
            .then(|| crate::file_cover_rgba(&d.join("cover.png"), THUMBNAIL_EDGE)).flatten();
        let mut cue_consumed = HashSet::<PathBuf>::new();
        for e in &dir_entries {
            if cancelled() { return None; }
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
                && let Ok(sheet) = crate::cue::parse_cue_file(&p)
            {
                let mut base_cache: HashMap<PathBuf, Track> = HashMap::new();
                for ct in sheet.tracks {
                    if !ct.file.exists() {
                        continue;
                    }
                    let canon = ct.file.canonicalize().unwrap_or_else(|_| ct.file.clone());
                    cue_consumed.insert(canon);
                    if !base_cache.contains_key(&ct.file)
                        && let Ok(mut base) = read_audio(None, &ct.file)
                    {
                        if load_covers && base.cover.is_none() {
                            base.cover = load_cover(&ct.file);
                        }
                        base_cache.insert(ct.file.clone(), base);
                    }
                    if let Some(base) = base_cache.get(&ct.file) {
                        let end = ct.end_secs.unwrap_or(base.duration);
                        let dur = (end - ct.start_secs).max(0.0);
                        let mut vt = base.clone();
                        vt.title = ct.title;
                        if let Some(artist) = ct.artist {
                            vt.artist = artist;
                        }
                        if !sheet.album.is_empty() {
                            vt.album = sheet.album.clone();
                        }
                        if sheet.album_artist.is_some() {
                            vt.album_artist = sheet.album_artist.clone();
                        }
                        vt.track_no = ct.track_no;
                        vt.cue_start = Some(ct.start_secs);
                        vt.cue_end = ct.end_secs;
                        vt.duration = dur;
                        out.push(vt);
                    }
                }
            }
        }
        for e in dir_entries {
            if cancelled() { return None; }
            let p: PathBuf = e.path();
            let Ok(kind) = e.file_type() else { continue; };
            if kind.is_dir() || (kind.is_symlink() && p.is_dir()) {
                // Hidden folders are app-private (converted ncm cache, online
                // audio cache), never part of the user's library.
                if p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with('.'))
                {
                    continue;
                }
                // Walk real folders before aliases so a linked directory cannot
                // replace the ordinary library path when both are present.
                if kind.is_symlink() {
                    links.push((p, true));
                } else {
                    stack.push((p, linked));
                }
                continue;
            }
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if ext == "ncm" {
                // Personal offline conversion; cached next to the library.
                let cache = d.join(".forma-cache");
                if let Ok(dec) = crate::ncm::decode_to(&p, &cache) {
                    if let Ok(mut t) = read_audio(None, &dec) {
                        if load_covers { t.cover = load_cover(&dec); }
                        out.push(t);
                    }
                }
                continue;
            }
            if EXTS.contains(&ext.as_str()) {
                if !cue_consumed.is_empty() {
                    let canon = p.canonicalize().unwrap_or_else(|_| p.clone());
                    if cue_consumed.contains(&canon) {
                        continue;
                    }
                }
                if let Ok(mut t) = read_audio(Some(&e), &p) {
                    if let Some((album, (index, entry))) = manifest.as_ref().zip(
                        p.file_name().and_then(|v| v.to_str()).and_then(|name| entries.get(name))) {
                        apply_album_metadata(&mut t, album, *index, entry);
                        t.cover = album_cover.clone();
                    }
                    if load_covers && t.cover.is_none() { t.cover = load_cover(&p); }
                    out.push(t);
                }
            }
        }
    }
    if cancelled() { return None; }
    out.sort_by(|a, b| (&a.album, a.track_no).cmp(&(&b.album, b.track_no)));
    (!cancelled()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_and_playback_agree_on_aiff_and_opus() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../forma-audio/tests/fixtures");
        for (name, lossless) in [("pulse.aiff", true), ("opus.opus", false)] {
            let path = samples.join(name);
            let track = read_catalog_track(&path).expect("decoder-supported track in catalog");
            let mut decoder = forma_audio::Decoder::open(&path).unwrap();
            assert_eq!(track.spec, *decoder.spec());
            assert_eq!(track.lossless, lossless);
            assert!(!decoder.next_chunk(&mut Vec::new()).unwrap());
        }
    }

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
        assert!(!t.is_hires());
        let mut hires = t.clone();
        hires.lossless = true;
        hires.spec.sample_rate = 96_000;
        assert!(hires.is_hires());
        hires.spec.sample_rate = 44_100;
        hires.spec.bit_depth = 24;
        assert!(hires.is_hires());
        hires.lossless = false;
        assert!(!hires.is_hires());
    }
}

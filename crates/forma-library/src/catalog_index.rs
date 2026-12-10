use std::collections::HashMap;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use forma_audio::AudioSpec;
use serde::{Deserialize, Serialize};

use crate::Track;
use crate::scan::{read_track_metadata, scan_inner};

const VERSION: u32 = 5;

/// Reusable audio metadata. Track data is captured before applying album manifests.
#[derive(Deserialize, Serialize)]
pub struct CatalogIndex {
    version: u32,
    roots: Vec<PathBuf>,
    files: HashMap<PathBuf, IndexedTrack>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
struct FileStamp {
    len: u64,
    modified: Duration,
    created: Option<Duration>,
}

impl FileStamp {
    fn read(metadata: Metadata) -> Option<Self> {
        if !metadata.is_file() {
            return None;
        }
        Some(Self {
            len: metadata.len(),
            modified: metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?,
            created: metadata
                .created()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok()),
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct IndexedTrack {
    stamp: FileStamp,
    title: String,
    artist: String,
    album: String,
    album_artist: Option<String>,
    genre: Option<String>,
    track_no: u32,
    disc_no: u32,
    rg_track_gain: Option<f32>,
    rg_track_peak: Option<f32>,
    rg_album_gain: Option<f32>,
    rg_album_peak: Option<f32>,
    dr: Option<u8>,
    duration: f64,
    sample_rate: u32,
    channels: u16,
    bit_depth: u16,
    codec: String,
    lossless: bool,
}

impl IndexedTrack {
    fn new(stamp: FileStamp, track: &Track) -> Self {
        Self {
            stamp,
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            album_artist: track.album_artist.clone(),
            genre: track.genre.clone(),
            track_no: track.track_no,
            disc_no: track.disc_no,
            rg_track_gain: track.rg_track_gain,
            rg_track_peak: track.rg_track_peak,
            rg_album_gain: track.rg_album_gain,
            rg_album_peak: track.rg_album_peak,
            dr: track.dr,
            duration: track.duration,
            sample_rate: track.spec.sample_rate,
            channels: track.spec.channels,
            bit_depth: track.spec.bit_depth,
            codec: track.spec.codec.clone(),
            lossless: track.lossless,
        }
    }

    fn track(&self, path: &Path) -> Track {
        Track {
            path: path.to_path_buf(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            online_album_id: None,
            album_artist: self.album_artist.clone(),
            published: None,
            track_no: self.track_no,
            disc_no: self.disc_no,
            genre: self.genre.clone(),
            cue_start: None,
            cue_end: None,
            rg_track_gain: self.rg_track_gain,
            rg_track_peak: self.rg_track_peak,
            rg_album_gain: self.rg_album_gain,
            rg_album_peak: self.rg_album_peak,
            dr: self.dr,
            duration: self.duration,
            spec: AudioSpec {
                sample_rate: self.sample_rate,
                channels: self.channels,
                bit_depth: self.bit_depth,
                codec: self.codec.clone(),
            },
            lossless: self.lossless,
            cover: None,
        }
    }
}

impl CatalogIndex {
    /// Returns the current catalogue for a single root and an index to save if changed.
    pub fn scan(
        root: &Path,
        previous: Option<Self>,
        cancelled: impl Fn() -> bool,
    ) -> Option<(Vec<Track>, Option<Self>)> {
        Self::scan_multi(&[root.to_path_buf()], previous, cancelled)
    }

    /// Multi-root cached catalogue scan. Reuses cached metadata for every unchanged file
    /// across all configured library folders and deduplicates overlapping roots in O(1).
    pub fn scan_multi(
        roots: &[PathBuf],
        previous: Option<Self>,
        cancelled: impl Fn() -> bool,
    ) -> Option<(Vec<Track>, Option<Self>)> {
        let mut previous =
            previous.filter(|index| index.version == VERSION && index.roots == roots);
        let mut dirty = previous.is_none();
        let mut files = HashMap::new();
        let mut tracks = Vec::new();
        let mut seen = std::collections::HashSet::<(String, Option<u64>)>::new();
        for root in roots {
            if cancelled() {
                return None;
            }
            let dir_tracks = scan_inner(root, false, &cancelled, |entry, path| {
                let stamp = entry.metadata().ok().and_then(FileStamp::read);
                let cached = previous.as_mut().and_then(|index| index.files.remove(path));
                if let Some(cached) = cached {
                    if Some(cached.stamp) == stamp {
                        let track = cached.track(path);
                        files.insert(path.to_path_buf(), cached);
                        return Ok(track);
                    }
                    dirty = true;
                }
                let track = read_track_metadata(path, true)?;
                if let Some(stamp) = stamp
                    && std::fs::metadata(path).ok().and_then(FileStamp::read) == Some(stamp)
                {
                    files.insert(path.to_path_buf(), IndexedTrack::new(stamp, &track));
                    dirty = true;
                }
                Ok(track)
            })?;
            for t in dir_tracks {
                let norm = t.path.to_string_lossy().to_ascii_lowercase();
                let key = (norm, t.cue_start.map(|s| (s * 1000.0).round() as u64));
                if seen.insert(key) {
                    tracks.push(t);
                }
            }
        }
        if cancelled() {
            return None;
        }
        tracks.sort_by(|a, b| (&a.album, a.track_no).cmp(&(&b.album, b.track_no)));
        dirty |= previous.is_some_and(|index| !index.files.is_empty());
        let replacement = dirty.then(|| Self {
            version: VERSION,
            roots: roots.to_vec(),
            files,
        });
        Some((tracks, replacement))
    }
}

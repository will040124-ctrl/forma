//! Local music library: recursive scan, tags, embedded covers, lyric sources.
//! Deliberately GPUI-free and AGPL-free: lyric *parsing* lives in the app crate.

pub mod analyze;
mod catalog_index;
pub mod cover;
pub mod cue;
pub mod dedupe;
pub mod lyrics;
pub mod ncm;
pub mod playlists;
pub mod scan;
pub mod tag;

pub use analyze::{analyze_track_loudness, compute_album_gain, LoudnessAnalysis};
pub use catalog_index::{CatalogIndex, MissingSource, ScanReport};
pub use cover::{cover_rgba, file_cover_rgba, resize_png, Cover};
pub use cue::{parse_cue_file, CueSheet, CueTrack};
pub use dedupe::{fidelity_score, find_duplicates, DuplicateGroup, DuplicateItem};
pub use lyrics::{lyrics_source, LyricSource};
pub use ncm::{decode_to, is_ncm, NcmMeta};
pub use playlists::{LocalPlaylist, PlaylistStore, TrackKey};
pub use scan::{
    read_catalog_track, read_track, scan, scan_catalog, scan_catalog_until_cancelled,
    scan_multi_catalog_until_cancelled,
};
pub use tag::{batch_write_album_tags, embed_track_metadata, write_track_tags, TrackTagPatch};

use forma_audio::AudioSpec;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub online_album_id: Option<String>,
    pub album_artist: Option<String>,
    pub published: Option<i64>,
    pub track_no: u32,
    pub disc_no: u32,
    pub genre: Option<String>,
    pub cue_start: Option<f64>,
    pub cue_end: Option<f64>,
    pub rg_track_gain: Option<f32>,
    pub rg_track_peak: Option<f32>,
    pub rg_album_gain: Option<f32>,
    pub rg_album_peak: Option<f32>,
    pub dr: Option<u8>,
    pub duration: f64,
    pub spec: AudioSpec,
    pub lossless: bool,
    pub cover: Option<Cover>,
}

impl Track {
    /// Returns `true` for DSD or lossless PCM sources exceeding CD resolution (48 kHz or 16 bit).
    pub fn is_hires(&self) -> bool {
        self.spec.codec.starts_with("DSD")
            || (self.lossless && (self.spec.sample_rate > 48_000 || self.spec.bit_depth > 16))
    }

    pub fn replay_gain(&self) -> forma_audio::TrackReplayGain {
        forma_audio::TrackReplayGain {
            track_gain_db: self.rg_track_gain,
            track_peak: self.rg_track_peak,
            album_gain_db: self.rg_album_gain,
            album_peak: self.rg_album_peak,
        }
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
pub struct AlbumManifest {
    pub id: String,
    pub name: String,
    pub artist: String,
    pub published: Option<i64>,
    pub tracks: Vec<AlbumEntry>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AlbumEntry {
    pub id: String,
    pub file: String,
    pub title: String,
    pub artist: String,
}

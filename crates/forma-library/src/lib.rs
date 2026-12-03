//! Local music library: recursive scan, tags, embedded covers, lyric sources.
//! Deliberately GPUI-free and AGPL-free: lyric *parsing* lives in the app crate.

pub mod cover;
pub mod lyrics;
pub mod ncm;
pub mod scan;

pub use cover::{cover_rgba, resize_png, Cover};
pub use lyrics::{lyrics_source, LyricSource};
pub use ncm::{decode_to, is_ncm, NcmMeta};
pub use scan::{read_track, scan};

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
    pub duration: f64,
    pub spec: AudioSpec,
    pub lossless: bool,
    pub cover: Option<Cover>,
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

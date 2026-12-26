//! Index download provenance alongside the local catalog. Only verified
//! provider IDs can replace an online request, never a filename/title match.
use crate::netease::{OnlineSong, Quality, download_root, local_album_id, valid_online_id};
use forma_library::{AlbumManifest, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Receipt {
    provider: String,
    id: String,
    quality: Quality,
    bytes: u64,
    modified_ns: Option<u128>,
}

fn modified(meta: &std::fs::Metadata) -> Option<u128> {
    meta.modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_nanos())
}

pub(crate) fn receipt_path(path: &Path) -> PathBuf {
    let mut file = path.as_os_str().to_owned();
    file.push(".forma.json");
    PathBuf::from(file)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, limit: u64) -> Option<T> {
    let f = std::fs::File::open(path).ok()?;
    if f.metadata().ok()?.len() > limit {
        return None;
    }
    serde_json::from_reader(io::BufReader::new(f.take(limit + 1))).ok()
}

pub(crate) fn write_receipt(
    path: &Path,
    provider: &str,
    id: &str,
    quality: Quality,
) -> io::Result<()> {
    let meta = path.metadata()?;
    let receipt = Receipt {
        provider: provider.into(),
        id: id.into(),
        quality,
        bytes: meta.len(),
        modified_ns: modified(&meta),
    };
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    tmp.write_all(&serde_json::to_vec(&receipt)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(receipt_path(path))
        .map_err(|e| e.error)?;
    Ok(())
}

#[derive(Debug)]
pub(crate) struct Item {
    pub index: usize,
    pub provider: &'static str,
    pub id: Option<String>,
    pub quality: Option<Quality>,
    pub bytes: u64,
    modified_ns: Option<u128>,
    duration: f64,
}

impl Item {
    pub fn exists(&self, path: &Path) -> bool {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.len() == self.bytes && modified(&m) == self.modified_ns)
    }
}

#[derive(Default)]
pub(crate) struct Index {
    pub items: Vec<Item>,
    pub bytes: u64,
    by_id: HashMap<&'static str, HashMap<String, Vec<usize>>>,
}

pub(crate) fn single_identity(path: &Path, provider: &str) -> Option<(String, Quality)> {
    let meta = path.metadata().ok()?;
    let receipt: Receipt = read_json(&receipt_path(path), 4096)?;
    (receipt.provider == provider
        && valid_online_id(provider, &receipt.id)
        && receipt.bytes == meta.len()
        && receipt.modified_ns == modified(&meta))
    .then_some((receipt.id, receipt.quality))
}

fn album_files(dir: &Path, provider: &str) -> HashMap<String, String> {
    let mut files = HashMap::new();
    let Some(album_id) = dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|id| valid_online_id(provider, id))
    else {
        return files;
    };
    let Some(manifest) = read_json::<AlbumManifest>(&dir.join("forma-album.json"), 8 * 1024 * 1024)
    else {
        return files;
    };
    if manifest.id != local_album_id(provider, album_id) {
        return files;
    }
    for entry in manifest.tracks {
        if valid_online_id(provider, &entry.id) && files.insert(entry.file, entry.id).is_some() {
            return HashMap::new();
        }
    }
    files
}

impl Index {
    pub fn build(tracks: &[Track]) -> Self {
        let mut index = Self::default();
        let roots = crate::music_sources::CATALOG.map(|p| {
            (
                p.id,
                download_root(Path::new(""), p.id, "单曲"),
                download_root(Path::new(""), p.id, "专辑"),
            )
        });
        let mut albums = HashMap::new();
        for (i, t) in tracks.iter().enumerate() {
            if t.cue_start.is_some() {
                continue;
            }
            let Some(parent) = t.path.parent() else {
                continue;
            };
            let Some((provider, is_album)) =
                roots.iter().find_map(|(provider, singles, collections)| {
                    if parent.ancestors().take(3).any(|dir| dir.ends_with(singles)) {
                        Some((*provider, false))
                    } else if t.online_album_id.is_some()
                        && parent.parent().is_some_and(|d| d.ends_with(collections))
                    {
                        Some((*provider, true))
                    } else {
                        None
                    }
                })
            else {
                continue;
            };
            let Ok(meta) = t.path.metadata() else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 {
                continue;
            }
            let (id, quality) = if is_album {
                let files = albums
                    .entry(parent)
                    .or_insert_with(|| album_files(parent, provider));
                let id = t
                    .path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| files.get(s));
                if receipt_path(&t.path).try_exists().unwrap_or(true) {
                    single_identity(&t.path, provider)
                        .filter(|(stored, _)| Some(stored) == id)
                        .unzip()
                } else {
                    (id.cloned(), None)
                }
            } else {
                single_identity(&t.path, provider).unzip()
            };
            let item = Item {
                index: i,
                provider,
                id,
                quality,
                bytes: meta.len(),
                modified_ns: modified(&meta),
                duration: t.duration,
            };
            if let Some(id) = &item.id {
                index
                    .by_id
                    .entry(provider)
                    .or_default()
                    .entry(id.clone())
                    .or_default()
                    .push(index.items.len());
            }
            index.bytes = index.bytes.saturating_add(item.bytes);
            index.items.push(item);
        }
        for copies in index
            .by_id
            .values_mut()
            .flat_map(|songs| songs.values_mut())
            .filter(|v| v.len() > 1)
        {
            copies.sort_by_key(|&i| {
                let item = &index.items[i];
                let t = &tracks[item.index];
                std::cmp::Reverse((
                    t.lossless,
                    t.spec.sample_rate,
                    t.spec.bit_depth,
                    item.quality,
                ))
            });
        }
        index
    }

    pub fn item_at(&self, track: usize) -> Option<&Item> {
        // Index items are appended in catalog order, with non-downloads omitted.
        let slot = self.items.binary_search_by_key(&track, |i| i.index).ok()?;
        self.items.get(slot)
    }

    pub fn copies(&self, song: &OnlineSong) -> impl Iterator<Item = &Item> {
        let duration = song.duration;
        self.by_id
            .get(song.provider.as_str())
            .and_then(|songs| songs.get(&song.id))
            .into_iter()
            .flatten()
            .filter_map(|&i| self.items.get(i))
            .filter(move |item| {
                duration <= 0.
                    || item.duration <= 0.
                    || (duration - item.duration).abs() <= (duration * 0.035).max(2.)
            })
    }

    pub fn duplicate(&self, item: &Item) -> bool {
        item.id.as_ref().is_some_and(|id| {
            self.by_id
                .get(item.provider)
                .and_then(|songs| songs.get(id))
                .is_some_and(|copies| copies.len() > 1)
        })
    }

    pub fn lookup(&self, song: &OnlineSong) -> Option<&Item> {
        self.copies(song).next()
    }
}

//! Local custom playlists, favorites (`♥`), atomic JSON persistence, and `.m3u8` import/export.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::Track;

/// Stable reference to a local library track (supports both standalone files and CUE split tracks).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackKey {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cue_start: Option<f64>,
}

impl TrackKey {
    pub fn from_track(track: &Track) -> Self {
        Self::new(&track.path, track.cue_start)
    }

    pub fn new(path: &Path, cue_start: Option<f64>) -> Self {
        Self {
            path: normalize_path_key(path),
            cue_start,
        }
    }

    pub fn matches_track(&self, track: &Track) -> bool {
        if self.path != normalize_path_key(&track.path) {
            return false;
        }
        match (self.cue_start, track.cue_start) {
            (Some(a), Some(b)) => (a - b).abs() < 0.05,
            (None, None) => true,
            _ => false,
        }
    }
}

fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        raw.replace('/', "\\").to_lowercase()
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalPlaylist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: Option<PathBuf>,
    #[serde(default)]
    pub tracks: Vec<TrackKey>,
    #[serde(default)]
    pub created_ms: i64,
    #[serde(default)]
    pub updated_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaylistStore {
    #[serde(default)]
    pub favorites: Vec<TrackKey>,
    #[serde(default)]
    pub playlists: Vec<LocalPlaylist>,
    #[serde(default)]
    next_seq: u64,
}

impl PlaylistStore {
    pub fn load(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建歌单目录失败: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| format!("序列化歌单失败: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写入临时歌单失败: {e}"))?;
        std::fs::rename(&tmp, path).or_else(|_| {
            std::fs::write(path, json.as_bytes()).map_err(|e| format!("保存歌单失败: {e}"))
        })
    }

    pub fn is_favorite(&self, key: &TrackKey) -> bool {
        self.favorites.iter().any(|k| k == key)
    }

    /// Toggles favorite status and returns the new favorite state (`true` = now favorited).
    pub fn toggle_favorite(&mut self, key: TrackKey) -> bool {
        if let Some(pos) = self.favorites.iter().position(|k| k == &key) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.insert(0, key);
            true
        }
    }

    pub fn create_playlist(&mut self, name: impl Into<String>) -> String {
        let trimmed = name.into().trim().to_string();
        let name = if trimmed.is_empty() {
            format!("新建歌单 {}", self.playlists.len() + 1)
        } else {
            trimmed
        };
        self.next_seq = self.next_seq.saturating_add(1);
        let ts = now_ms();
        let id = format!("pl-{ts}-{}", self.next_seq);
        self.playlists.push(LocalPlaylist {
            id: id.clone(),
            name,
            description: String::new(),
            folder: String::new(),
            cover: None,
            tracks: Vec::new(),
            created_ms: ts,
            updated_ms: ts,
        });
        id
    }

    pub fn rename_playlist(&mut self, id: &str, name: impl Into<String>) -> bool {
        let trimmed = name.into().trim().to_string();
        if trimmed.is_empty() {
            return false;
        }
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        pl.name = trimmed;
        pl.updated_ms = now_ms();
        true
    }

    pub fn delete_playlist(&mut self, id: &str) -> bool {
        let before = self.playlists.len();
        self.playlists.retain(|p| p.id != id);
        self.playlists.len() != before
    }

    /// Appends `key` to playlist `id` if not already present. Returns `true` if added.
    pub fn add_track(&mut self, id: &str, key: TrackKey) -> bool {
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        if pl.tracks.iter().any(|k| k == &key) {
            return false;
        }
        pl.tracks.push(key);
        pl.updated_ms = now_ms();
        true
    }

    pub fn remove_track(&mut self, id: &str, index: usize) -> bool {
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        if index >= pl.tracks.len() {
            return false;
        }
        pl.tracks.remove(index);
        pl.updated_ms = now_ms();
        true
    }

    pub fn move_track(&mut self, id: &str, from: usize, to: usize) -> bool {
        let Some(pl) = self.playlists.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        if from >= pl.tracks.len() || to >= pl.tracks.len() || from == to {
            return false;
        }
        let item = pl.tracks.remove(from);
        pl.tracks.insert(to, item);
        pl.updated_ms = now_ms();
        true
    }

    /// Resolves a list of [`TrackKey`]s into indices into the active `tracks` slice.
    pub fn resolve_indices(keys: &[TrackKey], tracks: &[Track]) -> Vec<usize> {
        if keys.is_empty() || tracks.is_empty() {
            return Vec::new();
        }
        if keys.len() <= 2 || tracks.len() <= 16 {
            let mut out = Vec::with_capacity(keys.len());
            for key in keys {
                if let Some(idx) = tracks.iter().position(|t| key.matches_track(t)) {
                    out.push(idx);
                }
            }
            return out;
        }
        // Build an O(N) path lookup table once so resolving K playlist entries is O(N + K)
        // instead of O(K * N) with millions of String allocations.
        let mut by_path: std::collections::HashMap<String, Vec<(Option<f64>, usize)>> =
            std::collections::HashMap::with_capacity(tracks.len());
        for (idx, t) in tracks.iter().enumerate() {
            by_path
                .entry(normalize_path_key(&t.path))
                .or_default()
                .push((t.cue_start, idx));
        }
        let mut out = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(candidates) = by_path.get(&key.path) else {
                continue;
            };
            let found = candidates.iter().find_map(|&(cue, idx)| match (key.cue_start, cue) {
                (None, None) => Some(idx),
                (Some(a), Some(b)) if (a - b).abs() < 0.05 => Some(idx),
                _ => None,
            });
            if let Some(idx) = found {
                out.push(idx);
            }
        }
        out
    }

    /// Exports a playlist (or favorites when `playlist_id == None`) to UTF-8 `.m3u8`.
    pub fn export_m3u8(
        &self,
        playlist_id: Option<&str>,
        tracks: &[Track],
        out_path: &Path,
    ) -> Result<usize, String> {
        let keys = match playlist_id {
            Some(id) => self
                .playlists
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.tracks.as_slice())
                .ok_or_else(|| "找不到目标歌单".to_string())?,
            None => self.favorites.as_slice(),
        };
        let mut lines = vec!["#EXTM3U".to_string()];
        let mut count = 0usize;
        for idx in Self::resolve_indices(keys, tracks) {
            let t = &tracks[idx];
            lines.push(format!(
                "#EXTINF:{},{} - {}",
                t.duration.round() as i64,
                t.artist,
                t.title
            ));
            lines.push(t.path.to_string_lossy().into_owned());
            count += 1;
        }
        let payload = format!("{}\n", lines.join("\n"));
        std::fs::write(out_path, payload.as_bytes()).map_err(|e| format!("导出 M3U8 失败: {e}"))?;
        Ok(count)
    }

    /// Parses an `.m3u` / `.m3u8` playlist file and resolves entries relative to the playlist directory.
    pub fn import_m3u8(path: &Path) -> Result<(String, Vec<TrackKey>), String> {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("读取 M3U8 失败: {e}"))?;
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("导入歌单")
            .to_string();
        let mut keys = Vec::new();
        for line in raw.lines() {
            let trimmed = line.trim().trim_start_matches('\u{feff}');
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let p = PathBuf::from(trimmed);
            let resolved = if p.is_absolute() { p } else { base_dir.join(p) };
            let key = TrackKey::new(&resolved, None);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        Ok((name, keys))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlists_and_favorites_roundtrip_json_and_m3u8() {
        let dir = std::env::temp_dir().join("forma_lib_playlists_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let json_path = dir.join("playlists.json");
        let k1 = TrackKey::new(Path::new("D:\\Music\\A.flac"), None);
        let k2 = TrackKey::new(Path::new("D:\\Music\\B.flac"), Some(120.5));

        let mut store = PlaylistStore::default();
        assert!(store.toggle_favorite(k1.clone()));
        assert!(store.is_favorite(&k1));
        assert!(!store.toggle_favorite(k1.clone()));
        assert!(store.toggle_favorite(k1.clone()));

        let pl_id = store.create_playlist("深夜 Hi-Fi");
        assert!(store.add_track(&pl_id, k1.clone()));
        assert!(!store.add_track(&pl_id, k1.clone()));
        assert!(store.add_track(&pl_id, k2.clone()));
        assert!(store.move_track(&pl_id, 1, 0));
        assert!(store.rename_playlist(&pl_id, "深夜试音"));

        store.save(&json_path).expect("save playlists");
        let loaded = PlaylistStore::load(&json_path);
        assert_eq!(loaded.favorites, vec![k1.clone()]);
        assert_eq!(loaded.playlists.len(), 1);
        assert_eq!(loaded.playlists[0].name, "深夜试音");
        assert_eq!(loaded.playlists[0].tracks, vec![k2, k1]);

        let m3u = dir.join("深夜试音.m3u8");
        std::fs::write(&m3u, "#EXTM3U\n#EXTINF:240,Aimer - 01\nD:\\Music\\A.flac\n").unwrap();
        let (imported_name, imported_keys) = PlaylistStore::import_m3u8(&m3u).unwrap();
        assert_eq!(imported_name, "深夜试音");
        assert_eq!(imported_keys.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

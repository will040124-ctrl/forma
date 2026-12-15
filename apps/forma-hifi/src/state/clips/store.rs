//! Clips contain source references, never exported audio. Time is relative to
//! the CUE track and is independent of the currently selected lyric source.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};

const MAX_FILE: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Source {
    pub path: PathBuf,
    pub cue_start: Option<f64>,
    pub cue_end: Option<f64>,
    pub title: String,
    pub artist: String,
    pub duration: f64,
    bytes: u64,
    modified: Option<u64>,
}

impl Source {
    pub fn read(t: &Track) -> io::Result<Self> {
        let m = std::fs::metadata(&t.path)?;
        if !m.is_file() || !t.duration.is_finite() || t.duration < MIN_SPAN {
            return Err(io::Error::other("not a seekable local file"));
        }
        Ok(Self {
            path: t.path.clone(),
            cue_start: t.cue_start,
            cue_end: t.cue_end,
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration: t.duration,
            bytes: m.len(),
            modified: m
                .modified()
                .ok()
                .and_then(|x| x.duration_since(UNIX_EPOCH).ok())
                .map(|x| x.as_nanos() as u64),
        })
    }
    pub fn identifies(&self, t: &Track) -> bool {
        self.path == t.path
            && cue_matches(self.cue_start, t.cue_start)
            && cue_matches(self.cue_end, t.cue_end)
    }
    pub fn current(&self, t: &Track) -> bool {
        self.identifies(t)
            && (self.duration - t.duration).abs() < 0.001
            && Self::read(t).is_ok_and(|s| s.bytes == self.bytes && s.modified == self.modified)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Clip {
    pub source: Source,
    pub name: String,
    pub note: String,
    pub a: f64,
    pub b: f64,
    pub scene: Option<SavedScene>,
    /// An optional thumbnail of normalized RMS levels. No samples or audio.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub envelope: Vec<u8>,
}
impl Clip {
    fn valid(&self) -> bool {
        let s = &self.source;
        s.duration.is_finite()
            && !s.path.as_os_str().is_empty()
            && self.a >= 0.
            && self.b <= s.duration
            && self.b - self.a >= MIN_SPAN - 1e-6
            && !self.name.trim().is_empty()
    }
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{} · {} – {}",
            self.source.title,
            stamp(self.a),
            stamp(self.b)
        );
        if let Some(s) = &self.scene {
            text.push_str(&format!(
                " · {} V{}",
                s.scene().0.name_zh(),
                s.performance.version.max(1)
            ));
        }
        text
    }
    pub fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let text = format!(
            "{} {} {} {} {}",
            self.name,
            self.note,
            self.source.title,
            self.source.artist,
            self.scene.as_ref().map_or("", |s| s.scene().0.name_zh())
        )
        .to_lowercase();
        query.split_whitespace().all(|q| text.contains(q))
    }
}

#[derive(Default)]
pub(super) struct Collection {
    path: Option<PathBuf>,
    pub items: Vec<Clip>,
    pub read_failed: bool,
}

fn load(path: &Path) -> io::Result<Vec<Clip>> {
    let mut data = Vec::new();
    match std::fs::File::open(path) {
        Ok(f) => {
            f.take(MAX_FILE + 1).read_to_end(&mut data)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    }
    if data.len() as u64 > MAX_FILE {
        return Err(io::Error::other("clip size limit"));
    }
    let clips: Vec<Clip> = serde_json::from_slice(&data)?;
    if clips.iter().any(|c| !c.valid()) {
        return Err(io::Error::other("invalid clip"));
    }
    Ok(clips)
}
impl Collection {
    pub fn open(path: Option<PathBuf>) -> Self {
        let list = path.as_deref().map(load).transpose();
        Self {
            path,
            read_failed: list.is_err(),
            items: list.ok().flatten().unwrap_or_default(),
        }
    }
    // Commit only after the replacement has reached disk. A partial read
    // must never let a subsequent edit silently erase earlier collections.
    pub fn commit(&mut self, clips: Vec<Clip>) -> io::Result<()> {
        if self.read_failed || clips.iter().any(|c| !c.valid()) {
            return Err(io::Error::other("invalid clip collection"));
        }
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("profile unavailable"))?;
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("profile directory"))?;
        std::fs::create_dir_all(dir)?;
        let bytes = serde_json::to_vec(&clips)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(io::Error::other("clip size limit"));
        }
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|e| e.error)?;
        self.items = clips;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics_page::LyricStyle;

    fn sample() -> Clip {
        let mut scene = SavedScene::new(LyricStyle::Coast, LyricStyle::Coast.paired_backdrop(), 44);
        scene.performance.version = 2;
        Clip {
            name: "第二遍副歌".into(),
            note: "桥段 Guitar".into(),
            a: 2.45,
            b: 11.87,
            scene: Some(scene),
            envelope: vec![0, 12, 87, 101, 255],
            source: Source {
                path: "album.flac".into(),
                cue_start: Some(17.),
                cue_end: Some(32.),
                title: "天光".into(),
                artist: "Forma".into(),
                duration: 15.,
                bytes: 3200,
                modified: None,
            },
        }
    }
    #[test]
    fn saved_clip_retains_cue_relative_position_notes_and_scene() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("clips.json");
        let mut db = Collection::open(Some(path.clone()));
        let c = sample();
        db.commit(vec![c.clone()]).unwrap();
        let db = Collection::open(Some(path));
        let loaded = &db.items[0];
        assert_eq!(loaded.source, c.source);
        assert_eq!((loaded.a, loaded.b), (2.45, 11.87));
        assert!(loaded.matches("天光 副歌 guitar"));
        assert_eq!(loaded.scene, c.scene);
        assert!(!loaded.matches("天光 钢琴"));
    }
    #[test]
    fn invalid_edit_or_corrupt_profile_never_overwrites_the_collection() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("clips.json");
        let mut db = Collection::open(Some(path.clone()));
        db.commit(vec![sample()]).unwrap();
        let mut bad = sample();
        bad.b = bad.a;
        assert!(db.commit(vec![bad]).is_err());
        assert_eq!(load(&path).unwrap()[0].b, 11.87);
        std::fs::write(&path, b"unfinished").unwrap();
        let mut db = Collection::open(Some(path.clone()));
        assert!(db.commit(vec![sample()]).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"unfinished");
    }
    #[cfg(windows)]
    #[test]
    fn file_replacement_and_cue_siblings_require_relink() {
        let mut t = crate::hub::native_preview::demo_track();
        let f = tempfile::NamedTempFile::new().unwrap();
        t.path = f.path().to_owned();
        t.duration = 45.;
        t.cue_start = Some(1.);
        let original = Source::read(&t).unwrap();
        assert!(original.current(&t));
        t.cue_start = Some(47.);
        assert!(!original.current(&t));
        t.cue_start = Some(1.);
        std::fs::write(&t.path, b"replacement").unwrap();
        assert!(!original.current(&t));
    }
}

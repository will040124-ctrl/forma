//! Device-only saves. The existing library owns local favourites. Platform
//! identifiers are scoped by provider, so another account with the same ID is
//! never used by accident. No cookies or resolved media URLs are persisted.
use super::*;
use crate::netease::OnlineSong;
use std::io::{self, Write};

const MAX_FILE: u64 = 16 * 1024 * 1024;
#[derive(Default)]
pub(super) struct Collection {
    songs: Vec<OnlineSong>,
    path: Option<PathBuf>,
    unreadable: bool,
}
impl Collection {
    pub(super) fn load() -> Self {
        Self::open(app_profile_dir().map(|dir| dir.join("saved-tracks.json")))
    }
    fn open(path: Option<PathBuf>) -> Self {
        let Some(ref file) = path else {
            return Self::default();
        };
        let read = || -> io::Result<Vec<OnlineSong>> {
            let f = std::fs::File::open(file)?;
            if f.metadata()?.len() > MAX_FILE {
                return Err(io::Error::other("collection size"));
            }
            Ok(serde_json::from_reader(io::BufReader::new(f))?)
        };
        match read() {
            Ok(songs) => Self {
                path,
                songs,
                unreadable: false,
            },
            Err(err) => Self {
                path,
                unreadable: err.kind() != io::ErrorKind::NotFound,
                ..Default::default()
            },
        }
    }
    fn toggle(&mut self, mut song: OnlineSong) -> io::Result<bool> {
        if self.unreadable || song.provider.is_empty() || song.id.is_empty() {
            return Err(io::Error::other(
                "unreadable collection or missing track ID",
            ));
        }
        let mut next = self.songs.clone();
        let liked = if let Some(i) = next
            .iter()
            .position(|s| s.provider == song.provider && s.id == song.id)
        {
            next.remove(i);
            false
        } else {
            if !song.duration.is_finite() {
                song.duration = 0.;
            }
            next.insert(0, song);
            true
        };
        if let Some(path) = &self.path {
            let dir = path
                .parent()
                .ok_or_else(|| io::Error::other("profile location"))?;
            std::fs::create_dir_all(dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            {
                let mut writer = io::BufWriter::new(&mut tmp);
                serde_json::to_writer(&mut writer, &next)?;
                writer.flush()?;
            }
            if tmp.as_file().metadata()?.len() > MAX_FILE {
                return Err(io::Error::other("collection size"));
            }
            tmp.as_file().sync_all()?;
            tmp.persist(path).map_err(|e| e.error)?;
        } else if !cfg!(test) {
            return Err(io::Error::other("profile location"));
        }
        self.songs = next;
        Ok(liked)
    }
}

impl AppState {
    pub(crate) fn saved_online(&self) -> &[OnlineSong] {
        &self.collection.songs
    }
    pub(crate) fn saved_song(&self, provider: Option<&str>, id: &str) -> bool {
        self.saved_online()
            .iter()
            .any(|s| Some(s.provider.as_str()) == provider && s.id == id)
    }
    pub(crate) fn toggle_saved_song(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        match self.collection.toggle(song) {
            Ok(liked) => {
                self.like_pop_gen = self.like_pop_gen.wrapping_add(1);
                self.show_toast(
                    if liked {
                        "已加入本机收藏"
                    } else {
                        "已从本机收藏移除"
                    },
                    if liked {
                        0xe35e63
                    } else {
                        self.palette().text_muted
                    },
                    cx,
                );
            }
            Err(_) => self.show_toast(
                "收藏文件不可读或无法写入，已保留原文件",
                self.palette().error,
                cx,
            ),
        }
    }
    pub(crate) fn mixed_collection(&self) -> Vec<QueueTrack> {
        let mut saved = Vec::new();
        let mut local = self
            .resolved_favorite_indices()
            .into_iter()
            .filter_map(|i| self.tracks.get(i))
            .map(|song| QueueTrack::Local(song.path.clone(), song.cue_start));
        let mut online = self.saved_online().iter().cloned().map(QueueTrack::Online);
        while let Some(item) = online.next() {
            saved.push(item);
            saved.extend(local.next());
        }
        saved.extend(local);
        saved
    }
    pub(crate) fn toggle_like_current(&mut self, cx: &mut Context<Self>) {
        if self.now_online.is_some() {
            if let Some(song) = self.current_online_song() {
                self.toggle_saved_song(song, cx)
            }
        } else if let Some(i) = self.selected {
            self.toggle_local_favorite(i, cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;
    #[test]
    fn saves_are_local_atomic_and_platform_scoped() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("favorites.json");
        let mut c = Collection::open(Some(f.clone()));
        let a = fixture("netease", "1", "远灯", "秋", 110.);
        let b = fixture("qq", "1", "远灯", "秋", 110.);
        assert!(c.toggle(a.clone()).unwrap());
        assert!(c.toggle(b).unwrap());
        let mut saved = Collection::open(Some(f.clone()));
        assert_eq!(saved.songs.len(), 2);
        assert!(!saved.toggle(a.clone()).unwrap());
        assert_eq!(saved.songs[0].provider, "qq");
        std::fs::write(&f, b"invalid").unwrap();
        let mut broken = Collection::open(Some(f.clone()));
        assert!(broken.toggle(a).is_err());
        assert_eq!(std::fs::read(f).unwrap(), b"invalid");
    }
}

//! Optional summaries persist independently of the director's 128-item detailed
//! cache. A file version change invalidates only that recording and its CUE slices.
use super::{Profile, Source};
use crate::music_map::{MusicMap, playback};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) fn root() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("forma-hifi"))
}

impl Source {
    pub(super) fn file(&self, folder: &Path) -> PathBuf {
        let mut key = Sha256::new();
        key.update(self.path.as_os_str().as_encoded_bytes());
        key.update(self.start.to_le_bytes());
        key.update(self.seconds.to_le_bytes());
        folder.join(format!("{:x}.json", key.finalize()))
    }
    pub(super) fn stamp(&self) -> Option<String> {
        playback::cache_path(Path::new(""), &self.path, self.start, self.seconds)?
            .into_os_string()
            .into_string()
            .ok()
    }
    pub(super) fn load(&self, folder: &Path) -> Option<Profile> {
        self.load_path(&self.file(folder))
    }
    pub(super) fn load_path(&self, path: &Path) -> Option<Profile> {
        let mut data = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(2048)
            .read_to_end(&mut data)
            .ok()?;
        let (stamp, p): (String, Profile) = serde_json::from_slice(&data).ok()?;
        (p.valid() && stamp == self.stamp()?).then_some(p)
    }
    fn store(&self, folder: &Path, stamp: &str, p: Profile) -> Option<()> {
        fs::create_dir_all(folder).ok()?;
        let mut temp = tempfile::NamedTempFile::new_in(folder).ok()?;
        temp.write_all(&serde_json::to_vec(&(stamp, p)).ok()?)
            .ok()?;
        temp.persist(self.file(folder)).ok()?;
        Some(())
    }
    pub(super) fn analyze(
        &self,
        base: Option<&Path>,
        full: bool,
        stop: &AtomicBool,
    ) -> (Option<Profile>, Option<MusicMap>) {
        if stop.load(Ordering::Relaxed) {
            return (None, None);
        }
        let folder = base.map(|p| p.join("sonic-v1"));
        if !full && let Some(p) = folder.as_deref().and_then(|dir| self.load(dir)) {
            return (Some(p), None);
        }
        let stamp = self.stamp();
        let rhythm = base.map(|p| p.join("rhythm-v2"));
        let Some(map) = playback::cached(
            rhythm.as_deref(),
            &self.path,
            self.start,
            self.seconds,
            stop,
        ) else {
            return (None, None);
        };
        if stop.load(Ordering::Relaxed) || stamp != self.stamp() {
            return (None, None);
        }
        let profile = map.profile();
        if let (Some(dir), Some(version), Some(p)) = (folder, stamp, profile) {
            self.store(&dir, &version, p);
        }
        (profile, Some(map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary_respects_cancel_cue_and_metadata_and_repairs_corruption() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sample.wav");
        forma_audio::decode::tests_support::write_wav(&file, 44100, 5.);
        let a = Source {
            path: file.clone(),
            start: 0.,
            seconds: 2.,
        };
        let b = Source {
            start: 2.,
            ..a.clone()
        };
        let dir = tmp.path().join("sonic-v1");
        let run =
            |s: &Source, full, stop| s.analyze(Some(tmp.path()), full, &AtomicBool::new(stop));
        assert_eq!(run(&a, false, true), (None, None));
        let (profile, map) = run(&a, false, false);
        assert!(profile.is_some() && map.is_some());
        assert!(b.load(&dir).is_none());
        assert_eq!(run(&a, false, false), (profile, None));
        assert_eq!(run(&a, true, false), (profile, map));
        fs::write(a.file(&dir), b"truncated").unwrap();
        assert!(a.load(&dir).is_none());
        assert_eq!(run(&a, false, false).0, profile);
        forma_audio::decode::tests_support::write_wav(&file, 44100, 6.);
        assert!(a.load(&dir).is_none());
    }
}

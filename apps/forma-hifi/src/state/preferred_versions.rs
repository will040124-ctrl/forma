//! Device-only release choices. Playback state, artwork and account data stay out
//! of this file. Recording metadata is used only to replace a previous choice.
use super::{QueueTrack, app_profile_dir};
use crate::catalog::{matching_duration, recording_key};
use crate::netease::OnlineSong;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const FILE: &str = "preferred-versions-v1.json";
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Version {
    Local { path: String, cue_ms: Option<u64> },
    Online { provider: String, id: String },
}

fn path_key(path: &Path) -> String {
    forma_library::TrackKey::new(path, None).path
}

impl Version {
    fn of(track: &QueueTrack) -> Option<Self> {
        let version = match track {
            QueueTrack::Local(path, cue_start) => Self::Local {
                path: path_key(path),
                cue_ms: match cue_start {
                    Some(s) if s.is_finite() && *s >= 0. => Some((s * 1000.).round() as u64),
                    Some(_) => return None,
                    None => None,
                },
            },
            QueueTrack::Online(song) => Self::online(song),
        };
        version.valid().then_some(version)
    }

    fn online(song: &OnlineSong) -> Self {
        Self::Online {
            provider: song.provider.clone(),
            id: song.id.clone(),
        }
    }

    fn valid(&self) -> bool {
        let valid_id = |s: &str| !s.trim().is_empty() && !s.contains("://");
        match self {
            Self::Local { path, .. } => !path.is_empty(),
            Self::Online { provider, id } => valid_id(provider) && valid_id(id),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recording {
    key: Option<(String, String)>,
    duration: f64,
    #[serde(default)]
    split: bool,
    // Old entries are all preferred. A split-only entry has no preference.
    #[serde(default)]
    split_only: bool,
}

impl Recording {
    fn matches(&self, other: &Self) -> bool {
        self.key.is_some()
            && self.key == other.key
            && matching_duration(self.duration, other.duration)
    }
}

type Choices = HashMap<Version, Recording>;

fn read(path: &Path) -> io::Result<Choices> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Choices::new()),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::other(crate::i18n::text("首选版本文件过大", "Preferred versions file is too large")));
    }
    let entries: Vec<(Version, Recording)> = serde_json::from_slice(&bytes)?;
    let mut choices = Choices::with_capacity(entries.len());
    for (version, recording) in entries {
        if !version.valid()
            || recording.duration < 0.
            || choices.insert(version, recording).is_some()
        {
            return Err(io::Error::other(crate::i18n::text("首选版本记录无效", "Invalid preferred version data")));
        }
    }
    Ok(choices)
}

#[derive(Default)]
pub(super) struct Preferences {
    path: Option<PathBuf>,
    choices: Choices,
    unreadable: bool,
}

impl Preferences {
    pub(super) fn load() -> Self {
        Self::open(app_profile_dir().map(|dir| dir.join(FILE)))
    }

    fn open(path: Option<PathBuf>) -> Self {
        let loaded = path.as_deref().map(read).transpose();
        Self {
            path,
            unreadable: loaded.is_err(),
            choices: loaded.ok().flatten().unwrap_or_default(),
        }
    }

    pub(super) fn is_preferred(&self, track: &QueueTrack) -> bool {
        !self.choices.is_empty()
            && Version::of(track)
                .is_some_and(|v| self.choices.get(&v).is_some_and(|r| !r.split_only))
    }

    pub(super) fn is_preferred_online(&self, song: &OnlineSong) -> bool {
        !self.choices.is_empty()
            && self
                .choices
                .get(&Version::online(song))
                .is_some_and(|r| !r.split_only)
    }

    pub(super) fn split(&self, track: &QueueTrack) -> bool {
        !self.choices.is_empty()
            && Version::of(track).is_some_and(|v| self.choices.get(&v).is_some_and(|r| r.split))
    }

    pub(super) fn split_local(&self, track: &forma_library::Track) -> bool {
        !self.choices.is_empty()
            && self.split(&QueueTrack::Local(track.path.clone(), track.cue_start))
    }

    pub(super) fn split_online(&self, song: &OnlineSong) -> bool {
        !self.choices.is_empty()
            && self
                .choices
                .get(&Version::online(song))
                .is_some_and(|r| r.split)
    }

    pub(super) fn online_ids(
        &self,
        split: bool,
    ) -> std::collections::HashSet<crate::catalog::Identity> {
        self.choices
            .iter()
            .filter_map(|(id, r)| match id {
                Version::Online { provider, id } if r.split == split => {
                    Some((provider.clone(), id.clone()))
                }
                _ => None,
            })
            .collect()
    }

    pub(super) fn toggle_split(&mut self, track: &QueueTrack) -> io::Result<bool> {
        let version = Version::of(track).ok_or_else(|| io::Error::other(crate::i18n::text("缺少有效的歌曲标识", "Missing track ID")))?;
        let mut next = self.choices.clone();
        let mut recording = next.remove(&version).unwrap_or(Recording {
            key: None,
            duration: 0.,
            split: false,
            split_only: true,
        });
        recording.split = !recording.split;
        let split = recording.split;
        // Keep a newer choice in the original group when undoing a split.
        if split
            || (!recording.split_only && !next.values().any(|r| !r.split && r.matches(&recording)))
        {
            next.insert(version, recording);
        }
        self.commit(next)?;
        Ok(split)
    }

    pub(super) fn toggle(
        &mut self,
        track: &QueueTrack,
        title: &str,
        artist: &str,
        duration: f64,
    ) -> io::Result<bool> {
        let version = Version::of(track).ok_or_else(|| io::Error::other(crate::i18n::text("缺少有效的歌曲标识", "Missing track ID")))?;
        let mut next = self.choices.clone();
        let old = next.remove(&version);
        let split = old.as_ref().is_some_and(|r| r.split);
        let selected = old.as_ref().is_none_or(|r| r.split_only);
        if selected {
            let recording = Recording {
                split,
                split_only: false,
                key: recording_key(title, artist),
                duration: if duration.is_finite() && duration > 0. {
                    duration
                } else {
                    0.
                },
            };
            next.retain(|_, previous| split || previous.split || !previous.matches(&recording));
            next.insert(version, recording);
        } else if let Some(mut previous) = old.filter(|r| r.split) {
            previous.split_only = true;
            next.insert(version, previous);
        }
        self.commit(next)?;
        Ok(selected)
    }

    pub(super) fn relink(&mut self, old: &Path, new: &Path) -> Result<(), String> {
        if self.unreadable {
            return Err(crate::i18n::text("首选版本文件无法读取，已保留原文件", "Can’t read preferred versions. Your file was kept.").into());
        }
        let old = path_key(old);
        let new = path_key(new);
        if old == new
            || !self
                .choices
                .keys()
                .any(|v| matches!(v, Version::Local { path, .. } if *path == old))
        {
            return Ok(());
        }
        if new.is_empty() {
            return Err(crate::i18n::text("首选版本的新路径不能为空", "The new path can’t be empty").into());
        }
        let mut next = self.choices.clone();
        for version in self.choices.keys() {
            if let Version::Local { path, cue_ms } = version
                && *path == old
                && let Some(recording) = next.remove(version)
            {
                next.entry(Version::Local {
                    path: new.clone(),
                    cue_ms: *cue_ms,
                })
                .or_insert(recording);
            }
        }
        self.commit(next).map_err(|e| e.to_string())
    }

    fn commit(&mut self, next: Choices) -> io::Result<()> {
        if self.unreadable {
            return Err(io::Error::other(crate::i18n::text("首选版本文件无法读取，已保留原文件", "Can’t read preferred versions. Your file was kept.")));
        }
        if let Some(path) = &self.path {
            let dir = path
                .parent()
                .ok_or_else(|| io::Error::other(crate::i18n::text("找不到配置目录", "Settings folder unavailable")))?;
            std::fs::create_dir_all(dir)?;
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            {
                let mut writer = io::BufWriter::new(&mut temp);
                // JSON objects cannot use structured version IDs as keys.
                serde_json::to_writer(&mut writer, &next.iter().collect::<Vec<_>>())?;
                writer.flush()?;
            }
            if temp.as_file().metadata()?.len() > MAX_BYTES {
                return Err(io::Error::other(crate::i18n::text("首选版本文件过大", "Preferred versions file is too large")));
            }
            temp.as_file().sync_all()?;
            temp.persist(path).map_err(|e| e.error)?;
        } else if !cfg!(test) {
            return Err(io::Error::other("找不到配置目录"));
        }
        self.choices = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;

    fn online(provider: &str, id: &str) -> QueueTrack {
        let mut song = fixture(provider, id, "星火", "山", 200.);
        song.cover_url = Some("https://example.invalid/art?token=secret".into());
        QueueTrack::Online(song)
    }

    #[test]
    fn split_survives_restart_and_does_not_displace_an_independent_preference() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut prefs = Preferences::open(Some(path.clone()));
        let a = online("qq", "42");
        let b = online("netease", "42");
        assert!(prefs.toggle(&a, "星火", "山", 200.).unwrap());
        assert!(prefs.toggle_split(&a).unwrap());
        assert!(prefs.toggle(&b, "星火", "山", 200.).unwrap());
        let mut prefs = Preferences::open(Some(path));
        assert!(prefs.split(&a) && !prefs.split(&b));
        assert!(prefs.is_preferred(&a) && prefs.is_preferred(&b));
        assert!(!prefs.toggle_split(&a).unwrap());
        assert!(!prefs.is_preferred(&a) && prefs.is_preferred(&b));
        assert!(prefs.toggle_split(&a).unwrap());
        assert!(!prefs.is_preferred(&a));
        assert!(prefs.toggle(&a, "星火", "山", 200.).unwrap());
        assert!(!prefs.toggle(&a, "星火", "山", 200.).unwrap());
        assert!(prefs.split(&a));
    }

    #[test]
    fn replacement_and_removal_survive_restart_without_storing_online_payloads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let reopen = || Preferences::open(Some(path.clone()));
        let mut p = reopen();
        let local = QueueTrack::Local("song.flac".into(), None);
        let qq = online("qq", "42");
        let netease = online("netease", "42");
        assert!(p.toggle(&local, "星 火", "山 / 海", 200.).unwrap());
        assert!(p.toggle(&qq, "星火", "海、山", 201.).unwrap());
        let mut p = reopen();
        assert!(!p.is_preferred(&local));
        assert!(p.is_preferred(&qq));
        assert!(!p.is_preferred(&netease));
        assert!(p.is_preferred_online(&fixture("qq", "42", "", "", 0.)));
        assert!(!p.is_preferred_online(&fixture("netease", "42", "", "", 0.)));
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(!json.contains("https") && !json.contains("secret") && !json.contains("夏夜"));
        assert!(p.toggle(&netease, "星火", "山 / 海", 200.).unwrap());
        assert!(!p.is_preferred(&qq));
        assert!(reopen().is_preferred(&netease));
        // Removal uses the version ID even if its metadata has changed.
        assert!(!p.toggle(&netease, "", "", 0.).unwrap());
        assert!(reopen().choices.is_empty());
    }

    #[test]
    fn same_title_is_insufficient_to_displace_a_choice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut p = Preferences::open(Some(path.clone()));
        let rows = [
            ("星火", "山", 200.),
            ("星火 (Live)", "山", 200.),
            ("星火", "山", 207.),
            ("星火", "海", 200.),
            ("星火", "", 200.),
            ("星火", "", 200.),
            ("星火", "山", f64::NAN),
            ("星火", "山", 0.),
        ];
        for (i, (title, artist, duration)) in rows.into_iter().enumerate() {
            let track = online("qq", &i.to_string());
            assert!(p.toggle(&track, title, artist, duration).unwrap());
        }
        assert_eq!(Preferences::open(Some(path)).choices.len(), rows.len());
    }

    #[test]
    fn relink_preserves_all_cue_offsets_and_the_whole_file_as_distinct_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut p = Preferences::open(Some(path.clone()));
        let local = |name: &str, cue| QueueTrack::Local(name.into(), cue);
        let old = "old.flac";
        let new = "new.flac";
        let offsets = [None, Some(0.), Some(127.125)];
        for cue in offsets {
            assert!(p.toggle(&local(old, cue), "", "", 0.).unwrap());
        }
        assert!(p.toggle(&local(new, None), "", "", 0.).unwrap());
        assert!(p.toggle(&online("qq", "1"), "", "", 0.).unwrap());
        p.relink(Path::new(old), Path::new(new)).unwrap();
        let p = Preferences::open(Some(path));
        for cue in offsets {
            assert!(!p.is_preferred(&local(old, cue)));
            assert!(p.is_preferred(&local(new, cue)));
        }
        assert!(p.is_preferred(&local(new, Some(127.1250001))));
        assert!(!p.is_preferred(&local(new, Some(127.126))));
        assert!(p.is_preferred(&online("qq", "1")));
        assert_eq!(p.choices.len(), 4);
    }

    #[test]
    fn invalid_ids_and_corrupt_files_survive_without_any_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut p = Preferences::open(Some(path.clone()));
        for track in [
            online("qq", ""),
            online(" ", "42"),
            online("qq", "https://example.invalid/audio"),
            QueueTrack::Local("song.flac".into(), Some(f64::NAN)),
        ] {
            assert!(p.toggle(&track, "星火", "山", 200.).is_err());
        }
        assert!(!path.exists());
        for original in [
            "{",
            r#"[[{"Online":{"provider":"qq","id":""}},{"key":null,"duration":0}]]"#,
        ] {
            std::fs::write(&path, original).unwrap();
            let mut p = Preferences::open(Some(path.clone()));
            assert!(p.toggle(&online("qq", "42"), "星火", "山", 200.).is_err());
            assert!(p.relink(Path::new("a"), Path::new("b")).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[test]
    fn failed_atomic_replace_keeps_previous_choices_and_removes_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut p = Preferences::open(Some(path.clone()));
        let local = QueueTrack::Local("song.flac".into(), None);
        let qq = online("qq", "42");
        assert!(p.toggle(&local, "星火", "山", 200.).unwrap());
        let backup = dir.path().join("original");
        std::fs::rename(&path, &backup).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(p.toggle(&qq, "星火", "山", 200.).is_err());
        assert!(
            p.relink(Path::new("song.flac"), Path::new("new.flac"))
                .is_err()
        );
        assert!(p.is_preferred(&local));
        assert!(!p.is_preferred(&qq));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        assert!(Preferences::open(Some(backup)).is_preferred(&local));
    }
}

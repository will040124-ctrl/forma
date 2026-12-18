//! Explicit edition relationships. Filenames and CUE offsets remain the
//! original track identities for lyrics, scenes, favourites and playback.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Key {
    pub path: PathBuf,
    pub cue_us: Option<u64>,
}

impl Key {
    pub fn of(t: &Track) -> Self {
        Self {
            path: t.path.clone(),
            cue_us: t.cue_start.map(|s| (s * 1_000_000.).round() as u64),
        }
    }
    pub fn index(&self, s: &AppState) -> Option<usize> {
        s.find_local_track(&self.path, self.cue_us.map(|us| us as f64 / 1_000_000.))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Recording {
    members: Vec<Key>,
    preferred: Option<Key>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Alignment {
    sides: [Key; 2],
    offset_ms: i32,
    different: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Book {
    recordings: Vec<Recording>,
    alignments: Vec<Alignment>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Relation {
    Unknown,
    Same,
    Different,
}

impl Book {
    pub fn read(path: &Path) -> io::Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("missing profile directory"))?;
        std::fs::create_dir_all(parent)?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.flush()?;
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn suggested(&self, key: &Key) -> Option<&Key> {
        self.recordings
            .iter()
            .find(|group| group.members.contains(key))?
            .preferred
            .as_ref()
    }

    pub fn prefer(&mut self, key: &Key) {
        if let Some(group) = self.recordings.iter_mut().find(|g| g.members.contains(key)) {
            group.preferred = (group.preferred.as_ref() != Some(key)).then(|| key.clone());
        }
    }

    fn alignment(&self, keys: &[Key; 2]) -> Option<usize> {
        self.alignments
            .iter()
            .position(|a| a.sides == *keys || (a.sides[0] == keys[1] && a.sides[1] == keys[0]))
    }

    pub fn offset(&self, keys: &[Key; 2]) -> i32 {
        let Some(index) = self.alignment(keys) else {
            return 0;
        };
        let item = &self.alignments[index];
        let value = item.offset_ms.clamp(-MAX_OFFSET, MAX_OFFSET);
        if item.sides[0] == keys[0] {
            value
        } else {
            -value
        }
    }

    pub fn set_offset(&mut self, keys: &[Key; 2], offset_ms: i32) {
        let different = self.relation(keys) == Relation::Different;
        if let Some(index) = self.alignment(keys) {
            self.alignments.swap_remove(index);
        }
        if offset_ms != 0 || different {
            self.alignments.push(Alignment {
                sides: keys.clone(),
                offset_ms: offset_ms.clamp(-MAX_OFFSET, MAX_OFFSET),
                different,
            });
        }
    }

    pub fn relation(&self, keys: &[Key; 2]) -> Relation {
        if self
            .recordings
            .iter()
            .any(|g| keys.iter().all(|k| g.members.contains(k)))
        {
            Relation::Same
        } else if self
            .alignment(keys)
            .is_some_and(|i| self.alignments[i].different)
        {
            Relation::Different
        } else {
            Relation::Unknown
        }
    }

    pub fn classify(&mut self, keys: &[Key; 2], relation: Relation) {
        if keys[0] == keys[1] || self.relation(keys) == relation {
            return;
        }
        let offset_ms = self.offset(keys);
        if let Some(index) = self.alignment(keys) {
            self.alignments.swap_remove(index);
        }
        if offset_ms != 0 || relation == Relation::Different {
            self.alignments.push(Alignment {
                sides: keys.clone(),
                offset_ms,
                different: relation == Relation::Different,
            });
        }
        if relation == Relation::Same {
            // Only an explicit join may connect two sets of editions.
            let mut joined = Recording::default();
            for key in keys {
                if let Some(at) = self.recordings.iter().position(|g| g.members.contains(key)) {
                    let mut group = self.recordings.swap_remove(at);
                    joined.members.append(&mut group.members);
                    joined.preferred = joined.preferred.or(group.preferred);
                } else {
                    joined.members.push(key.clone());
                }
            }
            for link in &mut self.alignments {
                if link.sides.iter().all(|k| joined.members.contains(k)) {
                    link.different = false;
                }
            }
            self.recordings.push(joined);
        } else {
            // Splitting detaches only B from A's recording. Never erase
            // choices made for a separate recording containing B.
            if let Some(group) = self
                .recordings
                .iter_mut()
                .find(|g| keys.iter().all(|k| g.members.contains(k)))
            {
                group.members.retain(|k| *k != keys[1]);
                if group.preferred.as_ref() == Some(&keys[1]) {
                    group.preferred = None;
                }
                self.recordings.retain(|g| g.members.len() >= 2);
            }
        }
    }

    pub fn relink(&mut self, old: &Path, new: &Path) -> bool {
        let mut changed = false;
        for key in self
            .recordings
            .iter_mut()
            .flat_map(|g| g.members.iter_mut().chain(g.preferred.iter_mut()))
            .chain(self.alignments.iter_mut().flat_map(|a| a.sides.iter_mut()))
        {
            if key.path == old {
                key.path = new.to_path_buf();
                changed = true;
            }
        }
        changed
    }
}

//! Session-local filters and bounded edits of the existing download ledger.
//! This module never starts a worker or touches the user's media.
use super::{Manager, Phase, Target, Task, View};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    All,
    Active,
    Queued,
    Paused,
    Failed,
    Partial,
    Complete,
    Cancelled,
}

impl Status {
    pub const VALUES: [Self; 8] = [
        Self::All,
        Self::Active,
        Self::Queued,
        Self::Paused,
        Self::Failed,
        Self::Partial,
        Self::Complete,
        Self::Cancelled,
    ];

    pub fn review(self) -> bool {
        matches!(self, Self::Paused | Self::Failed | Self::Partial)
    }
}

#[derive(Default)]
pub(crate) struct Scope {
    pub status: Status,
    pub provider: Option<&'static str>,
    pub query: String,
}

impl Scope {
    pub fn filtered(&self) -> bool {
        self.status != Status::All || self.provider.is_some() || !self.query.is_empty()
    }

    pub fn matches_text(&self, title: &str, artist: &str, album: &str, id: &str) -> bool {
        self.query.is_empty() || {
            let fields = [title, artist, album, id].map(str::to_lowercase);
            self.query
                .split_whitespace()
                .all(|word| fields.iter().any(|s| s.contains(word)))
        }
    }

    pub fn matches_target(&self, target: &Target) -> bool {
        self.provider.is_none_or(|id| id == target.provider())
            && self.matches_text(
                target.title(),
                target.artist(),
                match target {
                    Target::Single(song) => &song.album,
                    Target::Album { .. } => "",
                },
                target.id(),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Batch {
    Pause,
    Resume,
    Retry,
    CheckAlbums,
    Clear,
}

impl Batch {
    pub fn queues_work(self) -> bool {
        matches!(self, Self::Resume | Self::Retry | Self::CheckAlbums)
    }

    pub fn accepts(self, task: &Task) -> bool {
        match self {
            Self::Pause => matches!(task.phase, Phase::Queued),
            Self::Resume => matches!(task.phase, Phase::Paused),
            // These are the two preview-only terminal outcomes from the
            // transfer worker. Stored messages are language-independent.
            Self::Retry => {
                matches!(&task.phase, Phase::Failed(reason)
                if !matches!(reason.as_str(), "平台仅提供试听，已跳过" | "该专辑仅提供试听，暂无完整音轨可下载"))
                    || matches!(&task.phase, Phase::Done(done) if done.failed > 0)
            }
            Self::CheckAlbums => {
                task.spec.target.is_album()
                    && matches!(task.phase, Phase::Done(_) | Phase::Failed(_))
            }
            Self::Clear => {
                matches!(task.phase, Phase::Cancelled)
                    || matches!(&task.phase, Phase::Done(done) if !done.partial())
            }
        }
    }
}

// Match Spec::same_item, including the root and the single/album distinction.
fn key(task: &Task) -> (&Path, &str, &str, bool) {
    let target = &task.spec.target;
    (
        &task.spec.root,
        target.provider(),
        target.id(),
        target.is_album(),
    )
}

impl Manager {
    pub fn status(&self, task: &Task) -> Status {
        match &task.phase {
            Phase::Queued if self.running(task.id).is_some() => Status::Active,
            Phase::Queued => Status::Queued,
            Phase::Paused => Status::Paused,
            Phase::Failed(_) => Status::Failed,
            Phase::Done(done) if done.partial() => Status::Partial,
            Phase::Done(_) => Status::Complete,
            Phase::Cancelled => Status::Cancelled,
        }
    }

    pub fn matches_search(&self, task: &Task) -> bool {
        let status = self.status(task);
        (self.view == View::Tasks || self.view == View::Attention && status.review())
            && self.scope.matches_target(&task.spec.target)
    }

    pub fn in_scope(&self, task: &Task) -> bool {
        self.matches_search(task)
            && (self.scope.status == Status::All || self.scope.status == self.status(task))
    }

    pub fn actionable(&self, batch: Batch, task: &Task) -> bool {
        batch.accepts(task)
            && self
                .running(task.id)
                .is_none_or(|a| batch == Batch::Pause && a.stopping.is_none())
    }

    // Snapshot the complete matching set (including rows below the page limit).
    // Newer records and pending work outside the filter still protect the same
    // destination. A retry may never revive a superseded, canceled job.
    pub fn batch(&mut self, batch: Batch, eligible: impl Fn(&Task) -> bool) -> io::Result<usize> {
        let mut newest = HashMap::new();
        let mut pending = HashSet::new();
        if matches!(batch, Batch::Retry | Batch::CheckAlbums) {
            for task in &self.tasks {
                let latest = newest.entry(key(task)).or_insert(0u64);
                *latest = (*latest).max(task.id);
                if matches!(task.phase, Phase::Queued | Phase::Paused) {
                    pending.insert(key(task));
                }
            }
        }
        let ids: HashSet<_> = self
            .tasks
            .iter()
            .filter(|task| self.actionable(batch, task) && eligible(task))
            .filter(|task| {
                !pending.contains(&key(task))
                    && newest.get(&key(task)).is_none_or(|id| *id == task.id)
            })
            .map(|task| task.id)
            .collect();
        if ids.is_empty() {
            return Ok(0);
        }
        match batch {
            Batch::Pause => self.pause_tasks(|task| ids.contains(&task.id))?,
            Batch::Clear => {
                self.edit_tasks(|tasks| tasks.retain(|task| !ids.contains(&task.id)))?
            }
            Batch::Resume | Batch::Retry | Batch::CheckAlbums => self.edit_tasks(|tasks| {
                for task in tasks.iter_mut().filter(|t| ids.contains(&t.id)) {
                    task.phase = Phase::Queued;
                }
            })?,
        }
        Ok(ids.len())
    }
}

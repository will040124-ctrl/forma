//! Device-local download queue. Playback and downloads use separate lifetimes.
use crate::netease::{OnlineSong, Quality, valid_online_id};
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use tokio::sync::watch;
pub(crate) mod checkpoint;
mod management;
mod options;
pub(crate) use management::{Batch, Scope, Status};
pub(crate) use options::*;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Target {
    Single(OnlineSong),
    Album {
        provider: String,
        id: String,
        title: String,
        artist: String,
    },
}

impl Target {
    pub fn id(&self) -> &str {
        match self {
            Self::Single(song) => &song.id,
            Self::Album { id, .. } => id,
        }
    }
    pub fn provider(&self) -> &str {
        match self {
            Self::Single(song) => &song.provider,
            Self::Album { provider, .. } => provider,
        }
    }
    pub fn title(&self) -> &str {
        match self {
            Self::Single(song) => &song.title,
            Self::Album { title, .. } => title,
        }
    }
    pub fn artist(&self) -> &str {
        match self {
            Self::Single(song) => &song.artist,
            Self::Album { artist, .. } => artist,
        }
    }
    pub fn is_album(&self) -> bool {
        matches!(self, Self::Album { .. })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Spec {
    pub target: Target,
    pub quality: Quality,
    pub root: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Completion {
    pub count: usize,
    pub previews: usize,
    pub failed: usize,
    pub bytes: u64,
    pub quality: Option<Quality>,
}
impl Completion {
    pub fn partial(&self) -> bool {
        self.failed > 0 || self.previews > 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Phase {
    Queued,
    Paused,
    Cancelled,
    Failed(String),
    Done(Completion),
}

impl Phase {
    fn keep_progress(&self) -> bool {
        matches!(self, Self::Paused | Self::Failed(_))
            || matches!(self,Self::Done(done) if done.failed > 0)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Task {
    pub id: u64,
    pub spec: Spec,
    pub phase: Phase,
    #[serde(default)]
    pub output: Output,
    // Derived from a separate, bounded checkpoint. Keep downloads-v1.json compatible.
    #[serde(skip)]
    pub saved: Option<checkpoint::Saved>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Progress {
    pub part: usize,
    pub parts: usize,
    pub track: String,
    pub album_estimate: Option<u64>,
    pub label: String,
    pub received: u64,
    // Bytes per second for this transfer. Zero means a measured stall.
    pub rate: Option<u64>,
    pub total: Option<u64>,
    pub quality: Option<Quality>,
}

pub(crate) struct Work {
    pub output: Output,
    pub rate: std::sync::Arc<folia_omni::ArchiveRate>,
    pub run: u64,
    pub spec: Spec,
    pub slot: Option<checkpoint::Slot>,
    pub stop: watch::Receiver<Option<Action>>,
    pub closed: mpsc::Sender<Result<Completion, String>>,
}

pub(crate) enum Notice {
    Progress(u64, Progress),
    Finished(u64, Result<Completion, String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Pause,
    Resume,
    Cancel,
    Forget,
}

pub(crate) struct Active {
    pub id: u64,
    pub run: u64,
    pub stopping: Option<Action>,
    pub progress: Progress,
    stop: watch::Sender<Option<Action>>,
    closed: mpsc::Receiver<Result<Completion, String>>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    #[default]
    Tasks,
    Attention,
    Local,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Filter {
    #[default]
    All,
    Favorites,
    Unlinked,
    Duplicates,
    Provider(&'static str),
}

pub(crate) struct Manager {
    pub filter: Filter,
    pub scope: Scope,
    pub tasks: Vec<Task>,
    pub active: Vec<Active>,
    pub options: Options,
    pub show_options: bool,
    rate: std::sync::Arc<folia_omni::ArchiveRate>,
    pub prefer_local: bool,
    pub view: View,
    pub limit: usize,
    pub error: Option<String>,
    path: Option<PathBuf>,
    next_task: u64,
    next_run: u64,
    unreadable: bool,
}

impl Default for Manager {
    fn default() -> Self {
        Self {
            tasks: vec![],
            filter: Filter::All,
            scope: Scope::default(),
            active: Vec::new(),
            options: Options::default(),
            show_options: false,
            rate: Default::default(),
            prefer_local: true,
            view: View::Tasks,
            limit: 50,
            error: None,
            path: None,
            next_task: 0,
            next_run: 0,
            unreadable: false,
        }
    }
}

const LIMIT: usize = 4096;
const MAX_BYTES: usize = 12 * 1024 * 1024;
const BROKEN: &str = "下载记录无法读取，已保留原文件";
const NOT_SAVED: &str = "下载记录未保存，请检查配置目录和剩余空间";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    #[serde(default)]
    options: Options,
    version: u8,
    prefer_local: bool,
    tasks: Vec<Task>,
}

impl Spec {
    fn valid(&self) -> bool {
        self.root.is_absolute() && valid_online_id(self.target.provider(), self.target.id())
    }
    fn same_item(&self, other: &Spec) -> bool {
        self.root == other.root
            && self.target.provider() == other.target.provider()
            && self.target.id() == other.target.id()
            && self.target.is_album() == other.target.is_album()
    }
}

fn read(path: &Path) -> io::Result<Option<Ledger>> {
    let file = match std::fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    let invalid = || io::Error::other(BROKEN);
    if bytes.len() > MAX_BYTES {
        return Err(invalid());
    }
    let mut ledger: Ledger = serde_json::from_slice(&bytes)?;
    let mut pending = std::collections::HashSet::new();
    let mut ids = std::collections::HashSet::new();
    if !ledger.options.valid() || ledger.version != 1 || ledger.tasks.len() > LIMIT {
        return Err(invalid());
    }
    for task in &mut ledger.tasks {
        if task.id == 0 || !ids.insert(task.id) || !task.spec.valid() || !task.output.valid() {
            return Err(invalid());
        }
        if matches!(task.phase, Phase::Queued) {
            task.phase = Phase::Paused;
        }
        if matches!(task.phase, Phase::Paused)
            && !pending.insert((
                task.spec.root.clone(),
                task.spec.target.provider().to_owned(),
                task.spec.target.id().to_owned(),
                task.spec.target.is_album(),
            ))
        {
            return Err(invalid());
        }
        if let Target::Single(song) = &mut task.spec.target {
            song.cover_url = None;
        }
        if task.phase.keep_progress() {
            task.saved =
                checkpoint::Slot::for_task(Some(path), task).and_then(|slot| slot.summary());
        }
    }
    Ok(Some(ledger))
}

impl Manager {
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut state = Self {
            path,
            ..Self::default()
        };
        if let Some(file) = &state.path {
            match read(file) {
                Ok(Some(data)) => {
                    state.next_task = data.tasks.iter().map(|t| t.id).max().unwrap_or_default();
                    state.tasks = data.tasks;
                    state.options = data.options;
                    state.rate.set_kib_per_second(state.options.kib);
                    state.prefer_local = data.prefer_local;
                }
                Ok(None) => {}
                Err(_) => {
                    state.unreadable = true;
                    state.error = Some(BROKEN.into());
                }
            }
        }
        state
    }

    fn save(&self) -> io::Result<()> {
        if self.unreadable {
            return Err(io::Error::other(BROKEN));
        }
        let Some(file) = &self.path else {
            return if cfg!(test) {
                Ok(())
            } else {
                Err(io::Error::other(NOT_SAVED))
            };
        };
        let mut tasks = self.tasks.clone();
        // Artwork addresses can be signed or short lived. They are never a job identifier.
        for task in &mut tasks {
            if let Target::Single(song) = &mut task.spec.target {
                song.cover_url = None;
            }
        }
        let bytes = serde_json::to_vec(&Ledger {
            version: 1,
            options: self.options.clone(),
            prefer_local: self.prefer_local,
            tasks,
        })?;
        if bytes.len() > MAX_BYTES {
            return Err(io::Error::other("下载记录过大，请先清理已完成任务"));
        }
        let dir = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file_mut().sync_all()?;
        tmp.persist(file).map_err(|e| e.error)?;
        Ok(())
    }

    fn persist(&mut self) -> io::Result<()> {
        match self.save() {
            Ok(()) => {
                self.error = None;
                Ok(())
            }
            Err(err) => {
                self.error = Some(if self.unreadable { BROKEN } else { NOT_SAVED }.to_owned());
                Err(err)
            }
        }
    }

    pub fn add(&mut self, specs: Vec<Spec>) -> io::Result<usize> {
        let before = self.tasks.len();
        for spec in specs {
            if !spec.valid() {
                self.tasks.truncate(before);
                return Err(io::Error::other("歌曲、专辑编号或曲库路径无效"));
            }
            if self.tasks.iter().any(|t| {
                matches!(t.phase, Phase::Queued | Phase::Paused) && t.spec.same_item(&spec)
            }) {
                continue;
            }
            let Some(id) = self
                .next_task
                .checked_add(1)
                .filter(|_| self.tasks.len() < LIMIT)
            else {
                self.tasks.truncate(before);
                return Err(io::Error::other("下载记录已满，请先清理已完成任务"));
            };
            self.next_task = id;
            self.tasks.push(Task {
                id,
                spec,
                phase: Phase::Queued,
                output: self.options.output.clone(),
                saved: None,
            });
        }
        let count = self.tasks.len() - before;
        if count > 0
            && let Err(e) = self.persist()
        {
            self.tasks.truncate(before);
            return Err(e);
        }
        Ok(count)
    }

    pub fn start(&mut self) -> Option<Work> {
        if self.active.len() >= self.options.parallel || self.error.is_some() {
            return None;
        }
        let task = self
            .tasks
            .iter()
            .find(|t| matches!(t.phase, Phase::Queued) && self.running(t.id).is_none())?;
        self.next_run = self.next_run.wrapping_add(1);
        let run = self.next_run;
        let (stop, rx) = watch::channel(None);
        let (closed, finished) = mpsc::channel();
        self.active.push(Active {
            id: task.id,
            run,
            stopping: None,
            progress: Progress::default(),
            stop,
            closed: finished,
        });
        Some(Work {
            output: task.output.clone(),
            rate: self.rate.clone(),
            run,
            spec: task.spec.clone(),
            stop: rx,
            slot: checkpoint::Slot::for_task(self.path.as_deref(), task),
            closed,
        })
    }

    // Signal every writer before waiting. Keep a single deadline across jobs.
    pub fn stop_for_exit(&mut self) {
        for a in &mut self.active {
            if a.stopping.is_none() {
                a.stopping = Some(Action::Pause);
                a.stop.send_replace(a.stopping);
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
        let results = self
            .active
            .iter()
            .filter_map(|a| {
                a.closed
                    .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .ok()
                    .map(|r| (a.run, r))
            })
            .collect::<Vec<_>>();
        for (run, result) in results {
            let _ = self.finish(run, result);
        }
    }

    pub fn running(&self, id: u64) -> Option<&Active> {
        self.active.iter().find(|a| a.id == id)
    }

    pub fn reorder(&mut self, from: u64, to: u64) -> io::Result<()> {
        let index = |id| {
            self.tasks.iter().position(|t| {
                t.id == id
                    && matches!(t.phase, Phase::Queued | Phase::Paused)
                    && self.running(id).is_none()
            })
        };
        let (Some(src), Some(dest)) = (index(from), index(to)) else {
            return Ok(());
        };
        self.edit_tasks(|tasks| {
            let task = tasks.remove(src);
            tasks.insert(dest, task);
        })
    }

    pub fn configure(&mut self, options: Options) -> io::Result<()> {
        if !options.valid() {
            return Err(io::Error::other("下载设置无效"));
        }
        let old = std::mem::replace(&mut self.options, options);
        if let Err(e) = self.persist() {
            self.options = old;
            return Err(e);
        }
        self.rate.set_kib_per_second(self.options.kib);
        Ok(())
    }

    pub fn control(&mut self, id: u64, action: Action) -> io::Result<()> {
        if let Some(a) = self.active.iter_mut().find(|a| a.id == id) {
            if matches!(action, Action::Cancel | Action::Pause) && a.stopping.is_none() {
                a.stopping = Some(action);
                a.stop.send_replace(Some(action));
            }
            return Ok(());
        }
        let Some(i) = self.tasks.iter().position(|t| t.id == id) else {
            return Ok(());
        };
        let previous = self.tasks[i].clone();
        let task = &self.tasks[i];
        match action {
            Action::Forget if !matches!(task.phase, Phase::Queued) => {
                self.tasks.remove(i);
            }
            Action::Cancel if matches!(task.phase, Phase::Queued | Phase::Paused) => {
                self.tasks[i].saved = None;
                self.tasks[i].phase = Phase::Cancelled
            }
            Action::Pause if matches!(task.phase, Phase::Queued) => {
                self.tasks[i].phase = Phase::Paused
            }
            Action::Resume if !matches!(task.phase, Phase::Queued) => {
                if self.tasks.iter().any(|other| {
                    other.id != id
                        && matches!(other.phase, Phase::Queued | Phase::Paused)
                        && task.spec.same_item(&other.spec)
                }) {
                    return Err(io::Error::other("该任务已在队列中"));
                }
                self.tasks[i].phase = Phase::Queued;
            }
            _ => return Ok(()),
        }
        if let Err(e) = self.persist() {
            if action == Action::Forget {
                self.tasks.insert(i, previous);
            } else {
                self.tasks[i] = previous;
            }
            return Err(e);
        }
        if matches!(action, Action::Forget | Action::Cancel)
            && let Some(slot) = checkpoint::Slot::for_task(self.path.as_deref(), &previous)
        {
            slot.clear();
        }
        Ok(())
    }

    pub fn finish(&mut self, run: u64, result: Result<Completion, String>) -> io::Result<bool> {
        let Some(index) = self.active.iter().position(|a| a.run == run) else {
            return Ok(false);
        };
        let active = self.active.remove(index);
        let Some(task) = self.tasks.iter_mut().find(|t| t.id == active.id) else {
            return Ok(false);
        };
        // A completed publish beats a nearly simultaneous cancel. Never claim a
        // real library file was discarded, even if the history write fails.
        task.phase = match result {
            Ok(done) => Phase::Done(done),
            Err(_) if active.stopping == Some(Action::Pause) => Phase::Paused,
            Err(_) if active.stopping == Some(Action::Cancel) => Phase::Cancelled,
            Err(message) => Phase::Failed(message),
        };
        let slot = checkpoint::Slot::for_task(self.path.as_deref(), task);
        let keep = task.phase.keep_progress();
        task.saved = if keep {
            slot.as_ref().and_then(checkpoint::Slot::summary)
        } else {
            None
        };
        if !keep && let Some(slot) = slot {
            slot.clear();
        }
        self.persist()?;
        Ok(true)
    }

    pub fn update(&mut self, run: u64, progress: Progress) -> bool {
        let Some(a) = self
            .active
            .iter_mut()
            .find(|a| a.run == run && a.stopping.is_none())
        else {
            return false;
        };
        a.progress = progress;
        true
    }
    fn edit_tasks(&mut self, edit: impl FnOnce(&mut Vec<Task>)) -> io::Result<()> {
        let before = self.tasks.clone();
        edit(&mut self.tasks);
        if let Err(e) = self.persist() {
            self.tasks = before;
            return Err(e);
        }
        Ok(())
    }

    pub fn pause_matching(&mut self, matches: impl Fn(&Spec) -> bool) -> io::Result<()> {
        self.pause_tasks(|task| matches(&task.spec))
    }

    fn pause_tasks(&mut self, matches: impl Fn(&Task) -> bool) -> io::Result<()> {
        let active: Vec<_> = self.active.iter().map(|a| a.id).collect();
        for id in active.iter().copied() {
            if self.tasks.iter().any(|t| t.id == id && matches(t)) {
                self.control(id, Action::Pause)?;
            }
        }
        if !self
            .tasks
            .iter()
            .any(|t| !active.contains(&t.id) && matches!(t.phase, Phase::Queued) && matches(t))
        {
            return Ok(());
        }
        self.edit_tasks(|tasks| {
            for task in tasks {
                if !active.contains(&task.id)
                    && matches!(task.phase, Phase::Queued)
                    && matches(task)
                {
                    task.phase = Phase::Paused;
                }
            }
        })
    }

    pub fn set_prefer_local(&mut self, v: bool) -> io::Result<()> {
        let old = std::mem::replace(&mut self.prefer_local, v);
        if let Err(e) = self.persist() {
            self.prefer_local = old;
            return Err(e);
        }
        Ok(())
    }
}

//! The catalogue cache is replaceable. Keep unresolved paths separately
//! until a successful, explicitly confirmed repair or a returning drive.
use crate::i18n::text as t;
use super::*;
use forma_library::{MissingSource, ScanReport, Track};
use std::{
    io::{self, Write},
    path::Path,
};
#[cfg(all(test, windows))]
mod tests;
mod view;

const FILE: &str = "missing-sources-v1.json";

#[derive(Default)]
pub(super) struct Maintenance {
    profile: Option<PathBuf>,
    unreadable: bool,
    missing: Vec<MissingSource>,
    report: Option<(usize, usize)>,
    open: bool,
    page: usize,
    pair: Option<(PathBuf, PathBuf)>,
    size_changed: bool,
    suggestions: Option<Vec<Option<PathBuf>>>,
    message: Option<String>,
}

pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || forma_library::TrackKey::new(a, None).path == forma_library::TrackKey::new(b, None).path
}

pub(super) fn remap(track: &mut QueueTrack, old: &Path, new: &Path) -> bool {
    if let QueueTrack::Local(path, _) = track
        && same_path(path, old)
    {
        *path = new.to_owned();
        return true;
    }
    false
}

fn read_missing(path: &Path) -> io::Result<Vec<MissingSource>> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(err) => return Err(err),
    };
    if file.metadata()?.len() > MAX_LIBRARY_INDEX_BYTES {
        return Err(io::Error::other("missing sources list too large"));
    }
    Ok(serde_json::from_reader(io::BufReader::new(
        file.take(MAX_LIBRARY_INDEX_BYTES),
    ))?)
}

impl Maintenance {
    pub(super) fn load(profile: Option<PathBuf>) -> Self {
        let list = profile
            .as_ref()
            .map(|d| read_missing(&d.join(FILE)))
            .transpose();
        Self {
            profile,
            unreadable: list.is_err(),
            missing: list.ok().flatten().unwrap_or_default(),
            ..Default::default()
        }
    }
    fn preview_move(&mut self, old: PathBuf, new: PathBuf) {
        let bytes = std::fs::metadata(&new).ok().map(|s| s.len());
        self.size_changed = self
            .missing
            .iter()
            .find(|m| m.path == old)
            .is_some_and(|m| Some(m.bytes) != bytes);
        self.pair = Some((old, new));
        self.message = None;
    }

    fn persist(&self) -> io::Result<()> {
        if self.unreadable {
            return Err(io::Error::other(t("无法读取上次的缺失记录，已保留原文件", "Can’t read the list of missing files. Original file kept.")));
        }
        let Some(dir) = &self.profile else {
            return Ok(());
        };
        std::fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        let data = serde_json::to_vec(&self.missing)?;
        if data.len() as u64 > MAX_LIBRARY_INDEX_BYTES {
            return Err(io::Error::other(t("缺失记录过大", "The list of missing files is too large")));
        }
        temp.write_all(&data)?;
        temp.as_file().sync_all()?;
        temp.persist(dir.join(FILE)).map_err(|e| e.error)?;
        Ok(())
    }

    pub(super) fn update(&mut self, report: ScanReport, tracks: &[Track]) {
        self.report = Some((report.reused, report.read));
        self.pair = None;
        self.suggestions = None;
        self.page = 0;
        self.message = None;
        if !self.missing.is_empty() || !report.missing.is_empty() {
            let mut seen: HashSet<_> = tracks
                .iter()
                .map(|t| forma_library::TrackKey::new(&t.path, None).path)
                .collect();
            self.missing.extend(report.missing);
            self.missing
                .retain(|m| seen.insert(forma_library::TrackKey::new(&m.path, None).path));
            self.missing.sort_unstable_by(|a, b| a.path.cmp(&b.path));
            if let Err(e) = self.persist() {
                self.message = Some(crate::ui_format!("未能保存缺失记录 · {e}", "Couldn’t save missing files · {e}"));
            }
        }
        if self.unreadable {
            self.message = Some(t("无法读取旧记录，已保留原文件", "Can’t read the previous list. Original file kept.").into());
        }
    }
}

// Restrict automatic suggestions to one matching recording. Selection and
// confirmation remain separate even on an exact filename match.
fn suggest(source: &MissingSource, tracks: &[Track]) -> Option<PathBuf> {
    let mut hits = tracks.iter().filter(|t| {
        if source.cues_ms.is_empty() != t.cue_start.is_none() {
            return false;
        }
        if t.cue_start.is_none() && (source.duration - t.duration).abs() > 0.25 {
            return false;
        }
        let same_name = t.path.file_name() == source.path.file_name();
        let same_tags = !source.title.is_empty()
            && !source.artist.is_empty()
            && t.title == source.title
            && t.artist == source.artist;
        same_name || same_tags
    });
    let hit = hits.next()?;
    if hits.any(|t| t.path != hit.path) {
        return None;
    }
    Some(hit.path.clone())
}

fn validate_pair(source: &MissingSource, candidates: &[&Track]) -> Result<(), String> {
    let Some(first) = candidates.first() else {
        return Err(t("请先把目标文件夹加入曲库，再选择文件", "Add the destination folder to your library before choosing a file").into());
    };
    if source.path.try_exists().map_err(|e| e.to_string())? {
        return Err(t("原文件已恢复，请重新扫描", "Original file found. Scan your library again.").into());
    }
    if !first.path.is_file() || same_path(&first.path, &source.path) {
        return Err(t("新文件不可用，请重新扫描", "New file unavailable. Scan your library again.").into());
    }
    let mut cues: Vec<_> = candidates
        .iter()
        .filter_map(|t| t.cue_start.map(|s| (s * 1000.).round() as u64))
        .collect();
    cues.sort_unstable();
    if cues != source.cues_ms || (cues.is_empty() && candidates.len() != 1) {
        return Err(t("CUE 分段不匹配，已保留原记录", "CUE segments differ. Original entry kept.").into());
    }
    let duration = candidates
        .iter()
        .map(|t| t.cue_start.unwrap_or(0.) + t.duration)
        .fold(0., f64::max);
    if (duration - source.duration).abs() > 1.0 {
        return Err(t("时长相差超过 1 秒，请选择同一录音，其他版本可用多版本试听", "Duration differs by over a second. Choose the same recording, or use Compare versions to audition alternatives.").into());
    }
    Ok(())
}

impl AppState {
    pub(crate) fn maintenance_open(&self) -> bool {
        self.maintenance.open
    }
    pub(crate) fn open_maintenance(&mut self, cx: &mut Context<Self>) {
        self.maintenance.open = true;
        self.maintenance.suggestions = None;
        self.maintenance.pair = None;
        cx.notify();
    }
    pub(crate) fn close_maintenance(&mut self, cx: &mut Context<Self>) {
        if self.maintenance.pair.take().is_none() {
            self.maintenance.open = false;
        }
        cx.notify();
    }
    fn confirm_move(&mut self, cx: &mut Context<Self>) {
        let Some((old, new)) = self.maintenance.pair.clone() else {
            return;
        };
        match self.repair_file(&old, &new) {
            Ok(()) => {
                self.maintenance.pair = None;
                self.maintenance.page = 0;
                self.maintenance.suggestions = None;
                self.maintenance.message = Some(t("已关联新路径，原音频未改写", "Path updated. Audio file unchanged.").into());
                self.refresh_playback_successor();
                self.shelf_cache = Default::default();
            }
            Err(err) => self.maintenance.message = Some(err),
        }
        cx.notify();
    }
    fn repair_file(&mut self, old: &Path, requested: &Path) -> Result<(), String> {
        if self.scan_rx.is_some() || self.session_catalog_is_partial {
            return Err(t("请等待扫描完成", "Wait for the scan to finish").into());
        }
        if self.maintenance.unreadable {
            return Err(t("缺失记录无法读取，已保留原文件", "Unable to read missing files. Original list kept.").into());
        }
        let source = self
            .maintenance
            .missing
            .iter()
            .find(|m| m.path == old)
            .ok_or(t("缺失记录已变化，请重新选择", "Missing files changed. Choose a file again."))?;
        let targets: Vec<_> = self
            .tracks
            .iter()
            .filter(|t| same_path(&t.path, requested))
            .collect();
        validate_pair(source, &targets)?;
        let new = targets[0].path.clone();
        let profile = self.maintenance.profile.as_deref();
        let mut playlists = self.playlist_store.clone();
        let from = forma_library::TrackKey::new(old, None).path;
        let to = forma_library::TrackKey::new(&new, None).path;
        for key in playlists
            .favorites
            .iter_mut()
            .chain(playlists.playlists.iter_mut().flat_map(|l| &mut l.tracks))
        {
            if key.path == from {
                key.path.clone_from(&to);
            }
        }
        let mut keys = HashSet::new();
        playlists
            .favorites
            .retain(|k| keys.insert((k.path.clone(), k.cue_start.map(f64::to_bits))));
        if let Some(dir) = profile {
            TrackKey::copy_for_move(old, &new, dir).map_err(|e| crate::ui_format!("歌词未迁移 · {e}", "Lyrics couldn’t be moved · {e}"))?;
        }
        self.saved_queues.relink(old, &new)?;
        self.clips.relink_file(old, &targets)?;
        if let Some(dir) = profile
            && playlists != self.playlist_store
        {
            playlists.save(&dir.join("playlists.json"))?;
        }
        self.playlist_store = playlists;
        for track in self
            .manual_queue
            .iter_mut()
            .map(|q| &mut q.track)
            .chain(&mut self.itinerary.previous)
        {
            remap(track, old, &new);
        }
        self.relink_station(old, &new);
        if let Some(LastSession::Local(path, ..)) = &mut self.last_checkpoint
            && same_path(path, old)
        {
            path.clone_from(&new);
            if let Some(session) = &self.last_checkpoint {
                session.save(true);
            }
        }
        self.relink_listening(old, &new);
        self.relink_versions(old, &new);
        self.studio.favorites_changed();
        self.save_queue(true);
        let index = self
            .maintenance
            .missing
            .iter()
            .position(|m| m.path == old)
            .unwrap();
        let item = self.maintenance.missing.remove(index);
        if let Err(err) = self.maintenance.persist() {
            self.maintenance.missing.insert(index, item);
            return Err(crate::ui_format!("路径已迁移，缺失列表未保存 · {err}", "Path updated. Couldn’t save the missing files list · {err}"));
        }
        self.preferred_versions
            .relink(old, &new)
            .map_err(|err| crate::ui_format!("路径已迁移，首选版本未更新 · {err}", "Path updated. Couldn’t update the preferred version · {err}"))
    }

    fn pick_moved_file(&mut self, old: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("选择曲库中移动或改名后的音频文件", "Locate the moved or renamed audio file").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |s, cx| {
                    if !s.maintenance.open || !s.maintenance.missing.iter().any(|m| m.path == old) {
                        return;
                    }
                    if let Some(track) = s.tracks.iter().find(|t| same_path(&t.path, &path)) {
                        s.maintenance.preview_move(old, track.path.clone());
                    } else {
                        s.maintenance.message =
                            Some(t("目标不在曲库，请添加它所在的音乐目录后再选择", "Add the selected file’s folder to your library first").into());
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

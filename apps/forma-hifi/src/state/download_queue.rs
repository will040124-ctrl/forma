//! The UI owns queue order and dispatches one cancellable ticket per available slot.
use super::*;
use crate::downloads::{Action, Batch, Notice, Phase, Spec, Target};
use crate::netease::{OnlineSong, transfer_message};

const SERVICE_LOST: &str = "在线服务已断开，请重试";
const ROOT_REMOVED: &str = "请先重新添加任务原来的曲库目录";
const MISSING_PROVIDER: &str = "请先添加歌曲所属的音乐源";

impl AppState {
    pub(crate) fn download_blocked(&self, spec: &Spec) -> Option<&'static str> {
        if !self.library_dirs.contains(&spec.root) {
            Some(ROOT_REMOVED)
        } else if !self
            .sources
            .selection
            .added
            .iter()
            .any(|s| s == spec.target.provider())
        {
            Some(MISSING_PROVIDER)
        } else if self.sources.pending.is_some() && self.sources.active() == spec.target.provider()
        {
            Some("该平台正在退出登录")
        } else {
            None
        }
    }

    fn enqueue_downloads(&mut self, items: Vec<Target>, cx: &mut Context<Self>) {
        let specs: Vec<_> = items
            .into_iter()
            .map(|target| Spec {
                root: self.library_dir.clone(),
                quality: self.online_quality,
                target,
            })
            .collect();
        if let Some(msg) = specs.iter().find_map(|spec| self.download_blocked(spec)) {
            self.show_toast(transfer_message(msg), self.palette().error, cx);
            return;
        }
        let (summary, accent) = match self.downloads.add(specs) {
            Ok(0) => (crate::i18n::text("任务已在下载队列中", "Already in the download queue").to_string(), self.palette().text_muted),
            Ok(n) => (crate::ui_format!("已加入下载队列 · {n} 项", "Queued for download · {n}"), self.palette().accent),
            Err(e) => (
                self.downloads
                    .error
                    .as_deref()
                    .map(|reason| transfer_message(reason).to_owned())
                    .unwrap_or_else(|| e.to_string()),
                self.palette().error,
            ),
        };
        self.show_toast(summary, accent, cx);
        self.dispatch_downloads();
        cx.notify();
    }

    pub(crate) fn download_online_track(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        if self.offline.copies(&song).any(|item| {
            item.quality.is_some_and(|q| q >= self.online_quality)
                && self
                    .tracks
                    .get(item.index)
                    .is_some_and(|t| item.exists(&t.path))
        }) {
            self.show_toast(crate::i18n::text("已下载相同或更高音质的版本", "Already downloaded at this quality or higher"), self.palette().text_muted, cx);
            return;
        }
        self.enqueue_downloads(vec![Target::Single(song)], cx)
    }
    pub(crate) fn download_online_album(
        &mut self,
        song: OnlineSong,
        id: String,
        cx: &mut Context<Self>,
    ) {
        self.enqueue_downloads(
            vec![Target::Album {
                provider: song.provider,
                id,
                title: if song.album.trim().is_empty() {
                    "未命名专辑".into()
                } else {
                    song.album
                },
                artist: song.artist,
            }],
            cx,
        )
    }

    pub(crate) fn download_saved(&mut self, cx: &mut Context<Self>) {
        let page = self.studio_selection();
        let targets: Vec<_> = page
            .saved
            .iter()
            .filter_map(|pick| match &pick.track {
                QueueTrack::Online(s)
                    if pick.available
                        && self.sources.selection.added.contains(&s.provider)
                        && netease::valid_online_id(&s.provider, &s.id)
                        && self.present_download(s).is_none() =>
                {
                    Some(Target::Single(s.clone()))
                }
                _ => None,
            })
            .collect();
        if targets.is_empty() {
            self.show_toast(crate::i18n::text("收藏中没有待下载的在线歌曲", "No saved online songs left to download"), self.palette().text_muted, cx);
            return;
        }
        self.enqueue_downloads(targets, cx)
    }

    pub(super) fn download_worker_lost(&mut self) {
        self.netease = None;
        self.download_status = transfer_message(SERVICE_LOST).into();
        while let Some(a) = self.downloads.active.first() {
            let _ = self.downloads.finish(a.run, Err(SERVICE_LOST.into()));
        }
        let _ = self.downloads.pause_matching(|_| true);
    }

    pub(super) fn dispatch_downloads(&mut self) {
        if self.downloads.active.len() >= self.downloads.options.parallel {
            return;
        }
        let sources = &self.sources;
        if self
            .downloads
            .pause_matching(|spec| {
                !self.library_dirs.contains(&spec.root)
                    || !sources
                        .selection
                        .added
                        .iter()
                        .any(|s| s == spec.target.provider())
                    || (sources.pending.is_some() && spec.target.provider() == sources.active())
            })
            .is_err()
        {
            return;
        }
        while let Some(work) = self.downloads.start() {
            self.download_status = crate::ui_format!("准备下载 · {}", "Preparing download · {}", work.spec.target.title());
            if self.netease.is_none() && !cfg!(test) {
                self.netease = Some(Self::source_worker(&self.library_dir, &self.sources));
            }
            if self
                .netease
                .as_ref()
                .is_none_or(|w| w.tx.send(netease::Req::Download(work)).is_err())
            {
                self.download_worker_lost();
                return;
            }
            self.transport_wake.notify_one();
        }
    }

    pub(super) fn on_download(&mut self, event: Notice, cx: &mut Context<Self>) {
        match event {
            Notice::Progress(run, p) => {
                let summary = if p.parts > 1 {
                    format!("{} · {}/{} · {}", transfer_message(&p.label), p.part, p.parts, p.track)
                } else {
                    format!("{} · {}", transfer_message(&p.label), p.track)
                };
                if self.downloads.update(run, p) {
                    self.download_status = summary;
                }
            }
            Notice::Finished(run, result) => {
                let Some(a) = self.downloads.active.iter().find(|a| a.run == run) else {
                    return;
                };
                let Some(task) = self.downloads.tasks.iter().find(|t| t.id == a.id) else {
                    return;
                };
                let title = task.spec.target.title();
                let scan = result.is_ok() && self.library_dirs.contains(&task.spec.root);
                self.download_status = match &result {
                    Ok(c) if c.partial() => {
                        crate::ui_format!("已入库 {} 首 · {} 首未完成", "Added to library · {} · Incomplete · {}", c.count, c.previews + c.failed)
                    }
                    Ok(_) => crate::ui_format!("已加入曲库 · {title}", "Added to library · {title}"),
                    Err(_) if a.stopping == Some(Action::Pause) => crate::ui_format!("已暂停 · {title}", "Paused · {title}"),
                    Err(_) if a.stopping == Some(Action::Cancel) => crate::ui_format!("已取消 · {title}", "Canceled · {title}"),
                    Err(error) => crate::ui_format!("下载失败 · {}", "Download failed · {}", transfer_message(error)),
                };
                let _ = self.downloads.finish(run, result);
                if scan {
                    // Never restart a running scan for every item in a large batch.
                    if self.scan_rx.is_some() {
                        self.download_scan_pending = true;
                    } else {
                        self.rescan_library(cx);
                    }
                }
            }
        }
    }

    pub(crate) fn download_edited(&mut self, result: std::io::Result<()>, cx: &mut Context<Self>) {
        if let Err(e) = result {
            self.show_toast(
                self.downloads
                    .error
                    .as_deref()
                    .map(|reason| transfer_message(reason).to_owned())
                    .unwrap_or_else(|| e.to_string()),
                self.palette().error,
                cx,
            );
        } else {
            self.dispatch_downloads();
            if self.downloads.tasks.is_empty() {
                self.download_status.clear();
            }
        }
        cx.notify();
    }
    pub(crate) fn control_download(&mut self, id: u64, action: Action, cx: &mut Context<Self>) {
        if action == Action::Resume
            && let Some(reason) = self
                .downloads
                .tasks
                .iter()
                .find(|t| t.id == id)
                .and_then(|t| self.download_blocked(&t.spec))
        {
            self.show_toast(transfer_message(reason), self.palette().error, cx);
            return;
        }
        let res = self.downloads.control(id, action);
        self.download_edited(res, cx);
    }
    pub(crate) fn batch_downloads(&mut self, action: Batch, cx: &mut Context<Self>) {
        let mut eligible = HashSet::new();
        let mut blocked = None;
        let mut matched = 0usize;
        for task in &self.downloads.tasks {
            if !self.downloads.actionable(action, task) || !self.downloads.in_scope(task) {
                continue;
            }
            matched += 1;
            if action.queues_work() && let Some(reason) = self.download_blocked(&task.spec) {
                blocked.get_or_insert(reason);
                continue;
            }
            eligible.insert(task.id);
        }
        match self.downloads.batch(action, |task| eligible.contains(&task.id)) {
            Ok(0) => {
                let reason = blocked.map(transfer_message).unwrap_or_else(|| {
                    crate::i18n::text("没有可处理的任务，已跳过重复或过期记录", "Nothing to process. Duplicate or superseded tasks were skipped.")
                });
                self.show_toast(reason, self.palette().text_muted, cx);
            }
            Ok(n) => {
                let mut message = match action {
                    Batch::Pause => crate::ui_format!("已请求暂停 {n} 项", "Pause requested · {n}"),
                    Batch::Resume => crate::ui_format!("已恢复排队 {n} 项", "Resumed · {n}"),
                    Batch::Retry => crate::ui_format!("已安排重试 {n} 项", "Scheduled retries · {n}"),
                    Batch::CheckAlbums => crate::ui_format!("已安排检查 {n} 张专辑，仅下载缺失的音轨", "Albums to check · {n}. Only missing tracks will download."),
                    Batch::Clear => crate::ui_format!("已清理 {n} 条记录，保留本地文件", "Cleared {n} records. Local files kept."),
                };
                if matched > n {
                    message.push_str(&crate::ui_format!(" · 跳过 {} 项", " · Skipped {}", matched - n));
                    if let Some(reason) = blocked {
                        message.push_str(" · ");
                        message.push_str(transfer_message(reason));
                    }
                }
                self.show_toast(message, self.palette().accent, cx);
                self.download_edited(Ok(()), cx);
            }
            Err(e) => self.download_edited(Err(e), cx),
        }
    }

    pub(crate) fn clear_download_history(&mut self, cx: &mut Context<Self>) {
        self.batch_downloads(Batch::Clear, cx);
    }
    pub(crate) fn set_prefer_downloaded(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let res = self.downloads.set_prefer_local(enabled);
        if res.is_ok() {
            self.studio.favorites_changed();
            self.refresh_playback_successor();
        }
        self.download_edited(res, cx);
    }

    pub(crate) fn download_badge(&self, song: &OnlineSong) -> Option<&'static str> {
        if let Some(task) = self.downloads.tasks.iter().rev().find(|t| {
            matches!(t.phase, Phase::Queued | Phase::Paused)
                && matches!(&t.spec.target, Target::Single(origin) if Self::same_song(song,origin))
        }) {
            if matches!(task.phase, Phase::Paused) {
                return Some("已暂停");
            }
            if self.downloads.running(task.id).is_some() {
                return Some("下载中");
            }
            return Some("已排队");
        }
        self.linked_download(song).map(|_| "已下载")
    }
}

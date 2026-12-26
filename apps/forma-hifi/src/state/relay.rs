//! Switch only on actual failures. An authorized preview remains a preview,
//! user skips start a new generation. A started stream gets one reconnect.
use super::*;
use crate::catalog::{same_recording, short};
use crate::netease::OnlineSong;

fn eligible_alternate(seed: &OnlineSong, providers: &[String], song: &OnlineSong) -> bool {
    providers.contains(&song.provider)
        && netease::valid_online_id(&song.provider, &song.id)
        && same_recording(seed, song)
}

#[derive(Default)]
pub(super) struct Relay {
    seed: Option<OnlineSong>,
    tried: Vec<String>,
    pub(super) waiting: bool,
    scanned: bool,
    reconnected: bool,
    reconnecting: bool,
    message: String,
}
impl Relay {
    pub(super) fn new(song: &OnlineSong) -> Self {
        Self {
            seed: Some(song.clone()),
            tried: vec![song.provider.clone()],
            ..Self::default()
        }
    }
    fn remaining(&self, providers: Vec<String>) -> Vec<String> {
        providers
            .into_iter()
            .filter(|p| !self.tried.contains(p))
            .collect()
    }
    pub(super) fn success(&mut self) -> Option<String> {
        self.waiting = false;
        if std::mem::take(&mut self.reconnecting) {
            return Some(crate::i18n::text("已恢复播放", "Playback resumed").into());
        }
        if self.tried.len() < 2 {
            return None;
        }
        Some(crate::ui_format!("已切换至{} · 同一录音", "Switched to {} · Same recording", short(self.tried.last()?)))
    }
}
impl AppState {
    fn relay_allowed(&self) -> bool {
        self.sources.selection.relay
            && !self.now_online.as_ref().is_some_and(|now| now.preview)
            && !self
                .online_queue
                .get(self.online_queue_pos)
                .is_some_and(|s| self.preferred_versions.split_online(s))
    }

    pub(super) fn interrupted_stream(&mut self, position: Option<f64>, cx: &mut Context<Self>) {
        // A fresh playback request renews the stream URL. Preserve the original
        // fallback chain so a second disconnect cannot restart it indefinitely.
        let position = position.filter(|p| p.is_finite() && *p > 0.);
        let local = self.playing_download;
        let position = if local {
            position.or(self.online_resume_position)
        } else {
            position
        };
        if (local || position.is_some())
            && self.active_online_request.is_some()
            && !self.relay.waiting
            && !self.relay.reconnected
            && (local || self.pending_online.is_none())
            && let Some(now) = self.now_online.as_ref().filter(|track| !track.preview)
            && let Some(song) = self.current_online_song()
            && now.id.as_ref() == Some(&song.id)
            && now.provider.as_ref() == Some(&song.provider)
            && self.sources.selection.added.contains(&song.provider)
        {
            let sent = self.request_online_audio(&song, false, cx);
            self.relay.reconnected = true;
            self.relay.reconnecting = sent;
            if sent {
                self.checkpoint_online_request(song, position);
                self.online_status = if local {
                    crate::i18n::text("离线文件无法读取，正在尝试原平台…", "Can’t read offline file. Trying the original service…")
                } else {
                    crate::i18n::text("连接中断，正在从原进度重连…", "Connection lost. Resuming where you left off…")
                }
                .into();
                return;
            }
        }
        let problem = if local {
            crate::i18n::text("离线文件无法读取，请重新下载或检查曲库", "Can’t read offline file. Download it again or check your library.")
        } else {
            crate::i18n::text("在线播放中断，点击播放重试", "Stream interrupted. Press Play to retry.")
        };
        self.recover_online(problem.into(), position, cx);
    }

    pub(super) fn recover_online(
        &mut self,
        message: String,
        position: Option<f64>,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.active_online_request else {
            return;
        };
        if self.relay.waiting {
            return;
        }
        self.relay.reconnecting = false;
        if let Some(pos) = position
            && let Some(song) = self.online_queue.get(self.online_queue_pos).cloned()
        {
            self.checkpoint_online_request(song, Some(pos));
        }
        self.relay.message = message;
        if self.relay_allowed()
            && let Some(seed) = self.relay.seed.as_ref().cloned()
        {
            let providers = self.relay.remaining(self.sources.selection.ranked());
            if !providers.is_empty()
                && !self.preferred_versions.split_online(&seed)
                && seed.duration > 0.
                && !seed.artist.trim().is_empty()
            {
                let versions = self.known.versions(&seed, &providers);
                // Equal preferences keep the existing provider and cache
                // order, followed by releases saved on this device.
                if let Some(other) = versions
                    .iter()
                    .chain(self.saved_online())
                    .filter(|s| {
                        eligible_alternate(&seed, &providers, s)
                            && !self.preferred_versions.split_online(s)
                    })
                    .min_by_key(|s| {
                        (
                            !self.preferred_versions.is_preferred_online(s),
                            self.sources.selection.priority(&s.provider),
                        )
                    })
                    .cloned()
                {
                    self.retry_version(other, cx);
                    return;
                }
                if !self.relay.scanned
                    && self.netease.as_ref().is_some_and(|w| {
                        w.tx.send(netease::Req::Alternates {
                            request,
                            song: seed.clone(),
                            providers,
                        })
                        .is_ok()
                    })
                {
                    self.relay.waiting = true;
                    self.relay.scanned = true;
                    self.pending_online = Some(seed);
                    self.online_status = crate::i18n::text("正在查找同一录音…", "Looking for the same recording…").into();
                    self.online_buffering = false;
                    self.engine.command(Command::Stop);
                    cx.notify();
                    return;
                }
            }
        }
        self.finish_online_failure(cx);
    }
    pub(super) fn on_alternates(
        &mut self,
        request: u64,
        songs: Vec<OnlineSong>,
        cx: &mut Context<Self>,
    ) {
        if self.active_online_request != Some(request) || !self.relay.waiting {
            return;
        }
        self.relay.waiting = false;
        let providers = self.relay.remaining(self.sources.selection.ranked());
        if self.relay_allowed()
            && let Some(seed) = &self.relay.seed
            && !self.preferred_versions.split_online(seed)
        {
            let mut safe = songs
                .into_iter()
                .filter(|s| {
                    eligible_alternate(seed, &providers, s)
                        && !self.preferred_versions.split_online(s)
                })
                .collect::<Vec<_>>();
            safe.sort_by_key(|s| {
                (
                    s.album != seed.album,
                    ((s.duration - seed.duration).abs() * 1000.) as u64,
                )
            });
            self.known.observe(safe.iter().rev());
            if let Some(next) = safe.into_iter().min_by_key(|s| {
                (
                    !self.preferred_versions.is_preferred_online(s),
                    self.sources.selection.priority(&s.provider),
                )
            }) {
                self.retry_version(next, cx);
                return;
            }
        }
        self.finish_online_failure(cx);
    }
    fn retry_version(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        self.relay.tried.push(song.provider.clone());
        if self.request_online_audio(&song, false, cx) {
            self.online_status = crate::ui_format!("正在切换到{}", "Switching to {}", short(&song.provider));
        } else {
            self.finish_online_failure(cx);
        }
    }
    fn finish_online_failure(&mut self, cx: &mut Context<Self>) {
        self.cancel_online_request();
        self.lyric = None;
        self.lyric_sources = LyricSources::default();
        self.apply_track_visual();
        let mut error = std::mem::take(&mut self.relay.message);
        if self.relay.scanned || self.relay.tried.len() > 1 {
            error.push_str(crate::i18n::text(" · 暂无可用的相同录音", " · No other source has this recording"));
        }
        self.online_play_error = Some(error.clone());
        self.online_status = error;
        self.skip_failed_fm_song(cx);
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::fixture;
    use std::sync::mpsc;

    fn prefer(s: &mut AppState, song: &OnlineSong) {
        assert!(
            s.preferred_versions
                .toggle(
                    &QueueTrack::Online(song.clone()),
                    &song.title,
                    &song.artist,
                    song.duration,
                )
                .unwrap()
        );
    }

    #[gpui::test]
    fn reconnects_once_after_start_and_never_retries_a_preview(cx: &mut gpui::TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, _requests) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (playback, plays) = mpsc::channel();
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            s.sources.selection.relay = false;
            let song = fixture("netease", "1", "留声", "南", 140.);
            s.online_queue = vec![song.clone()];
            s.online_queue_pos = 0;
            let started = |s: &mut AppState, preview| {
                s.pending_online = None;
                s.now_online = Some(NowPlaying {
                    title: song.title.clone(),
                    artist: song.artist.clone(),
                    path: PathBuf::new(),
                    preview,
                    provider: Some(song.provider.clone()),
                    id: Some(song.id.clone()),
                });
                s.online_resume_position = None;
                s.relay.success()
            };
            assert!(s.send_play(song.clone(), false, cx));
            let first = s.active_online_request.unwrap();
            started(s, false);
            s.interrupted_stream(Some(36.5), cx);
            assert_ne!(s.active_online_request.unwrap(), first);
            assert_eq!(s.online_resume_position, Some(36.5));
            assert!(
                matches!(s.last_checkpoint, Some(LastSession::Online(ref item, 36.5))
                if AppState::same_song(item, &song))
            );
            assert_eq!(s.online_queue[0].id, song.id);
            assert_eq!(started(s, false).as_deref(), Some("已恢复播放"));
            s.interrupted_stream(Some(44.), cx);
            assert!(s.active_online_request.is_none());
            assert_eq!(s.online_resume_position, Some(44.));
            assert!(
                matches!(s.last_checkpoint, Some(LastSession::Online(ref item, 44.))
                if AppState::same_song(item, &song))
            );
            assert!(s.send_play(song.clone(), false, cx));
            started(s, true);
            s.sources.selection.relay = true;
            s.sources.selection.select("qq");
            let alternate = fixture("qq", "2", "留声", "南", 140.);
            prefer(s, &alternate);
            s.toggle_saved_song(alternate, cx);
            s.interrupted_stream(Some(3.), cx);
            assert!(s.active_online_request.is_none());
            assert_eq!(
                plays
                    .try_iter()
                    .filter(|p| matches!(p, netease::PlaybackControl::Play(_)))
                    .count(),
                3
            );
        });
    }

    #[gpui::test]
    fn saved_preference_precedes_known_versions_without_retrying_a_platform(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, requests) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (playback, _plays) = mpsc::channel();
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            let seed = fixture("netease", "1", "留声", "南", 140.);
            let known = fixture("qq", "1", "留声", "南", 140.);
            let saved = fixture("kugou", "2", "留声", "南", 141.);
            let live = fixture("qq", "3", "留声 (Live)", "南", 140.);
            s.sources.selection.select("kugou");
            s.sources.selection.select("qq");
            s.known.observe([&known]);
            prefer(s, &saved);
            prefer(s, &live);
            s.toggle_saved_song(saved.clone(), cx);
            s.toggle_saved_song(live, cx);
            s.online_queue = vec![seed.clone()];
            assert!(s.send_play(seed.clone(), false, cx));
            s.recover_online("中断".into(), Some(36.), cx);
            assert!(AppState::same_song(
                &s.current_online_song().unwrap(),
                &saved
            ));
            assert!(AppState::same_song(&s.online_queue[0], &seed));
            s.recover_online("中断".into(), None, cx);
            assert!(AppState::same_song(
                &s.current_online_song().unwrap(),
                &known
            ));
            assert_eq!(s.online_resume_position, Some(36.));
            s.recover_online("中断".into(), None, cx);
            assert!(s.active_online_request.is_none());
            assert!(requests.try_recv().is_err());

            s.sources.selection.relay = false;
            assert!(s.send_play(seed, false, cx));
            s.recover_online("中断".into(), None, cx);
            assert!(s.active_online_request.is_none() && requests.try_recv().is_err());
        });
    }

    #[gpui::test]
    fn alternate_preference_respects_generation_and_current_permissions(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, _requests) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (playback, _plays) = mpsc::channel();
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            let seed = fixture("netease", "1", "留声", "南", 140.);
            let same_album = fixture("qq", "1", "留声", "南", 140.);
            let mut preferred = fixture("kugou", "2", "留声", "南", 141.);
            preferred.album = "另一张专辑".into();
            prefer(s, &preferred);
            s.sources.selection.select("qq");
            s.sources.selection.select("kugou");
            s.online_queue = vec![seed.clone()];
            let scan = |s: &mut AppState, cx: &mut Context<AppState>| {
                assert!(s.send_play(seed.clone(), false, cx));
                s.recover_online("中断".into(), None, cx);
                assert!(s.relay.waiting);
                s.active_online_request.unwrap()
            };
            let old = scan(s, cx);
            let current = scan(s, cx);
            s.on_alternates(old, vec![preferred.clone()], cx);
            assert!(s.relay.waiting && s.active_online_request == Some(current));
            s.sources.selection.remove_active();
            s.on_alternates(current, vec![preferred.clone()], cx);
            assert!(s.active_online_request.is_none());
            s.sources.selection.select("kugou");
            let current = scan(s, cx);
            s.on_alternates(current, vec![same_album, preferred.clone()], cx);
            assert!(AppState::same_song(
                &s.current_online_song().unwrap(),
                &preferred
            ));
        });
    }

    #[gpui::test]
    fn split_boundaries_and_source_priority_apply_to_saved_and_remote_fallback(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, requests) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (playback, _plays) = mpsc::channel();
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            let seed = fixture("netease", "1", "留声", "南", 140.);
            let qq = fixture("qq", "1", "留声", "南", 141.);
            let kugou = fixture("kugou", "1", "留声", "南", 140.);
            s.sources.selection.select("qq");
            s.sources.selection.select("kugou");
            s.sources.selection.raise("qq");
            s.sources.selection.raise("qq");
            assert_eq!(s.sources.selection.ranked()[0], "qq");
            assert_eq!(s.sources.active(), "kugou");
            s.online_queue = vec![seed.clone()];
            assert!(s.send_play(seed.clone(), false, cx));
            s.recover_online("中断".into(), None, cx);
            assert!(matches!(
                requests.try_recv(),
                Ok(netease::Req::Alternates { .. })
            ));
            s.on_alternates(
                s.active_online_request.unwrap(),
                vec![kugou.clone(), qq.clone()],
                cx,
            );
            assert_eq!(s.current_online_song().unwrap().provider, "qq");
            s.toggle_saved_song(qq.clone(), cx);
            s.toggle_saved_song(kugou.clone(), cx);
            assert_eq!(s.studio_selection().saved[0].provider(), "qq");
            let split = QueueTrack::Online(qq.clone());
            s.toggle_recording_split(&split, cx);
            assert_eq!(s.studio_selection().saved.len(), 2);
            assert!(s.send_play(seed.clone(), false, cx));
            s.recover_online("中断".into(), None, cx);
            assert_eq!(s.current_online_song().unwrap().provider, "kugou");
            s.online_queue = vec![qq.clone()];
            assert!(s.send_play(qq, false, cx));
            s.recover_online("中断".into(), None, cx);
            assert!(s.active_online_request.is_none() && requests.try_recv().is_err());
            s.toggle_recording_split(&split, cx);
            assert_eq!(s.studio_selection().saved.len(), 1);
            assert_eq!(s.studio_selection().saved_version_count(), 2);
        });
    }

    #[gpui::test]
    fn switching_uses_one_generation_per_platform_and_retains_position(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, root.path().to_owned()));
        let (tx, rx_req) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let (playback, rx_play) = mpsc::channel();
        app.update(cx, |s, cx| {
            s.netease = Some(netease::Worker::fixture(tx, playback, rx));
            let a = fixture("netease", "1", "留声", "南", 140.);
            let b = fixture("qq", "1", "留声", "南", 140.3);
            let c = fixture("kugou", "2", "留声 (Live)", "南", 140.3);
            s.sources.selection.select("qq");
            s.sources.selection.select("kugou");
            s.online_queue = vec![a.clone()];
            s.online_queue_pos = 0;
            assert!(s.send_play(a.clone(), false, cx));
            let old = s.active_online_request.unwrap();
            s.recover_online("中断".into(), Some(35.), cx);
            assert!(matches!(
                rx_req.try_recv(),
                Ok(netease::Req::Alternates { .. })
            ));
            s.on_alternates(old, vec![c.clone(), b.clone()], cx);
            assert_eq!(s.current_online_song().unwrap().provider, "qq");
            assert_eq!(s.online_resume_position, Some(35.));
            assert_ne!(s.active_online_request, Some(old));
            s.on_alternates(old, vec![c], cx);
            s.recover_online("中断".into(), None, cx);
            assert_eq!(s.active_online_request, None);
            assert_eq!(s.current_online_song().unwrap().provider, "netease");
            assert_eq!(
                rx_play
                    .try_iter()
                    .filter(|v| matches!(v, netease::PlaybackControl::Play(_)))
                    .count(),
                2
            );
            assert!(rx_req.try_recv().is_err());
            s.sources.selection.relay = false;
            assert!(s.send_play(a, false, cx));
            s.recover_online("中断".into(), None, cx);
            assert!(s.active_online_request.is_none() && rx_req.try_recv().is_err());
        });
    }
}

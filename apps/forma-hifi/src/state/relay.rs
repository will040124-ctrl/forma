//! Switch only on actual failures. An authorized preview remains a preview,
//! user skips start a new generation. A started stream gets one reconnect.
use super::*;
use crate::catalog::{same_recording, short};
use crate::netease::OnlineSong;

#[derive(Default)]
pub(super) struct Relay {
    seed: Option<OnlineSong>,
    tried: Vec<String>,
    pub(super) waiting: bool,
    scanned: bool,
    reconnected: bool,
    reconnecting: bool,
    position: Option<f64>,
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
        self.position = None;
        self.waiting = false;
        if std::mem::take(&mut self.reconnecting) {
            return Some("已恢复播放".into());
        }
        if self.tried.len() < 2 {
            return None;
        }
        Some(format!("已切换至{} · 同一录音", short(self.tried.last()?)))
    }
}
impl AppState {
    pub(super) fn interrupted_stream(&mut self, position: Option<f64>, cx: &mut Context<Self>) {
        // A fresh playback request renews the stream URL. Preserve the original
        // fallback chain so a second disconnect cannot restart it indefinitely.
        let position = position.filter(|p| p.is_finite() && *p > 0.);
        if position.is_some()
            && self.active_online_request.is_some()
            && !self.relay.waiting
            && !self.relay.reconnected
            && self.pending_online.is_none()
            && let Some(now) = self.now_online.as_ref().filter(|track| !track.preview)
            && let Some(song) = self.current_online_song()
            && now.id.as_ref() == Some(&song.id)
            && now.provider.as_ref() == Some(&song.provider)
            && self.sources.selection.added.contains(&song.provider)
        {
            let mut sequence = std::mem::take(&mut self.relay);
            let sent = self.send_play(song, false, cx);
            sequence.reconnected = true;
            sequence.reconnecting = sent;
            sequence.position = position;
            self.relay = sequence;
            if sent {
                self.online_resume_position = position;
                self.online_status = "连接中断，正在从原进度重连…".into();
                return;
            }
        }
        self.recover_online("在线播放中断，点击播放重试".into(), position, cx);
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
        self.relay.position = position
            .or(self.online_resume_position)
            .or(self.relay.position);
        self.relay.message = message;
        if self.sources.selection.relay
            && let Some(seed) = self.relay.seed.as_ref().cloned()
        {
            let providers = self.relay.remaining(self.sources.selection.providers());
            if !providers.is_empty() && seed.duration > 0. && !seed.artist.trim().is_empty() {
                let versions = self.known.versions(&seed, &providers);
                if let Some(other) = versions
                    .into_iter()
                    .find(|s| providers.contains(&s.provider) && same_recording(&seed, s))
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
                    self.online_status = "正在查找同一录音…".into();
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
        let providers = self.relay.remaining(self.sources.selection.providers());
        if self.sources.selection.relay
            && let Some(seed) = &self.relay.seed
        {
            let mut safe = songs
                .into_iter()
                .filter(|s| providers.contains(&s.provider) && same_recording(seed, s))
                .collect::<Vec<_>>();
            safe.sort_by_key(|s| {
                (
                    s.album != seed.album,
                    ((s.duration - seed.duration).abs() * 1000.) as u64,
                )
            });
            self.known.observe(safe.iter().rev());
            if let Some(next) = safe.into_iter().next() {
                self.retry_version(next, cx);
                return;
            }
        }
        self.finish_online_failure(cx);
    }
    fn retry_version(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        let mut sequence = std::mem::take(&mut self.relay);
        sequence.tried.push(song.provider.clone());
        let accepted = self.send_play(song.clone(), false, cx);
        self.relay = sequence;
        if accepted {
            self.online_resume_position = self.relay.position;
            if let Some(entry) = self.online_queue.get_mut(self.online_queue_pos) {
                *entry = song.clone();
            }
            self.online_status = format!("正在切换到{}", short(&song.provider));
        } else {
            self.finish_online_failure(cx);
        }
    }
    fn finish_online_failure(&mut self, cx: &mut Context<Self>) {
        self.cancel_online_request();
        self.online_resume_position = self.relay.position;
        if let Some(seed) = self.relay.seed.clone()
            && let Some(entry) = self.online_queue.get_mut(self.online_queue_pos)
        {
            *entry = seed;
        }
        self.lyric = None;
        self.lyric_sources = LyricSources::default();
        self.apply_track_visual();
        let mut error = std::mem::take(&mut self.relay.message);
        if self.relay.scanned || self.relay.tried.len() > 1 {
            error.push_str(" · 暂无可用的相同录音");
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
            assert_eq!(s.online_queue[0].id, song.id);
            assert_eq!(started(s, false).as_deref(), Some("已恢复播放"));
            s.interrupted_stream(Some(44.), cx);
            assert!(s.active_online_request.is_none());
            assert_eq!(s.online_resume_position, Some(44.));
            assert!(s.send_play(song.clone(), false, cx));
            started(s, true);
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

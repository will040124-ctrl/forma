use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StopAt {
    Track,
    Album,
    Deadline(Instant),
}

#[derive(Default)]
pub(crate) struct ListeningTools {
    pub(crate) stop: Option<StopAt>,
    pub(crate) a: Option<f64>,
    pub(crate) b: Option<f64>,
    pub(crate) passes: u32,
    pub(crate) minutes: u32,
    observed_loop: bool,
    last_second: Option<u64>,
}

impl ListeningTools {
    pub(crate) fn new() -> Self {
        Self {
            minutes: 30,
            passes: 3,
            ..Self::default()
        }
    }

    pub(crate) fn blocks_next(&self) -> bool {
        self.b.is_some() || matches!(self.stop, Some(StopAt::Album | StopAt::Track))
    }

    pub(crate) fn remaining(&self, now: Instant) -> Option<u64> {
        match self.stop? {
            StopAt::Deadline(at) => {
                Some(at.saturating_duration_since(now).as_secs_f64().ceil() as u64)
            }
            _ => None,
        }
    }

    pub(super) fn reset_marks(&mut self) {
        self.a = None;
        self.b = None;
        self.observed_loop = false;
    }
}

impl AppState {
    pub(crate) fn set_stop_at(&mut self, stop: Option<StopAt>, cx: &mut Context<Self>) {
        if matches!(stop, Some(StopAt::Track | StopAt::Album)) && self.listening.b.is_some() {
            self.exit_section(cx);
        }
        if matches!(stop, Some(StopAt::Track | StopAt::Album)) { self.fm.cancel_wait(); }
        self.listening.stop = stop;
        self.listening.last_second = None;
        self.refresh_playback_successor();
        cx.notify();
    }

    pub(super) fn listening_tick(
        &mut self,
        playback: &Snapshot,
        now: Instant,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.listening.b.is_some() && self.snapshot_matches_track(playback) {
            if playback.section_pass.is_some() {
                self.listening.observed_loop = true;
            } else if self.listening.observed_loop || playback.ended {
                self.listening.reset_marks();
                if !playback.ended {
                    self.refresh_playback_successor();
                }
                cx.notify();
            }
        }
        if let Some(left) = self.listening.remaining(now) {
            if left == 0 {
                self.listening.stop = None;
                self.advance_guard = true;
                self.fm.cancel_wait();
                if self.pending_online.is_some() {
                    self.cancel_online_request();
                }
                self.engine.command(Command::Pause);
                self.checkpoint_playback(playback);
                self.show_toast(crate::i18n::text("定时结束，播放已暂停", "Sleep timer ended. Playback paused."), self.palette().accent, cx);
                return true;
            }
            if self.listening.last_second != Some(left) {
                self.listening.last_second = Some(left);
                cx.notify();
            }
        }
        false
    }

    /// At a natural end, track/album sleep takes precedence over repeat
    /// and shuffle. Album continuation is limited to adjacent members.
    pub(super) fn sleep_at_boundary(&mut self, cx: &mut Context<Self>) -> bool {
        if !matches!(self.listening.stop, Some(StopAt::Track | StopAt::Album)) {
            return false;
        }
        if self.listening.stop == Some(StopAt::Album) && self.next_in_album() {
            if !self.manual_queue.is_empty() {
                self.play_next_manual(cx);
            } else if !self.online_queue.is_empty() {
                self.play_online_at(self.online_queue_pos + 1, false, cx);
            } else if let Some(index) = self.selected {
                self.play_index_in(index + 1, false, cx);
            }
            return true;
        }
        self.listening.stop = None;
        self.checkpoint_playback(&self.engine.snapshot());
        self.show_toast(crate::i18n::text("已按计划停止播放", "Playback stopped as scheduled."), self.palette().accent, cx);
        true
    }

    fn next_in_album(&self) -> bool {
        let queued = self.manual_queue.front().map(|e| &e.track);
        if self.itinerary.scoped && queued.is_none() {
            return false;
        }
        if let Some(i) = self.selected {
            let j = match queued {
                Some(QueueTrack::Local(path, cue)) => self.find_local_track(path, *cue),
                None => Some(i + 1),
                _ => None,
            };
            if let (Some(t), Some(u)) = (self.tracks.get(i), j.and_then(|j| self.tracks.get(j))) {
                return !t.album.trim().is_empty()
                    && t.album == u.album
                    && t.album_artist == u.album_artist
                    && t.online_album_id == u.online_album_id;
            }
        } else if let Some(t) = self.online_queue.get(self.online_queue_pos) {
            let next = match queued {
                Some(QueueTrack::Online(song)) => Some(song),
                None => self.online_queue.get(self.online_queue_pos + 1),
                _ => None,
            };
            return next.is_some_and(|u| {
                t.provider == u.provider
                    && self.can_start_online(u)
                    && match (&t.album_id, &u.album_id) {
                        (Some(a), Some(b)) => a == b,
                        _ => !t.album.is_empty() && t.album == u.album,
                    }
            });
        }
        false
    }

    pub(crate) fn mark_section(&mut self, end: bool, cx: &mut Context<Self>) {
        let snap = self.engine.snapshot();
        if !self.snapshot_matches_track(&snap) || self.selected.is_none() || snap.duration <= 0. {
            self.show_toast(crate::i18n::text("请先播放可定位的本地曲目", "Play a local track that supports seeking."), self.palette().text_muted, cx);
            return;
        }
        let at = self.position_with_seek(&snap).clamp(0., snap.duration);
        if !end {
            if self.listening.b.is_some() {
                self.exit_section(cx);
            }
            self.listening.a = Some(at);
            cx.notify();
            return;
        }
        let Some(a) = self.listening.a else { return };
        if at - a < 0.25 {
            self.show_toast(
                crate::i18n::text("B 点应在 A 点之后至少 0.25 秒", "Set B at least 0.25 seconds after A."),
                self.palette().text_muted,
                cx,
            );
            return;
        }
        if matches!(self.listening.stop, Some(StopAt::Track | StopAt::Album)) {
            self.show_toast(crate::i18n::text("请先取消播完停止", "Turn off the sleep timer first."), self.palette().text_muted, cx);
            return;
        }
        let Some(t) = self.current_track() else {
            return;
        };
        self.engine.command(Command::PlaySection {
            path: t.path.clone(),
            start: t.cue_start.unwrap_or_default(),
            end: t.cue_end,
            a,
            b: at,
            passes: self.listening.passes,
        });
        self.listening.b = Some(at);
        self.listening.observed_loop = false;
        self.seek_intent = None;
        self.playhead.jump_to(a as f32);
        self.refresh_playback_successor();
        cx.notify();
    }

    pub(crate) fn exit_section(&mut self, cx: &mut Context<Self>) {
        if self.listening.b.is_some() {
            let snap = self.engine.snapshot();
            if self.snapshot_matches_track(&snap)
                && let Some(t) = self.current_track()
            {
                self.engine.command(Command::LoadRangePaused {
                    path: t.path.clone(),
                    start: t.cue_start.unwrap_or_default(),
                    end: t.cue_end,
                    position: snap.position,
                });
                if snap.playing {
                    self.engine.command(Command::Resume);
                }
            }
        }
        self.listening.reset_marks();
        self.refresh_playback_successor();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_and_loop_only_suppress_the_successor_when_needed() {
        let now = Instant::now();
        let mut t = ListeningTools::new();
        t.stop = Some(StopAt::Deadline(now + Duration::from_secs(10)));
        assert_eq!(t.remaining(now + Duration::from_millis(9010)), Some(1));
        assert_eq!(t.remaining(now + Duration::from_secs(11)), Some(0));
        assert!(!t.blocks_next());
        t.b = Some(2.);
        assert!(t.blocks_next());
        t.reset_marks();
        for mode in [StopAt::Track, StopAt::Album] {
            t.stop = Some(mode);
            assert!(t.blocks_next());
        }
    }
}

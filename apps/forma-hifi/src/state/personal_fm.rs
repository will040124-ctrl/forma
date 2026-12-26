//! Personal FM owns a scoped play order. The head is the current track,
//! with a short tail in the same queue that supports Next, insert and undo.
//! A batch request outlives an individual song, but not a change of source.
use super::*;
use netease::OnlineSong;

const HISTORY: usize = 64;
const BACKOFF: [u64; 3] = [2, 6, 15];
// The provider has an 8 s timeout once dispatched. Include time spent
// waiting for the worker to finish a homepage sync or service request.
const BATCH_DEADLINE: Duration = Duration::from_secs(12);

#[derive(Default)]
pub(super) struct Session {
    serial: u64,
    pending_until: Option<Instant>,
    retry: Option<Instant>,
    failures: usize,
    skipped: u8,
    waiting_for: Option<u64>,
}

impl Session {
    pub(super) fn reset(&mut self) {
        *self = Self {
            serial: self.serial.wrapping_add(1),
            ..Default::default()
        };
    }
    pub(super) fn cancel_wait(&mut self) {
        self.waiting_for = None;
    }
    pub(super) fn waiting(&self) -> bool {
        self.waiting_for.is_some()
    }
    pub(super) fn playing(&mut self) {
        self.skipped = 0;
    }
}

impl AppState {
    pub(crate) fn personal_fm_active(&self) -> bool {
        self.itinerary.scoped && self.itinerary.personal_fm
    }

    pub(crate) fn fm_caption(&self) -> &'static str {
        if self.fm.failures > BACKOFF.len() {
            crate::i18n::text("暂时没有新歌 · 点下一首重试", "No songs yet · Select Next to retry")
        } else if self.fm.retry.is_some() {
            crate::i18n::text("正在重试加载新歌", "Retrying…")
        } else if self.fm.pending_until.is_some() {
            crate::i18n::text("正在加载下一批", "Loading more songs…")
        } else {
            crate::i18n::text("自动续播", "Autoplay")
        }
    }

    pub(crate) fn stop_personal_fm(&mut self) {
        self.fm.reset();
        self.itinerary.personal_fm = false;
        self.itinerary.multi = false;
    }

    // Only the explicitly opened FM list is a radio. A daily pick, history
    // item or search result can refer to precisely the same recording.
    pub(crate) fn play_browsed_online(&mut self, song: OnlineSong, cx: &mut Context<Self>) {
        if self.browsing_fm {
            if let Some(at) = Self::queue_from_list(&song, &self.online_songs) {
                self.start_personal_fm(self.online_songs.clone(), at, true, cx);
            }
        } else {
            self.play_online(song, cx);
        }
    }

    pub(super) fn start_personal_fm(
        &mut self,
        initial: Vec<OnlineSong>,
        index: usize,
        open_player: bool,
        cx: &mut Context<Self>,
    ) {
        self.begin_station(initial, index, open_player, false, cx);
    }

    pub(crate) fn mixed_fm(&self) -> bool {
        self.personal_fm_active() && self.itinerary.multi
    }

    pub(super) fn begin_station(
        &mut self,
        mut initial: Vec<OnlineSong>,
        index: usize,
        open_player: bool,
        multi: bool,
        cx: &mut Context<Self>,
    ) {
        if index >= initial.len() {
            return;
        }
        self.start_online_order(initial[index].clone(), open_player, cx, |state| {
            state.itinerary.scoped = true;
            state.itinerary.personal_fm = true;
            state.itinerary.multi = multi;
            state.itinerary.previous.extend(initial.drain(..index).map(QueueTrack::Online));
            state.online_queue = vec![initial.remove(0)];
            state.online_queue_pos = 0;
            state.append_fm(initial);
        });
    }

    fn append_fm(&mut self, songs: Vec<OnlineSong>) -> Vec<OnlineSong> {
        let mut seen: HashSet<_> = self
            .itinerary
            .previous
            .iter()
            .chain(self.manual_queue.iter().map(|entry| &entry.track))
            .filter_map(|t| match t {
                QueueTrack::Online(s) => Some((s.provider.clone(), s.id.clone())),
                QueueTrack::Local(..) => None,
            })
            .collect();
        if let Some(s) = self.online_queue.get(self.online_queue_pos) {
            seen.insert((s.provider.clone(), s.id.clone()));
        }
        let fresh: Vec<_> = songs
            .into_iter()
            .filter(|s| seen.insert((s.provider.clone(), s.id.clone())))
            .collect();
        for song in &fresh {
            let entry = self.queued(QueueTrack::Online(song.clone()));
            self.manual_queue.push_back(entry);
        }
        fresh
    }

    pub(super) fn ensure_fm_tail(&mut self, cx: &mut Context<Self>) {
        if !self.personal_fm_active() {
            return;
        }
        let excess = self.itinerary.previous.len().saturating_sub(HISTORY);
        self.itinerary.previous.drain(..excess);
        if self.fm.pending_until.is_some()
            || self.fm.retry.is_some()
            || self.fm.failures > BACKOFF.len()
        {
            return;
        }
        // Count playable entries, not broken local links left for relinking.
        if self
            .manual_queue
            .iter()
            .filter(|q| match &q.track {
                QueueTrack::Online(_) => true,
                QueueTrack::Local(path, cue) => self.find_local_track(path, *cue).is_some(),
            })
            .take(if self.mixed_fm() { 5 } else { 2 })
            .count()
            >= if self.mixed_fm() { 5 } else { 2 }
        {
            return;
        }
        self.fm.serial = self.fm.serial.wrapping_add(1);
        let request = self.fm.serial;
        self.fm.pending_until = Some(Instant::now() + BATCH_DEADLINE);
        let req = if self.mixed_fm() {
            self.studio.round = self.studio.round.wrapping_add(1);
            netease::Req::Discover {
                serial: request,
                mode: netease::discover::Purpose::Tail,
                providers: self.sources.selection.providers(),
                round: self.studio.round,
            }
        } else {
            netease::Req::MoreFm { request }
        };
        if !self
            .netease
            .as_ref()
            .is_some_and(|worker| worker.tx.send(req).is_ok())
        {
            self.accept_fm_batch(request, Err(crate::i18n::text("漫游服务暂不可用", "Radio is temporarily unavailable").into()), cx);
        }
        cx.notify();
    }

    pub(super) fn expecting_mixed(&self, request: u64) -> bool {
        self.mixed_fm() && self.fm.pending_until.is_some() && request == self.fm.serial
    }

    pub(super) fn accept_fm_batch(
        &mut self,
        request: u64,
        result: Result<Vec<OnlineSong>, String>,
        cx: &mut Context<Self>,
    ) {
        if !self.personal_fm_active()
            || self.fm.pending_until.is_none()
            || request != self.fm.serial
        {
            return;
        }
        self.fm.pending_until = None;
        let error = match result {
            Ok(batch) => {
                let fresh = self.append_fm(batch);
                if !fresh.is_empty() {
                    self.fm.failures = 0;
                    self.fm.retry = None;
                    if !self.mixed_fm()
                        && let Some(home) = &mut self.online_home
                    {
                        home.fm.clone_from(&fresh);
                    }
                    if !self.mixed_fm() && self.browsing_fm {
                        // Keep the current rows in place when the next page arrives.
                        self.online_songs.extend(fresh);
                        let drop_count = self.online_songs.len().saturating_sub(HISTORY);
                        self.online_songs.drain(..drop_count);
                    }
                    self.refresh_playback_successor();
                    self.save_queue(false);
                    cx.notify();
                    return;
                }
                crate::i18n::text("私人漫游暂时没有新歌", "Personal radio has no new songs right now").to_owned()
            }
            Err(message) => message,
        };
        let delay = BACKOFF.get(self.fm.failures);
        self.fm.failures += 1;
        if let Some(&seconds) = delay {
            self.fm.retry = Some(Instant::now() + Duration::from_secs(seconds));
        } else {
            self.fm.cancel_wait();
            self.show_toast(crate::ui_format!("{error}，点下一首重试", "{error} · Select Next to retry"), self.palette().accent, cx);
        }
        cx.notify();
    }

    pub(super) fn await_fm_tail(&mut self, manual: bool, cx: &mut Context<Self>) {
        if manual || self.fm.failures > BACKOFF.len() {
            self.fm.failures = 0;
            self.fm.retry = None;
        }
        self.fm.waiting_for = Some(self.playback_generation);
        self.ensure_fm_tail(cx);
        cx.notify();
    }

    // Run only after the sleep timer has had a chance to cancel advancement.
    pub(super) fn fm_tick(&mut self, now: Instant, cx: &mut Context<Self>) -> bool {
        if !self.personal_fm_active() {
            return false;
        }
        if self
            .fm
            .pending_until
            .is_some_and(|deadline| now >= deadline)
        {
            self.accept_fm_batch(self.fm.serial, Err(crate::i18n::text("私人漫游加载超时", "Personal radio timed out").into()), cx);
        } else if self.fm.retry.is_some_and(|when| now >= when) {
            self.fm.retry = None;
            self.ensure_fm_tail(cx);
        }
        if self.fm.waiting_for != Some(self.playback_generation) {
            return false;
        }
        if self.play_next_manual(cx) {
            self.fm.cancel_wait();
            return true;
        }
        self.ensure_fm_tail(cx);
        true
    }

    pub(super) fn skip_failed_fm_song(&mut self, cx: &mut Context<Self>) {
        if !self.personal_fm_active()
            || self.listening.blocks_next()
            || self.repeat == RepeatMode::One
        {
            return;
        }
        self.fm.skipped = self.fm.skipped.saturating_add(1);
        if self.fm.skipped <= 3 {
            self.await_fm_tail(false, cx);
        } else {
            self.fm.cancel_wait();
            self.show_toast(
                crate::i18n::text("连续多首无法播放，请检查网络或登录状态", "Several songs couldn’t play. Check your connection or sign in again."),
                self.palette().accent,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests;

use super::*;
use serde::{Deserialize, Serialize};

/// A scoped queue never falls through into library order. Personal FM can
/// extend its tail. The back stack is independent of listening statistics.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Itinerary {
    pub(crate) scoped: bool,
    pub(crate) personal_fm: bool,
    pub(super) multi: bool,
    pub(super) previous: VecDeque<QueueTrack>,
}

impl Itinerary {
    pub(super) fn load() -> Self {
        Self::default()
    }
}

impl AppState {
    pub(super) fn current_queue_track(&self) -> Option<QueueTrack> {
        if let Some(track) = self.current_track() {
            Some(QueueTrack::Local(track.path.clone(), track.cue_start))
        } else if let Some(song) = self.online_queue.get(self.online_queue_pos) {
            // A pending alternate is only a playback attempt for this queue entry.
            Some(QueueTrack::Online(song.clone()))
        } else {
            self.current_online_song().map(QueueTrack::Online)
        }
    }

    pub(super) fn queued(&mut self, track: QueueTrack) -> QueuedTrack {
        self.next_queue_id = self.next_queue_id.wrapping_add(1);
        QueuedTrack {
            id: self.next_queue_id,
            track,
        }
    }

    pub(super) fn remember_departure(&mut self) {
        if let Some(song) = self.current_queue_track() {
            self.itinerary.previous.push_back(song);
        }
    }

    pub(super) fn leave_scope(&mut self) {
        self.fm.reset();
        if self.itinerary.scoped {
            self.manual_queue.clear();
        }
        self.itinerary = Itinerary::default();
        self.saved_queues.invalidate_undo();
    }

    // Commit a new playlist only once a download is present or the playback
    // worker accepted the request. A rejected switch leaves the live transport,
    // cursor, scoped tail, FM state and shuffle history attached to the old song.
    pub(super) fn start_online_order(
        &mut self,
        song: netease::OnlineSong,
        open_player: bool,
        cx: &mut Context<Self>,
        install: impl FnOnce(&mut Self),
    ) -> bool {
        let accepted = self.send_play_with_order(song, None, open_player, cx, |state| {
            state.leave_scope();
            state.shuffle_played.clear();
            install(state);
        });
        if accepted {
            // Persist while still buffering, including cancellation before first output.
            self.save_queue(false);
        }
        accepted
    }

    pub(super) fn reset_order(&mut self) {
        self.fm.reset();
        self.itinerary.personal_fm = false;
        self.itinerary.multi = false;
        self.saved_queues.invalidate_undo();
        self.itinerary.scoped = true;
        self.itinerary.previous.clear();
        self.manual_queue.clear();
    }

    pub(crate) fn play_from_selection(
        &mut self,
        order: &[usize],
        row: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(&start) = order.get(row).filter(|&&i| i < self.tracks.len()) else {
            return;
        };
        self.reset_order();
        self.shuffle_played.clear();
        for (i, &index) in order.iter().enumerate() {
            if i == row {
                continue;
            }
            let Some(track) = self.tracks.get(index) else {
                continue;
            };
            let item = QueueTrack::Local(track.path.clone(), track.cue_start);
            if i < row {
                self.itinerary.previous.push_back(item);
            } else {
                let next = self.queued(item);
                self.manual_queue.push_back(next);
            }
        }
        self.play_index_in(start, true, cx);
    }

    pub(crate) fn play_history_queue(&mut self, tracks: Vec<QueueTrack>, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        self.reset_order();
        for track in tracks {
            let next = self.queued(track);
            self.manual_queue.push_back(next);
        }
        self.play_next_manual(cx);
        // The old song does not belong to the newly reconstructed session.
        self.itinerary.previous.clear();
        self.save_queue(false);
        self.refresh_playback_successor();
        cx.notify();
    }

    pub(super) fn queued_track_available(&self, track: &QueueTrack) -> bool {
        match track {
            QueueTrack::Local(path, cue) => self.find_local_track(path, *cue).is_some(),
            QueueTrack::Online(song) => self.can_start_online(song),
        }
    }

    pub(super) fn play_previous_queued(&mut self, cx: &mut Context<Self>) -> bool {
        if self.itinerary.previous.is_empty() {
            return false;
        }
        let Some(index) = self
            .itinerary
            .previous
            .iter()
            .rposition(|track| self.queued_track_available(track))
        else {
            self.show_toast(crate::i18n::text("上一首暂时不可用", "Previous track unavailable"), self.palette().text_muted, cx);
            return true;
        };
        let previous = self.itinerary.previous.remove(index).unwrap();
        let current = self.current_queue_track();
        let entry = self.queued(previous.clone());
        self.manual_queue.push_front(entry);
        let depth = self.itinerary.previous.len();
        if self.play_manual_entry_at(0, cx) {
            self.itinerary.previous.truncate(depth);
            if let Some(track) = current {
                let current = self.queued(track);
                self.manual_queue.push_front(current);
            }
            // If a skipped track becomes available it still belongs between
            // the track just selected and the one we were listening to.
            for skipped in self.itinerary.previous.split_off(index).into_iter().rev() {
                let entry = self.queued(skipped);
                self.manual_queue.push_front(entry);
            }
        } else {
            // A rejected request puts the temporary entry back at the front.
            self.manual_queue.pop_front();
            self.itinerary.previous.insert(index, previous);
        }
        self.refresh_playback_successor();
        self.save_queue(false);
        cx.notify();
        true
    }

    pub(super) fn cycle_scope(&mut self, cx: &mut Context<Self>) {
        let generation = self.playback_generation;
        let tail = self.manual_queue.len();
        let previous = self.itinerary.previous.len();
        let next_id = self.next_queue_id;
        if let Some(track) = self.current_queue_track() {
            self.itinerary.previous.push_back(track);
        }
        let ordered = std::mem::take(&mut self.itinerary.previous);
        for track in ordered {
            let entry = self.queued(track);
            self.manual_queue.push_back(entry);
        }
        self.play_next_manual(cx);
        if self.playback_generation == generation {
            // A refused wrap left its temporary entries in place. Restore
            // the back stack without duplicating the current track on retry.
            self.itinerary.previous = self.manual_queue.split_off(tail).into_iter()
                .take(previous).map(|entry| entry.track).collect();
            self.next_queue_id = next_id;
            return;
        }
        self.itinerary.previous.clear();
        self.save_queue(false);
    }

    // Freeze the remaining online context before inserting a different
    // source. The network player may replace online_queue with a singleton.
    pub(super) fn materialize_tail(&mut self) {
        if self.itinerary.scoped {
            return;
        }
        if self.online_queue.is_empty() {
            let Some(current) = self.selected else { return };
            let Some(album) = self
                .album_shelf
                .iter()
                .find(|item| item.indices.contains(&current))
            else {
                return;
            };
            let order = album.indices.clone();
            self.itinerary.scoped = true;
            let mut upcoming = false;
            for i in order {
                if i == current {
                    upcoming = true;
                    continue;
                }
                let Some(track) = self.tracks.get(i) else {
                    continue;
                };
                let track = QueueTrack::Local(track.path.clone(), track.cue_start);
                if upcoming {
                    let item = self.queued(track);
                    self.manual_queue.push_back(item);
                } else {
                    self.itinerary.previous.push_back(track);
                }
            }
            return;
        }
        self.itinerary.scoped = true;
        for song in self.online_queue.iter().take(self.online_queue_pos) {
            self.itinerary
                .previous
                .push_back(QueueTrack::Online(song.clone()));
        }
        for i in self.online_queue_pos.saturating_add(1)..self.online_queue.len() {
            let entry = self.queued(QueueTrack::Online(self.online_queue[i].clone()));
            self.manual_queue.push_back(entry);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::hub::native_preview::demo_track;
    use crate::state::listening_tools::StopAt;
    use gpui::TestAppContext;

    fn library(s: &mut AppState) {
        s.scan_rx = None;
        s.repeat = RepeatMode::Off;
        s.shuffle = false;
        s.tracks = (0..5)
            .map(|i| {
                let mut track = demo_track();
                track.path = format!("test-{i}.flac").into();
                if i > 2 {
                    track.album = "Other".into();
                }
                track
            })
            .collect();
    }

    #[gpui::test]
    fn album_insert_back_and_restore_order(cx: &mut TestAppContext) {
        let tmp = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
        app.update(cx, |s, cx| {
            library(s);
            s.play_from_selection(&[0, 1, 2], 0, cx);
            for (i, place) in [(3, QueuePlacement::Next), (4, QueuePlacement::Tail)] {
                s.queue_track(QueueTrack::Local(s.tracks[i].path.clone(), None), place, cx);
            }
            for (delta, expected) in [(1, 3), (1, 1), (-1, 3), (1, 1), (1, 2), (1, 4)] {
                s.step_playback(delta, cx);
                assert_eq!(s.selected, Some(expected));
            }
            assert!(!s.can_step_playback(1));
            assert_eq!(s.next_gapless_local_index(), None);
            s.step_playback(1, cx);
            assert_eq!(s.selected, Some(4));
            s.play_from_selection(&[0, 1, 2], 1, cx);
            assert_eq!(s.manual_queue.len(), 1);
            s.step_playback(-1, cx);
            assert_eq!(s.selected, Some(0));
        });
    }

    #[gpui::test]
    fn repeat_one_preserves_the_album_tail_until_a_manual_skip(cx: &mut TestAppContext) {
        let tmp = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
        app.update(cx, |s, cx| {
            library(s);
            s.play_from_selection(&[0, 1, 2], 0, cx);
            s.repeat = RepeatMode::One;
            s.refresh_playback_successor();
            let mut end = s.engine.snapshot();
            end.source = s.engine.current_source();
            end.track = s.tracks[0].path.clone();
            end.playing = false;
            end.ended = true;
            let generation = s.playback_generation;
            s.advance_playback(&end, cx);
            assert_ne!(s.playback_generation, generation);
            assert_eq!(s.selected, Some(0));
            assert_eq!(s.manual_queue.len(), 2);
            assert!(s.itinerary.previous.is_empty());
            s.step_playback(1, cx);
            assert_eq!(s.selected, Some(1));
            assert_eq!(s.manual_queue.len(), 1);
            assert_eq!(s.itinerary.previous.len(), 1);
        });
    }

    #[gpui::test]
    fn timer_overrides_queue_shuffle_and_repeat(cx: &mut TestAppContext) {
        let tmp = tempfile::tempdir().unwrap();
        let app = cx.new(|cx| AppState::new(cx, tmp.path().into()));
        app.update(cx, |s, cx| {
            library(s);
            s.play_from_selection(&[0, 1, 3], 0, cx);
            s.repeat = RepeatMode::One;
            s.shuffle = true;
            s.set_stop_at(Some(StopAt::Track), cx);
            assert!(s.sleep_at_boundary(cx));
            assert_eq!(s.selected, Some(0));
            assert_eq!(s.manual_queue.len(), 2);
            s.set_stop_at(Some(StopAt::Album), cx);
            assert!(s.sleep_at_boundary(cx));
            assert_eq!(s.selected, Some(1));
            assert!(s.sleep_at_boundary(cx));
            assert_eq!(s.selected, Some(1));
            assert_eq!(s.manual_queue.len(), 1);
            assert_eq!(s.listening.stop, None);
            let now = Instant::now();
            s.set_stop_at(Some(StopAt::Deadline(now)), cx);
            assert!(s.listening_tick(&s.engine.snapshot(), now, cx));
            assert_eq!(s.listening.stop, None);
            assert!(!s.listening_tick(&s.engine.snapshot(), now, cx));
        });
    }
}

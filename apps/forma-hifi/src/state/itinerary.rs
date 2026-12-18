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

    pub(super) fn play_previous_queued(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(previous) = self.itinerary.previous.pop_back() else {
            return false;
        };
        if let QueueTrack::Local(path, cue) = &previous
            && self.find_local_track(path, *cue).is_none()
        {
            self.itinerary.previous.push_back(previous);
            self.show_toast("上一首暂时不可用", self.palette().text_muted, cx);
            return true;
        }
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
        } else {
            self.itinerary.previous.push_back(previous);
        }
        self.refresh_playback_successor();
        self.save_queue(false);
        cx.notify();
        true
    }

    pub(super) fn cycle_scope(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.current_queue_track() {
            self.itinerary.previous.push_back(track);
        }
        let ordered = std::mem::take(&mut self.itinerary.previous);
        for track in ordered {
            let entry = self.queued(track);
            self.manual_queue.push_back(entry);
        }
        self.play_next_manual(cx);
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

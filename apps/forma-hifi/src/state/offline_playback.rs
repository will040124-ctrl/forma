//! Use the local audio file with the original online identity. The cursor,
//! playback checkpoint and previous/next logic still belong to that playlist.
use super::*;
use crate::netease::OnlineSong;
use folia_core::AudioInput;

impl AppState {
    // Keep unavailable entries in place. Re-adding a source or reconnecting a
    // drive must restore the original playlist, including duplicate entries.
    pub(super) fn can_start_online(&self, song: &OnlineSong) -> bool {
        self.sources.selection.added.contains(&song.provider)
            || self.present_download(song).is_some()
    }

    pub(super) fn unavailable_song(&mut self, cx: &mut Context<Self>) {
        self.show_toast(
            crate::i18n::text("没有可用的离线文件，请先添加原音源", "No offline copy. Add the original music service first."),
            self.palette().error,
            cx,
        );
    }

    pub(super) fn online_neighbor(&self, current: usize, delta: i64, wrap: bool) -> Option<usize> {
        let len = self.online_queue.len() as i64;
        if current >= self.online_queue.len() {
            return None;
        }
        let start = (current as i64).checked_add(delta)?;
        let direction = delta.signum();
        for offset in 0..len {
            let pos = start.checked_add(offset * direction)?;
            if !wrap && !(0..len).contains(&pos) {
                break;
            }
            let index = pos.rem_euclid(len) as usize;
            if self.can_start_online(&self.online_queue[index]) {
                return Some(index);
            }
            if delta == 0 {
                break;
            }
        }
        None
    }

    // Preserve the exact occurrence of a repeated song, even while buffering.
    pub(super) fn play_online_at(
        &mut self,
        index: usize,
        open_player: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(song) = self.online_queue.get(index).cloned() else {
            return false;
        };
        if self.send_play_with_order(song, None, open_player, cx, |state| {
            state.online_queue_pos = index;
        }) {
            self.save_queue(false);
            true
        } else {
            false
        }
    }

    pub(crate) fn offline_for_play(&self, song: &OnlineSong) -> Option<usize> {
        if !self.downloads.prefer_local && self.sources.selection.added.contains(&song.provider) {
            return None;
        }
        self.linked_download(song)
    }

    pub(crate) fn linked_download(&self, song: &OnlineSong) -> Option<usize> {
        self.offline.lookup(song).map(|item| item.index)
    }

    pub(crate) fn present_download(&self, song: &OnlineSong) -> Option<usize> {
        self.offline
            .copies(song)
            .find(|item| {
                self.tracks
                    .get(item.index)
                    .is_some_and(|t| item.exists(&t.path))
            })
            .map(|item| item.index)
    }

    pub(crate) fn offline_entries(&self) -> Vec<&crate::offline::Item> {
        use crate::downloads::Filter;
        let filter = self.downloads.filter;
        if filter == Filter::Favorites {
            let paths: HashSet<_> = self.resolved_favorite_indices().into_iter().collect();
            let saved: HashSet<_> = self
                .saved_online()
                .iter()
                .map(|s| (s.provider.as_str(), s.id.as_str()))
                .collect();
            return self
                .offline
                .items
                .iter()
                .filter(|i| {
                    paths.contains(&i.index)
                        || i.id
                            .as_deref()
                            .is_some_and(|id| saved.contains(&(i.provider, id)))
                })
                .collect();
        }
        self.offline
            .items
            .iter()
            .filter(|i| match filter {
                Filter::Provider(p) => p == i.provider,
                Filter::Unlinked => i.id.is_none(),
                Filter::Duplicates => self.offline.duplicate(i),
                _ => true,
            })
            .collect()
    }

    // A managed copy shares the original cross-platform save. Legacy path-based
    // favorites keep their own identity, as do unverified single files.
    pub(super) fn downloaded_song(&self, i: usize) -> Option<OnlineSong> {
        let item = self.offline.item_at(i)?;
        let track = self.tracks.get(i)?;
        let id = item.id.as_ref()?;
        if !item.exists(&track.path) {
            return None;
        }
        if let Some(saved) = self
            .saved_online()
            .iter()
            .find(|s| s.provider == item.provider && s.id == *id)
        {
            return Some(saved.clone());
        }
        let album_id = track.online_album_id.as_deref().and_then(|id| {
            let id = id.rsplit(':').next()?;
            netease::valid_online_id(item.provider, id).then(|| id.to_owned())
        });
        Some(OnlineSong {
            provider: item.provider.to_owned(),
            id: id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            album_id,
            duration: track.duration,
            cover_url: None,
        })
    }

    pub(crate) fn playing_download_index(&self) -> Option<usize> {
        if !self.playing_download {
            return None;
        }
        let now = self.now_online.as_ref()?;
        self.local_paths.get(&now.path).copied()
    }

    pub(crate) fn playing_online_cover(&self) -> Option<Arc<RenderImage>> {
        if self.playing_download {
            self.playing_download_index().and_then(|i| self.cover_of(i))
        } else {
            self.online_covers.get("now").cloned()
        }
    }

    pub(super) fn start_downloaded_song(
        &mut self,
        song: OnlineSong,
        i: usize,
        resume: Option<f64>,
        open_player: bool,
        cx: &mut Context<Self>,
    ) {
        let started = self.timing.as_ref().map(|_| Instant::now());
        let track = &self.tracks[i];
        let path = track.path.clone();
        let duration = track.duration;
        let quality = crate::ui_format!("离线 · {}", "Offline · {}", track.spec.codec);
        let gain = track.replay_gain();
        self.transport_wake.notify_one();
        self.cancel_online_request();
        let request = self.playback_generation.wrapping_add(1);
        self.relay = relay::Relay::new(&song);
        self.begin_song_request(&song, request, started, Some(path.clone()), cx);
        let mut now = Self::paused_online_track(&song);
        now.path = path.clone();
        self.checkpoint_online_request(song, resume);
        self.engine.command(Command::SetTrackReplayGain(gain));
        self.start_song_stream(request, path.into(), duration, quality, now);
        if open_player {
            self.goto_play_room(cx);
        }
        cx.notify();
    }

    pub(super) fn start_song_stream(
        &mut self,
        request: u64,
        input: AudioInput,
        duration: f64,
        quality: String,
        now: NowPlaying,
    ) {
        self.online_play_error = None;
        self.engine.command(Command::PlayStream {
            input: crate::online_audio::stream_input(input),
            request,
            duration_hint: duration,
        });
        self.selected = None;
        if let Some(pos) = self.online_resume_position
            && pos > 0.0
            && (duration <= 0.0 || pos < duration)
        {
            let seek = self.engine.seek(pos);
            self.seek_intent = Some((pos as f32, Instant::now(), seek));
        }
        self.now_quality = quality;
        self.now_online = Some(now);
        self.online_open = false;
        self.online_status = if self.playing_download {
            crate::i18n::text("正在打开本地音频", "Opening local file")
        } else {
            crate::i18n::text("正在缓冲音频", "Buffering")
        }
        .into();
    }
}

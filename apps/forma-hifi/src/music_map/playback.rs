use super::*;
use crate::state::AppState;
use gpui::Context;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

#[derive(Default)]
pub(crate) struct Analysis {
    key: Option<(u64, u64)>,
    requested: Option<Instant>,
    pub(crate) ready: Option<Arc<MusicMap>>,
    // A slow analysis can inform an explicitly opened preview without
    // moving previously scheduled cuts in an ongoing live performance.
    pub(crate) preview: Option<Arc<MusicMap>>,
}

pub(crate) fn cache_path(dir: &Path, path: &Path, start: f64, duration: f64) -> Option<PathBuf> {
    let meta = fs::metadata(path).ok()?;
    let stamp = meta
        .modified()
        .ok()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let mut key = Sha256::new();
    key.update(path.as_os_str().as_encoded_bytes());
    key.update(meta.len().to_le_bytes());
    key.update(stamp.to_le_bytes());
    key.update(start.to_le_bytes());
    key.update(duration.to_le_bytes());
    Some(dir.join(format!("{:x}.json", key.finalize())))
}

fn load(path: &Path) -> Option<MusicMap> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take((MAX_BINS * 20) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    let (bins, bands, recording) = serde_json::from_slice(&bytes).ok()?;
    MusicMap::new(bins, bands, recording)
}

fn save(path: &Path, map: &MusicMap) -> Option<()> {
    let dir = path.parent()?;
    fs::create_dir_all(dir).ok()?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).ok()?;
    tmp.write_all(&serde_json::to_vec(&(&map.bins, map.bands, map.recording)).ok()?)
        .ok()?;
    tmp.persist(path).ok()?;
    // Limit disk use to the most recent analyses. Only touch our hashed files.
    let mut entries: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let hash = name.strip_suffix(".json")?;
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Some((e.metadata().ok()?.modified().ok()?, e.path()))
        })
        .collect();
    entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, old) in entries.into_iter().skip(128) {
        let _ = fs::remove_file(old);
    }
    Some(())
}

pub(crate) fn cached(
    dir: Option<&Path>,
    path: &Path,
    start: f64,
    seconds: f64,
    stop: &AtomicBool,
) -> Option<MusicMap> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let key = dir.and_then(|root| cache_path(root, path, start, seconds));
    if let Some(hit) = key.as_deref().and_then(load) {
        return Some(hit);
    }
    let map = MusicMap::decode(path, start, seconds, stop)?;
    if let Some(ref file) = key
        && !stop.load(Ordering::Relaxed)
        && dir.and_then(|root| cache_path(root, path, start, seconds)) == key
    {
        save(file, &map);
    }
    Some(map)
}

impl AppState {
    pub(crate) fn update_music_map(&mut self, song: u64, cx: &mut Context<Self>) {
        use crate::lyrics_page::LyricStyle;
        // Online playback and tracks outside the analysis window still
        // have a decoder clock. Give the edit its bounds before any return.
        if cfg!(all(windows, feature = "cinema-preview"))
            && matches!(
                self.lyric_style,
                LyricStyle::Coast | LyricStyle::Roma | LyricStyle::Orbit | LyricStyle::Journal
            )
        {
            let duration = self.transport_duration();
            if let Some(stage) = &mut self.lyric {
                stage.attach_transport(duration, self.lyric_sources.preferences.source().offset_ms);
            }
        }
        let key = (song, self.playback_generation);
        let enabled = (self.lyric_style.uses_rhythm()
            || self.lyric_style == LyricStyle::Roma
            || self.scenes.editing()
            || (self.scenes.prefs.director != crate::scene_engine::performance::Mode::Original
                && matches!(self.lyric_style, LyricStyle::Doom | LyricStyle::Nebbia)))
            && !self.reduced
            && self.now_online.is_none()
            && self.pending_online.is_none()
            && self
                .current_track()
                .is_some_and(|t| t.duration > 16. && t.duration <= LIMIT);
        // Keep a completed map when switching styles or reducing motion.
        // A new track invalidates the visual attachment, not its library summary.
        if self.analysis.key.is_some()
            && (self.analysis.key != Some(key) || (!enabled && self.analysis.ready.is_none()))
        {
            self.analysis = Analysis::default();
        }
        if !enabled {
            return;
        }
        if self.analysis.key == Some(key) {
            // Sidecars and manual lyric replacements may arrive after the map.
            if let (Some(stage), Some(map)) = (&mut self.lyric, &self.analysis.ready) {
                stage.attach_music(map, self.lyric_sources.preferences.source().offset_ms);
            }
            return;
        }
        if (!self.snap.playing && !self.scenes.editing())
            || !self.snapshot_matches_track(&self.snap)
        {
            return;
        }
        if let Some(index) = self.selected {
            self.analysis.key = Some(key);
            self.analysis.requested = Some(Instant::now());
            self.request_rhythm(index, cx);
        }
    }

    pub(crate) fn accept_rhythm(
        &mut self,
        index: usize,
        map: Arc<MusicMap>,
        cx: &mut Context<Self>,
    ) {
        // A late analysis can inform later plays, never recut an ongoing scene.
        let key = (self.stage_song_id(), self.playback_generation);
        if self.selected != Some(index) || self.analysis.key != Some(key) {
            return;
        }
        let early = self
            .analysis
            .requested
            .take()
            .is_some_and(|t| t.elapsed() <= Duration::from_millis(1500));
        if early || !self.snap.playing {
            self.analysis.ready = Some(map);
            self.update_music_map(key.0, cx);
        } else {
            self.analysis.preview = Some(map);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_boundaries_cache_invalidation_and_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cue.wav");
        forma_audio::decode::tests_support::write_wav(&path, 44_100, 3.);
        let stop = AtomicBool::new(false);
        let key = |at| cache_path(dir.path(), &path, at, 1.).unwrap();
        let a = key(0.);
        let b = key(1.001);
        assert_ne!(a, b);
        let map = cached(Some(dir.path()), &path, 1.001, 1., &stop).unwrap();
        assert_eq!(map.bins.len(), 100);
        assert_eq!(load(&b), Some(map));
        fs::write(&b, b"broken").unwrap();
        assert!(cached(Some(dir.path()), &path, 1.001, 1., &stop).is_some());
        assert!(load(&b).is_some());
        stop.store(true, Ordering::Relaxed);
        assert!(cached(Some(dir.path()), &path, 0., 1., &stop).is_none());
        assert!(!a.exists());
        forma_audio::decode::tests_support::write_wav(&path, 44_100, 2.);
        assert_ne!(b, key(1.001));
    }
}

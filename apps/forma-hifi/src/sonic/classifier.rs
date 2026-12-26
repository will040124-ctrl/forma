//! Offline music tagging. This optional pass has a separate clock, cache and
//! cancellation lifetime from the beat map used by playback and lyrics.
//! The classifier sees local PCM excerpts only. No PCM or mel data is stored.
mod features;
mod runtime;

use super::{AppState, Arc, AtomicBool, Context, HashMap, HashSet, Ordering, Source, cache};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use tokio::sync::mpsc;

const MISSING: u8 = u8::MAX;
const GENERATION: &str = "atlas-msd-vgg-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Estimate([u8; 3]);

// Class order follows musicnn/configuration.py (MSD_LABELS). Discard
// listener demographics, historical guesses and descriptors such as
// 'beautiful'. Closely related spellings share one canonical local key.
fn class(id: u8) -> Option<(usize, &'static str)> {
    const STYLE: usize = 0;
    const CHARACTER: usize = 1;
    const INSTRUMENT: usize = 2;
    Some(match id {
        0 => (STYLE, "Rock"),
        1 => (STYLE, "Pop"),
        2 => (STYLE, "Alternative"),
        3 => (STYLE, "Indie"),
        4 | 18 | 41 => (STYLE, "Electronic"),
        6 => (STYLE, "Dance"),
        8 => (STYLE, "Alternative Rock"),
        9 => (STYLE, "Jazz"),
        11 | 42 => (STYLE, "Metal"),
        12 | 22 => (CHARACTER, "Chill"),
        14 => (STYLE, "Classic Rock"),
        15 => (STYLE, "Soul"),
        16 => (STYLE, "Indie Rock"),
        17 => (CHARACTER, "Mellow"),
        20 => (STYLE, "Folk"),
        23 => (INSTRUMENT, "Instrumental"),
        24 => (STYLE, "Punk"),
        26 => (STYLE, "Blues"),
        27 => (STYLE, "Hard Rock"),
        28 => (STYLE, "Ambient"),
        29 => (INSTRUMENT, "Acoustic"),
        30 => (STYLE, "Experimental"),
        32 => (INSTRUMENT, "Guitar"),
        33 => (STYLE, "Hip-Hop"),
        35 => (CHARACTER, "Party"),
        36 => (STYLE, "Country"),
        37 => (CHARACTER, "Easy listening"),
        40 => (STYLE, "Funk"),
        43 => (STYLE, "Progressive Rock"),
        45 => (STYLE, "R&B"),
        46 => (STYLE, "Indie Pop"),
        47 => (CHARACTER, "Melancholy"),
        48 => (STYLE, "House"),
        49 => (CHARACTER, "Cheerful"),
        _ => return None,
    })
}

impl Estimate {
    pub(crate) fn labels(self) -> impl Iterator<Item = &'static str> {
        self.0
            .into_iter()
            .filter_map(|id| class(id).map(|(_, label)| label))
    }

    fn valid(&self) -> bool {
        self.0
            .iter()
            .enumerate()
            .all(|(axis, &id)| id == MISSING || class(id).is_some_and(|(i, _)| i == axis))
    }

    fn decide(frames: &[[f32; 50]]) -> Self {
        let mut result = [MISSING; 3];
        let mut best = [0f32; 3];
        if frames.is_empty() {
            return Self(result);
        }
        for id in 0..50u8 {
            let Some((axis, _)) = class(id) else { continue };
            let mut sum = 0.;
            let mut support = 0usize;
            for frame in frames {
                let v = frame[id as usize];
                if !v.is_finite() || !(0.0..=1.).contains(&v) {
                    continue;
                }
                sum += v;
                support += usize::from(v >= 0.105);
            }
            // A single atypical bridge must not determine a whole song.
            // Sigmoid activations are ranking signals, not calibrated odds.
            let min = if frames.len() == 1 {
                0.34
            } else {
                match id {
                    0..=4 => 0.215,
                    12 | 17 | 22 | 35 | 37 | 47 | 49 => 0.14,
                    _ => 0.165,
                }
            };
            let score = sum / frames.len() as f32;
            if support * 2 > frames.len() && score >= min && score > best[axis] {
                result[axis] = id;
                best[axis] = score;
            }
        }
        Self(result)
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    results: HashMap<usize, Estimate>,
    failed: HashSet<usize>,
    unavailable: bool,
    worker: Option<Arc<AtomicBool>>,
}

impl Catalog {
    fn cancel(&mut self) {
        if let Some(stop) = self.worker.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl super::Index {
    pub(crate) fn estimate(&self, song: usize) -> Option<Estimate> {
        self.styles.results.get(&song).copied()
    }

    pub(crate) fn classifying(&self) -> bool {
        self.styles.worker.is_some()
    }

    pub(crate) fn classified(&self) -> usize {
        self.styles.results.len() + self.styles.failed.len()
    }

    pub(crate) fn style_fallback(&self) -> bool {
        self.styles.unavailable
    }

    pub(crate) fn stop_classifier(&mut self) {
        self.styles.cancel();
    }
}

fn load(dir: &Path, source: &Source, stamp: &str) -> Option<Estimate> {
    let mut bytes = Vec::new();
    fs::File::open(source.file(dir))
        .ok()?
        .take(512)
        .read_to_end(&mut bytes)
        .ok()?;
    let (version, ids): (String, [u8; 3]) = serde_json::from_slice(&bytes).ok()?;
    let result = Estimate(ids);
    (stamp == version && result.valid()).then_some(result)
}

fn save(dir: &Path, source: &Source, stamp: &str, tags: Estimate) -> Option<()> {
    fs::create_dir_all(dir).ok()?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).ok()?;
    serde_json::to_writer(&mut tmp, &(stamp, tags.0)).ok()?;
    tmp.flush().ok()?;
    tmp.persist(source.file(dir)).ok()?;
    Some(())
}

type Batch = Vec<(usize, Option<Estimate>)>;
enum Update {
    Done(Batch),
    Unavailable,
}

fn send(batch: &mut Batch, tx: &mpsc::Sender<Update>) -> bool {
    batch.is_empty()
        || tx
            .blocking_send(Update::Done(std::mem::take(batch)))
            .is_ok()
}

fn run(work: Vec<(usize, Source)>, stop: &AtomicBool, tx: &mpsc::Sender<Update>) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // Only this short-lived worker changes priority. Playback owns its own clock.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let root = cache::root().map(|p| p.join(GENERATION));
    let mut pending = Vec::new();
    let mut batch = Vec::new();
    // Report saved results before starting inference for a new album.
    for (song, source) in work {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let stamp = source.stamp();
        if let (Some(dir), Some(key)) = (&root, &stamp)
            && let Some(result) = load(dir, &source, key)
        {
            batch.push((song, Some(result)));
            if batch.len() >= 256 && !send(&mut batch, tx) {
                return;
            }
        } else {
            pending.push((song, source, stamp));
        }
    }
    if !send(&mut batch, tx) || pending.is_empty() || stop.load(Ordering::Relaxed) {
        return;
    }
    let Some(session) = runtime::Session::new() else {
        let _ = tx.blocking_send(Update::Unavailable);
        return;
    };
    let mut frontend = features::Frontend::new();
    for (position, (song, source, stamp)) in pending.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let samples = frontend.patches(&source.path, source.start, source.seconds, stop);
        let mut frames = Vec::with_capacity(samples.len());
        for input in samples {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Some(output) = session.predict(&input) else {
                send(&mut batch, tx);
                let _ = tx.blocking_send(Update::Unavailable);
                return;
            };
            frames.push(output);
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if frames.is_empty() || source.stamp() != stamp {
            batch.push((song, None));
        } else {
            let result = Estimate::decide(&frames);
            if let (Some(folder), Some(key)) = (&root, &stamp) {
                let _ = save(folder, &source, key, result);
            }
            batch.push((song, Some(result)));
        }
        let stride = match position {
            0 => 1,
            1..=15 => 4,
            16..=255 => 16,
            _ => 48,
        };
        if batch.len() >= stride && !send(&mut batch, tx) {
            return;
        }
    }
    send(&mut batch, tx);
}

impl AppState {
    pub(crate) fn classify_library(&mut self, cx: &mut Context<Self>) {
        if !cfg!(windows)
            || cfg!(test)
            || !self.atlas.local_visible()
            || self.sonic.paused()
            || self.sonic.classifying()
            || self.sonic.style_fallback()
            || self.sonic.classified() >= self.tracks.len()
        {
            return;
        }
        let work = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                self.sonic.estimate(*i).is_none() && !self.sonic.styles.failed.contains(i)
            })
            .map(|(i, track)| (i, Source::from(track)))
            .collect::<Vec<_>>();
        if work.is_empty() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let (tx, mut rx) = mpsc::channel::<Update>(3);
        if std::thread::Builder::new()
            .name("forma-local-tags".into())
            .spawn(move || run(work, &cancel, &tx))
            .is_err()
        {
            self.sonic.styles.unavailable = true;
            return;
        }
        self.sonic.styles.worker = Some(stop.clone());
        cx.spawn(async move |weak, cx| {
            loop {
                let result = rx.recv().await;
                let more = weak
                    .update(cx, |s, cx| {
                        if !s
                            .sonic
                            .styles
                            .worker
                            .as_ref()
                            .is_some_and(|running| Arc::ptr_eq(running, &stop))
                        {
                            return false;
                        }
                        match result {
                            Some(Update::Done(batch)) => {
                                for (index, result) in batch {
                                    if let Some(value) = result {
                                        s.sonic.styles.results.insert(index, value);
                                        if value.labels().next().is_some() {
                                            s.atlas_profile_changed(index);
                                        }
                                    } else {
                                        s.sonic.styles.failed.insert(index);
                                    }
                                }
                                s.sonic.revision = s.sonic.revision.wrapping_add(1);
                            }
                            Some(Update::Unavailable) => {
                                s.sonic.styles.unavailable = true;
                                s.sonic.styles.worker = None;
                            }
                            None => s.sonic.styles.worker = None,
                        }
                        cx.notify();
                        s.sonic.classifying()
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        })
        .detach();
    }
}

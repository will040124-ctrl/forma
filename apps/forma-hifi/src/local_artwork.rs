//! Loads artwork requested by the current viewport on a bounded background queue.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Context, RenderImage, Window};

use crate::state::{AppState, NEUTRAL_ART_LIGHT};
use crate::visual::{cover_image, palette_from_rgba};

const COVER_EDGE: u32 = 256;
const IMAGE_LIMIT: usize = 48;
const IMAGE_BYTE_LIMIT: usize = 16 * 1024 * 1024;
const MISSING_LIMIT: usize = 1024;
const SOURCE_LIMIT: usize = 2048;
const CONCURRENT_LOADS: usize = 2;

#[derive(Clone, Eq, PartialEq, Hash)]
enum CoverSource {
    Embedded(Arc<PathBuf>),
    AlbumFile(Arc<PathBuf>),
}

impl CoverSource {
    fn load(self) -> Option<Artwork> {
        let cover = match self {
            Self::Embedded(path) => forma_library::cover_rgba(&path, COVER_EDGE),
            Self::AlbumFile(path) => forma_library::file_cover_rgba(&path, COVER_EDGE),
        }?;
        let palette = palette_from_rgba(&cover.rgba, cover.width, cover.height);
        let mut hasher = DefaultHasher::new();
        (cover.width, cover.height, cover.rgba.as_ref()).hash(&mut hasher);
        Some(Artwork { image: cover_image(&cover), palette, fingerprint: hasher.finish() })
    }
}

#[derive(Clone)]
struct Artwork {
    image: Arc<RenderImage>,
    palette: [u32; 3],
    fingerprint: u64,
}

struct SharedArtwork {
    artwork: Artwork,
    sources: usize,
}

impl Artwork {
    fn pixel_bytes(&self) -> usize {
        self.image.as_bytes(0).map_or(0, <[u8]>::len)
    }
}

#[derive(Clone)]
enum CoverStatus {
    Pending,
    Missing,
    Ready(Artwork),
}

struct CachedCover {
    status: CoverStatus,
    last_used: u64,
}

#[derive(Default)]
pub(crate) struct LocalArtwork {
    cache: HashMap<CoverSource, CachedCover>,
    shared: HashMap<u64, Vec<SharedArtwork>>,
    index_sources: HashMap<usize, (Option<CoverSource>, CoverSource)>,
    wanted: Vec<CoverSource>,
    waiting: VecDeque<CoverSource>,
    priority: Option<CoverSource>,
    loading: usize,
    images: usize,
    image_bytes: usize,
    misses: usize,
    generation: u64,
    library_epoch: u64,
}

impl LocalArtwork {
    fn share(&mut self, artwork: Artwork) -> Artwork {
        let matches = self.shared.entry(artwork.fingerprint).or_default();
        // Compare the resized pixels as well as the fingerprint so that a hash
        // collision never substitutes a different cover.
        if let Some(existing) = matches.iter_mut().find(|existing| {
            existing.artwork.image.size(0) == artwork.image.size(0)
                && existing.artwork.image.as_bytes(0) == artwork.image.as_bytes(0)
        }) {
            existing.sources += 1;
            return existing.artwork.clone();
        }
        self.images += 1;
        self.image_bytes += artwork.pixel_bytes();
        matches.push(SharedArtwork { artwork: artwork.clone(), sources: 1 });
        artwork
    }

    fn release(&mut self, artwork: Artwork, window: &mut Window) {
        let Some(matches) = self.shared.get_mut(&artwork.fingerprint) else { return; };
        let Some(index) = matches.iter().position(|entry| Arc::ptr_eq(&entry.artwork.image, &artwork.image)) else {
            return;
        };
        matches[index].sources -= 1;
        if matches[index].sources == 0 {
            matches.swap_remove(index);
            if matches.is_empty() {
                self.shared.remove(&artwork.fingerprint);
            }
            self.images -= 1;
            self.image_bytes -= artwork.pixel_bytes();
            let _ = window.drop_image(artwork.image);
        }
    }

    fn get(&mut self, source: &CoverSource, priority: bool) -> CoverStatus {
        if let Some(cover) = self.cache.get_mut(source) {
            cover.last_used = self.generation;
            return cover.status.clone();
        }
        if priority {
            self.priority = Some(source.clone());
        }
        if !self.wanted.contains(source) {
            self.wanted.push(source.clone());
        }
        CoverStatus::Pending
    }

    fn take_jobs(&mut self) -> Vec<CoverSource> {
        // Keep pending work in view order across frames, discard scrolled-out requests,
        // and move a newly selected track ahead of the gallery.
        self.waiting.retain(|source| self.wanted.contains(source));
        for source in self.wanted.drain(..) {
            if !self.waiting.contains(&source) {
                self.waiting.push_back(source);
            }
        }
        if let Some(source) = self.priority.take()
            && let Some(position) = self.waiting.iter().position(|item| *item == source) {
            self.waiting.remove(position);
            self.waiting.push_front(source);
        }
        let count = self.waiting.len().min(CONCURRENT_LOADS.saturating_sub(self.loading));
        let jobs: Vec<_> = self.waiting.drain(..count).collect();
        for source in &jobs {
            self.cache.insert(source.clone(), CachedCover { status: CoverStatus::Pending, last_used: self.generation });
        }
        self.loading += jobs.len();
        jobs
    }

    fn finish(&mut self, epoch: u64, source: &CoverSource, artwork: Option<Artwork>) {
        self.loading -= 1;
        if epoch != self.library_epoch {
            return;
        }
        if !self.cache.contains_key(source) {
            return;
        }
        let status = if let Some(artwork) = artwork {
            CoverStatus::Ready(self.share(artwork))
        } else {
            self.misses += 1;
            CoverStatus::Missing
        };
        self.cache.get_mut(source).unwrap().status = status;
    }

    fn evict(&mut self, window: &mut Window) {
        let over_image_budget = |images, bytes| images > IMAGE_LIMIT || bytes > IMAGE_BYTE_LIMIT;
        let trim_images = over_image_budget(self.images, self.image_bytes);
        let trim_misses = self.misses > MISSING_LIMIT;
        let trim_sources = self.cache.len() > SOURCE_LIMIT;
        if !trim_images && !trim_misses && !trim_sources {
            return;
        }
        let mut candidates: Vec<_> = self.cache.iter()
            .filter(|(_, entry)| self.generation.saturating_sub(entry.last_used) > 1)
            .filter_map(|(source, entry)| match entry.status {
                CoverStatus::Ready(_) if trim_images || trim_sources => Some((source.clone(), entry.last_used, true)),
                CoverStatus::Missing if trim_misses || trim_sources => Some((source.clone(), entry.last_used, false)),
                _ => None,
            })
            .collect();
        candidates.sort_unstable_by_key(|(_, last_used, _)| *last_used);
        for (source, _, image) in candidates {
            let over_images = over_image_budget(self.images, self.image_bytes);
            let over_misses = self.misses > MISSING_LIMIT;
            let over_sources = self.cache.len() > SOURCE_LIMIT;
            if !over_images && !over_misses && !over_sources {
                break;
            }
            if over_sources || (image && over_images) || (!image && over_misses) {
                match self.cache.remove(&source).map(|entry| entry.status) {
                    Some(CoverStatus::Ready(artwork)) => self.release(artwork, window),
                    Some(CoverStatus::Missing) => self.misses -= 1,
                    _ => {}
                }
            }
        }
    }
}

impl AppState {
    fn local_cover_status(&self, index: usize, priority: bool) -> CoverStatus {
        let Some(track) = self.tracks.get(index) else { return CoverStatus::Missing; };
        let mut artwork = self.local_artwork.borrow_mut();
        if !artwork.index_sources.contains_key(&index) {
            if artwork.index_sources.len() >= SOURCE_LIMIT {
                artwork.index_sources.clear();
            }
            let album_file = (track.online_album_id.is_some())
                .then(|| track.path.parent().map(|dir| CoverSource::AlbumFile(Arc::new(dir.join("cover.png")))))
                .flatten();
            let embedded = CoverSource::Embedded(Arc::new(track.path.clone()));
            artwork.index_sources.insert(index, (album_file, embedded));
        }
        let (album_file, embedded) = artwork.index_sources.get(&index).unwrap().clone();
        if let Some(ref album_source) = album_file {
            let status = artwork.get(album_source, priority);
            if !matches!(status, CoverStatus::Missing) {
                return status;
            }
        }
        artwork.get(&embedded, priority)
    }

    pub(crate) fn cover_of(&self, index: usize) -> Option<Arc<RenderImage>> {
        match self.local_cover_status(index, false) {
            CoverStatus::Ready(artwork) => Some(artwork.image),
            _ => None,
        }
    }

    pub(crate) fn album_cover_of(&self, indices: &[usize]) -> Option<Arc<RenderImage>> {
        for &index in indices {
            match self.local_cover_status(index, false) {
                CoverStatus::Ready(artwork) => return Some(artwork.image),
                CoverStatus::Pending => return None,
                CoverStatus::Missing => {}
            }
        }
        None
    }

    pub(crate) fn begin_artwork_frame(&mut self, window: &mut Window) {
        let cache = self.local_artwork.get_mut();
        cache.generation += 1;
        cache.evict(window);
        if let Some(index) = self.selected {
            self.song_palette = match self.local_cover_status(index, true) {
                CoverStatus::Ready(artwork) => artwork.palette,
                _ => NEUTRAL_ART_LIGHT,
            };
        }
    }

    pub(crate) fn load_visible_artwork(&mut self, cx: &mut Context<Self>) {
        let cache = self.local_artwork.get_mut();
        let epoch = cache.library_epoch;
        for source in cache.take_jobs() {
            let task_source = source.clone();
            let load = cx.background_executor().spawn(async move { task_source.load() });
            cx.spawn(async move |weak, cx| {
                let artwork = load.await;
                let _ = weak.update(cx, |state, cx| {
                    state.local_artwork.get_mut().finish(epoch, &source, artwork);
                    cx.notify();
                });
            }).detach();
        }
    }

    pub(crate) fn invalidate_local_artwork(&mut self, window: &mut Window) {
        let cache = self.local_artwork.get_mut();
        for (_, matches) in cache.shared.drain() {
            for entry in matches {
                let _ = window.drop_image(entry.artwork.image);
            }
        }
        *cache = LocalArtwork {
            loading: cache.loading,
            library_epoch: cache.library_epoch.wrapping_add(1),
            ..LocalArtwork::default()
        };
    }
}

//! Small shared album thumbnails. The window does no I/O. Demand is read
//! from the current view on each repaint, so searches cannot fill a queue
//! with work for old results. Large playback art keeps its own channel.
use super::*;
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::time::{Duration, Instant};

const CAPACITY: usize = 128;
const IN_FLIGHT: usize = 3;
const RETRY: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct Thumbnails {
    pending: RefCell<HashSet<String>>,
    ready: HashMap<String, Option<Arc<RenderImage>>>,
    order: VecDeque<(String, Instant)>,
}

impl Thumbnails {
    fn begin(&self, url: &str, send: impl FnOnce() -> bool) -> bool {
        if self.ready.contains_key(url) {
            let retry = self.ready[url].is_none()
                && self
                    .order
                    .iter()
                    .any(|(u, at)| u == url && at.elapsed() >= RETRY);
            if !retry {
                return false;
            }
        }
        let mut pending = self.pending.borrow_mut();
        if pending.len() >= IN_FLIGHT || pending.contains(url) || !send() {
            return false;
        }
        pending.insert(url.to_owned());
        true
    }
    fn accept(&mut self, url: String, art: Option<Arc<RenderImage>>) -> Option<Arc<RenderImage>> {
        if !self.pending.get_mut().remove(&url) {
            return None;
        }
        self.order.retain(|(key, _)| key != &url);
        self.order.push_back((url.clone(), Instant::now()));
        self.ready.insert(url, art);
        if self.order.len() <= CAPACITY {
            return None;
        }
        let old = self.order.pop_front()?.0;
        self.ready.remove(&old).flatten()
    }
}
impl AppState {
    pub(crate) fn song_thumbnail(
        &self,
        song: &netease::OnlineSong,
        request: bool,
    ) -> Option<Arc<RenderImage>> {
        let url = song.cover_url.as_deref()?.trim();
        if let Some(Some(art)) = self.thumbnails.ready.get(url) {
            return Some(art.clone());
        }
        if request
            && url.len() < 4096
            && (url.starts_with("https://") || url.starts_with("http://"))
            && self.sources.selection.added.contains(&song.provider)
            && let Some(worker) = self.netease.as_ref()
        {
            self.thumbnails.begin(url, || {
                worker
                    .tx
                    .send(netease::Req::Thumbnail(url.to_owned()))
                    .is_ok()
            });
        }
        None
    }
    pub(super) fn on_thumbnail(
        &mut self,
        url: String,
        image: Option<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = self.thumbnails.accept(url, image) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visible_thumbnails_deduplicate_bound_fanout_and_remember_failures() {
        let mut cache = Thumbnails::default();
        assert!(!cache.begin("no worker", || false));
        for n in 0..IN_FLIGHT {
            let url = n.to_string();
            assert!(cache.begin(&url, || true));
            assert!(!cache.begin(&url, || panic!("duplicate")));
        }
        assert!(!cache.begin("other", || panic!("would block playback")));
        for n in 0..IN_FLIGHT {
            let url = n.to_string();
            cache.accept(url.clone(), None);
            assert!(!cache.begin(&url, || panic!("failed download storm")));
        }
        for n in 0..CAPACITY + 5 {
            let url = format!("test-{n}");
            assert!(cache.begin(&url, || true));
            cache.accept(url, None);
        }
        assert_eq!(cache.ready.len(), CAPACITY);
        assert!(cache.begin("0", || true));
    }
}

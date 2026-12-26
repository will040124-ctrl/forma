//! Single-producer / single-consumer sample ring between the decode thread and
//! the output thread. The producer blocks when full (never drops samples); the
//! consumer never blocks: a contended lock yields silence for that period and
//! is counted as an underrun by the engine.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

struct Inner {
    buf: VecDeque<f32>,
    // Prefix already read by the sink, still waiting in the resampler,
    // the current write or device padding. Kept in the original allocation.
    submitted: usize,
    closed: bool,
}

pub struct SharedRing {
    inner: Mutex<Inner>,
    space: Condvar,
    cap: usize,
    /// Lock-free mirror of `inner.buf.len()` so UI snapshots and decode watermarks
    /// never contend with the realtime audio output thread.
    len: AtomicUsize,
    tracked: bool,
    played: AtomicUsize,
    // A temporarily empty ring is not an end of stream. The final block
    // is sealed only when no more samples of this stream will follow.
    final_frame: AtomicU64,
}

impl SharedRing {
    pub fn new(cap: usize) -> Arc<Self> {
        Self::with_tracking(cap, false)
    }

    pub(crate) fn tracked(cap: usize) -> Arc<Self> {
        Self::with_tracking(cap, true)
    }

    fn with_tracking(cap: usize, tracked: bool) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                buf: VecDeque::with_capacity(cap),
                submitted: 0,
                closed: false,
            }),
            space: Condvar::new(),
            cap,
            tracked,
            played: AtomicUsize::new(0),
            len: AtomicUsize::new(0),
            final_frame: AtomicU64::new(u64::MAX),
        })
    }

    /// The output clock advances in source frames. Reclaim on the next
    /// existing lock hold, so reporting playback never blocks a device tick.
    pub(crate) fn confirm_played(&self, samples: usize) {
        if samples > 0 {
            self.played.fetch_add(samples, Ordering::Release);
        }
    }

    fn reclaim(&self, inner: &mut Inner) {
        if self.tracked {
            let count = self.played.swap(0, Ordering::AcqRel).min(inner.submitted);
            if count > 0 {
                inner.buf.drain(..count);
                inner.submitted -= count;
            }
        }
    }

    /// Only after closing the old output. The next device reads from the
    /// last confirmed source frame even if the old write consumed the ring.
    pub(crate) fn recover_unplayed(&self) {
        let mut inner = self.inner.lock().unwrap();
        self.reclaim(&mut inner);
        inner.submitted = 0;
        self.len.store(inner.buf.len(), Ordering::Release);
    }

    /// Decode-thread side: waits for space, never drops samples.
    pub fn push_blocking(&self, samples: &[f32]) {
        let mut g = self.inner.lock().unwrap();
        let mut i = 0;
        while i < samples.len() {
            while g.buf.len() >= self.cap && !g.closed {
                g = self.space.wait(g).unwrap();
            }
            if g.closed {
                return;
            }
            let n = (self.cap - g.buf.len()).min(samples.len() - i);
            g.buf.extend(&samples[i..i + n]);
            self.len.store(g.buf.len(), Ordering::Release);
            i += n;
        }
    }

    /// Queues whole frames that fit now in small lock holds so the output thread
    /// never observes long mutex contention.
    pub(crate) fn push_available(&self, samples: &[f32], channels: usize) -> usize {
        let ch = channels.max(1);
        let max_batch = (2048 / ch).max(1) * ch;
        let mut inner = self.inner.lock().unwrap();
        if inner.closed {
            return 0;
        }
        self.reclaim(&mut inner);
        let limit = (self.cap.saturating_sub(inner.buf.len()))
            .min(samples.len())
            .min(max_batch);
        let count = limit - limit % ch;
        if count > 0 {
            inner.buf.extend(&samples[..count]);
            self.len.store(inner.buf.len() - inner.submitted, Ordering::Release);
        }
        count
    }

    /// Output-thread side: bounded non-blocking acquisition that rides out brief
    /// microsecond producer copies instead of dropping a whole DMA period.
    pub fn pop_try(&self, out: &mut [f32]) -> usize {
        let mut guard = None;
        for attempt in 0..68 {
            if let Ok(g) = self.inner.try_lock() {
                guard = Some(g);
                break;
            }
            if attempt < 64 {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
        }
        let Some(mut g) = guard else {
            out.fill(0.0);
            return 0;
        };
        self.reclaim(&mut g);
        let n = (g.buf.len() - g.submitted).min(out.len());
        if n > 0 {
            let (s1, s2) = g.buf.as_slices();
            let s2 = &s2[g.submitted.saturating_sub(s1.len())..];
            let s1 = &s1[g.submitted.min(s1.len())..];
            let n1 = s1.len().min(n);
            out[..n1].copy_from_slice(&s1[..n1]);
            if n > n1 {
                out[n1..n].copy_from_slice(&s2[..n - n1]);
            }
            if self.tracked {
                g.submitted += n;
            } else {
                g.buf.drain(..n);
            }
        }
        if n < out.len() {
            out[n..].fill(0.0);
        }
        self.len.store(g.buf.len() - g.submitted, Ordering::Release);
        drop(g);
        self.space.notify_one();
        n
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        self.set_final_frame(None);
        g.buf.clear();
        g.submitted = 0;
        self.played.store(0, Ordering::Release);
        self.len.store(0, Ordering::Release);
        drop(g);
        self.space.notify_one();
    }

    /// The producer owns the tail. Withdraw a prefetched successor only
    /// while none of its samples have been taken by the sink.
    pub(crate) fn withdraw_tail(&self, samples: usize) -> bool {
        let mut g = self.inner.lock().unwrap();
        let Some(keep) = g.buf.len().checked_sub(samples).filter(|n| *n >= g.submitted) else {
            return false;
        };
        g.buf.truncate(keep);
        self.len.store(keep - g.submitted, Ordering::Release);
        true
    }

    pub fn len(&self) -> usize {
        self.len.load(Ordering::Acquire)
    }

    pub(crate) fn set_final_frame(&self, end: Option<u64>) {
        self.final_frame
            .store(end.unwrap_or(u64::MAX), Ordering::Release);
    }

    pub(crate) fn final_frame(&self) -> Option<u64> {
        match self.final_frame.load(Ordering::Acquire) {
            u64::MAX => None,
            end => Some(end),
        }
    }

    pub fn close(&self) {
        self.inner.lock().unwrap().closed = true;
        self.space.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_flight_frames_survive_wrap_and_are_discarded_on_new_track() {
        let ring = SharedRing::tracked(8);
        assert_eq!(ring.push_available(&[0., 1., 2., 3., 4., 5.], 2), 6);
        let mut frame = [0.; 6];
        assert_eq!(ring.pop_try(&mut frame), 6);
        assert_eq!(ring.len(), 0);
        assert!(!ring.withdraw_tail(2));
        ring.confirm_played(4);
        assert_eq!(ring.push_available(&[6., 7., 8., 9., 10., 11.], 2), 6);
        assert_eq!(ring.pop_try(&mut frame), 6);
        assert_eq!(frame, [6., 7., 8., 9., 10., 11.]);
        ring.confirm_played(2);
        ring.recover_unplayed();
        assert_eq!(ring.pop_try(&mut frame), 6);
        assert_eq!(frame, [6., 7., 8., 9., 10., 11.]);
        ring.clear();
        ring.confirm_played(4);
        assert_eq!(ring.push_available(&[21., 22.], 2), 2);
        assert_eq!(ring.pop_try(&mut frame), 2);
        ring.recover_unplayed();
        assert_eq!(ring.pop_try(&mut frame), 2);
        assert_eq!(&frame[..2], &[21., 22.]);
    }

    #[test]
    fn push_pop_roundtrip() {
        let r = SharedRing::new(8);
        r.push_blocking(&[1.0, 2.0, 3.0, 4.0]);
        let mut out = [0.0f32; 4];
        assert_eq!(r.pop_try(&mut out), 4);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(r.pop_try(&mut out), 0);
    }

    #[test]
    fn clear_empties() {
        let r = SharedRing::new(8);
        r.push_blocking(&[0.5; 6]);
        r.clear();
        assert_eq!(r.len(), 0);
    }

    #[test]
    fn push_blocks_until_consumed() {
        let r = SharedRing::new(4);
        r.push_blocking(&[0.0; 4]);
        let r2 = r.clone();
        let h = std::thread::spawn(move || {
            r2.push_blocking(&[1.0; 4]);
        });
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(!h.is_finished(), "push must wait for space");
        let mut out = [0.0f32; 4];
        assert_eq!(r.pop_try(&mut out), 4);
        h.join().unwrap();
        assert_eq!(r.len(), 4);
    }
}

//! Single-producer / single-consumer sample ring between the decode thread and
//! the output thread. The producer blocks when full (never drops samples); the
//! consumer never blocks: a contended lock yields silence for that period and
//! is counted as an underrun by the engine.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

struct Inner {
    buf: VecDeque<f32>,
    closed: bool,
}

pub struct SharedRing {
    inner: Mutex<Inner>,
    space: Condvar,
    cap: usize,
    /// Lock-free mirror of `inner.buf.len()` so UI snapshots and decode watermarks
    /// never contend with the realtime audio output thread.
    len: AtomicUsize,
}

impl SharedRing {
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                buf: VecDeque::with_capacity(cap),
                closed: false,
            }),
            space: Condvar::new(),
            cap,
            len: AtomicUsize::new(0),
        })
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
        let limit = (self.cap.saturating_sub(inner.buf.len()))
            .min(samples.len())
            .min(max_batch);
        let count = limit - limit % ch;
        if count > 0 {
            inner.buf.extend(&samples[..count]);
            self.len.store(inner.buf.len(), Ordering::Release);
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
        let n = g.buf.len().min(out.len());
        if n > 0 {
            let (s1, s2) = g.buf.as_slices();
            let n1 = s1.len().min(n);
            out[..n1].copy_from_slice(&s1[..n1]);
            if n > n1 {
                out[n1..n].copy_from_slice(&s2[..n - n1]);
            }
            let _ = g.buf.drain(..n);
        }
        if n < out.len() {
            out[n..].fill(0.0);
        }
        self.len.store(g.buf.len(), Ordering::Release);
        drop(g);
        self.space.notify_one();
        n
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap();
        g.buf.clear();
        self.len.store(0, Ordering::Release);
        drop(g);
        self.space.notify_one();
    }

    pub fn len(&self) -> usize {
        self.len.load(Ordering::Acquire)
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

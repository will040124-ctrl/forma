//! Single-producer / single-consumer sample ring between the decode thread and
//! the output thread. The producer blocks when full (never drops samples); the
//! consumer never blocks: a contended lock yields silence for that period and
//! is counted as an underrun by the engine.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

struct Inner {
    buf: VecDeque<f32>,
    closed: bool,
}

pub struct SharedRing {
    inner: Mutex<Inner>,
    space: Condvar,
    cap: usize,
}

impl SharedRing {
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner { buf: VecDeque::new(), closed: false }),
            space: Condvar::new(),
            cap,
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
            i += n;
        }
    }

    /// Output-thread side: non-blocking; missing samples become silence.
    pub fn pop_try(&self, out: &mut [f32]) -> usize {
        let Ok(mut g) = self.inner.try_lock() else { return 0 };
        let n = g.buf.len().min(out.len());
        for (dst, src) in out.iter_mut().zip(g.buf.drain(..n)) {
            *dst = src;
        }
        for dst in out.iter_mut().skip(n) {
            *dst = 0.0;
        }
        self.space.notify_one();
        n
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().buf.clear();
        self.space.notify_one();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().buf.len()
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
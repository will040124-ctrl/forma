//! Output abstraction: the engine only pushes samples into the ring and asks a
//! sink to pump them to a device. `NullSink` simulates the device clock so the
//! whole engine is testable without audio hardware.

use crate::{AudioSpec, SharedRing};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputMode {
    Exclusive,
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputPreferences {
    pub device_id: Option<String>,
    pub mode: OutputMode,
}

impl Default for OutputPreferences {
    fn default() -> Self {
        Self { device_id: None, mode: OutputMode::Shared }
    }
}

#[derive(Clone, Debug)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct OutputRoute {
    pub endpoint: Option<Arc<str>>,
    pub mix_format: Option<(u32, u16)>,
    pub exclusive_error: Option<Arc<str>>,
}

/// What the sink actually opened, as opposed to what the track contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputInfo {
    pub out_rate: u32,
    pub out_bits: u16,
    pub resampled: bool,
}

pub trait Sink: 'static {
    fn configure(&mut self, _preferences: &OutputPreferences) {}
    fn route(&self) -> OutputRoute { OutputRoute::default() }
    fn take_error(&mut self) -> Option<String> { None }
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String>;
    /// Pull up to `frames` frames from the ring, apply `gain`, and hand them to
    /// the device. Returns frames actually written.
    fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize;
    fn mode(&self) -> OutputMode;
    fn info(&self) -> OutputInfo;
    fn close(&mut self);
}

pub struct NullSink {
    pub written: Arc<AtomicU64>,
    rate: u32,
}

impl NullSink {
    pub fn new() -> Self {
        Self { written: Arc::new(AtomicU64::new(0)), rate: 44100 }
    }
}

impl Sink for NullSink {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        self.rate = spec.sample_rate;
        Ok(())
    }
    fn pump(&mut self, ring: &SharedRing, frames: usize, _gain: f32) -> usize {
        let mut buf = vec![0.0f32; frames * 2];
        let n = ring.pop_try(&mut buf);
        self.written.fetch_add((n / 2) as u64, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_secs_f64(
            frames as f64 / self.rate as f64,
        ));
        n / 2
    }
    fn mode(&self) -> OutputMode {
        OutputMode::Shared
    }
    fn info(&self) -> OutputInfo {
        OutputInfo { out_rate: self.rate, out_bits: 32, resampled: false }
    }
    fn close(&mut self) {}
}
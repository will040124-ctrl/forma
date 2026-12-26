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
    /// Refuse shared fallback, rate conversion and precision loss.
    /// Strictness never changes gain, DSP or volume.
    pub strict_exclusive: bool,
    /// Prefer the app's sinc converter when the shared device mix is compatible.
    pub app_resample: bool,
}

impl OutputPreferences {
    pub fn requires_exclusive(&self) -> bool {
        self.mode == OutputMode::Exclusive && self.strict_exclusive
    }
}

impl Default for OutputPreferences {
    fn default() -> Self {
        Self {
            device_id: None,
            mode: OutputMode::Shared,
            strict_exclusive: false,
            app_resample: false,
        }
    }
}

/// A DoP carrier must never pass through the shared mixer or a lossy conversion.
pub const DOP_OUTPUT_ERROR: &str = "DoP requires exclusive bit-perfect 24-bit output at the carrier rate";
pub const STRICT_OUTPUT_ERROR: &str = "Strict exclusive output requires the source rate and precision";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
}

/// Active playback endpoints and the default for the same role used by the sink.
/// Names may collide. A missing default does not invalidate the other devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputDeviceList {
    pub devices: Vec<OutputDevice>,
    pub default_id: Option<String>,
}

impl OutputDeviceList {
    pub fn target(&self, selected: Option<&str>) -> Option<&OutputDevice> {
        let id = selected.or(self.default_id.as_deref())?;
        self.devices.iter().find(|device| device.id == id)
    }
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
    /// Whether a default-device notification calls for reopening this output.
    fn take_route_change(&mut self) -> bool { false }
    /// Whether a write failure on an already open output can be retried.
    fn can_reconnect(&self) -> bool { false }
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String>;
    /// Suspend or resume the device clock, retaining its queued samples.
    fn set_paused(&mut self, _paused: bool) -> Result<(), String> { Ok(()) }
    /// Discard audio already buffered in the sink after a timeline jump.
    fn flush(&mut self) -> Result<(), String> { Ok(()) }
    /// When true (e.g. DSD over PCM), skip software gain and de-click fades so
    /// carrier marker bytes remain bit-identical.
    fn set_raw_passthrough(&mut self, _raw: bool) {}
    /// Pull source samples, apply `gain` and return the number of audio frames
    /// submitted in the output clock. `frames` is a nominal device period,
    /// not a cap for endpoints with their own period or queue depth.
    fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize;
    /// Device frames submitted but still waiting to be played. None means
    /// the endpoint does not expose its live padding.
    fn queued_frames(&self) -> Option<u32> { None }
    /// Whether samples already submitted to the device have finished playing.
    fn is_drained(&self) -> bool { true }
    fn mode(&self) -> OutputMode;
    fn info(&self) -> OutputInfo;
    fn close(&mut self);
}

pub struct NullSink {
    pub written: Arc<AtomicU64>,
    rate: u32,
    channels: usize,
}

impl NullSink {
    pub fn new() -> Self {
        Self { written: Arc::new(AtomicU64::new(0)), rate: 44100, channels: 2 }
    }
}

impl Sink for NullSink {
    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        self.rate = spec.sample_rate;
        self.channels = usize::from(spec.channels.max(1));
        Ok(())
    }
    fn pump(&mut self, ring: &SharedRing, frames: usize, _gain: f32) -> usize {
        let mut buf = vec![0.0f32; frames * self.channels];
        let n = ring.pop_try(&mut buf);
        self.written.fetch_add((n / self.channels) as u64, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_secs_f64(
            frames as f64 / self.rate as f64,
        ));
        n / self.channels
    }
    fn mode(&self) -> OutputMode {
        OutputMode::Shared
    }
    fn info(&self) -> OutputInfo {
        OutputInfo { out_rate: self.rate, out_bits: 32, resampled: false }
    }
    fn close(&mut self) {}
}

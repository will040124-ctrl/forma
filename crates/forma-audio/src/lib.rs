//! Forma HiFi audio engine: decode thread -> sample ring -> output thread.
//! Headless-testable: the sink is a trait, so tests run without audio hardware.

pub mod bands;
pub mod decode;
pub mod engine;
pub mod ring;
pub mod sink;

#[cfg(windows)]
pub mod wasapi_sink;

pub use decode::{probe, AudioSpec, DecodeError, Decoder, Probe};
pub use engine::{Command, Engine, Snapshot};
pub use ring::SharedRing;
pub use sink::{NullSink, OutputDevice, OutputMode, OutputPreferences, OutputRoute, Sink};
/// Enumerate active playback endpoints from a background thread.
pub fn output_devices() -> Result<Vec<OutputDevice>, String> {
    #[cfg(windows)]
    { wasapi_sink::output_devices() }
    #[cfg(not(windows))]
    { Ok(Vec::new()) }
}

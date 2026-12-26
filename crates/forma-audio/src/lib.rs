//! Forma HiFi audio engine: decode thread -> sample ring -> output thread.
//! Headless-testable: the sink is a trait, so tests run without audio hardware.

pub mod bands;
pub mod decode;
pub mod dsd;
pub mod dsp;
pub mod engine;
mod mp4_edit;
pub mod ring;
pub mod sink;

#[cfg(windows)]
pub mod wasapi_sink;

pub use bands::StereoMeter;
pub use decode::{probe, AudioSpec, DecodeError, Decoder, MediaSource, Probe, StreamInput, StreamReadState, StreamSourceFactory};
pub use dsp::{CrossfeedMode, DsdMode, DspConfig, EqBand, FilterKind, LoudnessStats, ReplayGainMode, TrackReplayGain};
pub use engine::{Command, Engine, Snapshot};
pub use ring::SharedRing;
pub use sink::{NullSink, OutputDevice, OutputDeviceList, OutputMode, OutputPreferences, OutputRoute, Sink};
/// Enumerate active playback endpoints from a background thread.
pub fn output_devices() -> Result<Vec<OutputDevice>, String> {
    output_device_list().map(|list| list.devices)
}

/// Read the playback endpoints and system default without opening an audio stream.
pub fn output_device_list() -> Result<OutputDeviceList, String> {
    #[cfg(windows)]
    { wasapi_sink::output_device_list() }
    #[cfg(not(windows))]
    { Ok(OutputDeviceList::default()) }
}

//! Two-thread engine: a decode thread owns the ring producer, an output thread
//! owns the consumer and is the only writer of the played-frame counter, so
//! position is derived from consumed samples rather than a wall clock.

use crate::decode::{Decoder, StreamInput};
use crate::dsp::{DsdMode, DspConfig, DspProcessor, TrackReplayGain};
use crate::sink::{OutputMode, OutputPreferences, OutputRoute, Sink};
use crate::{AudioSpec, SharedRing};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Command {
    Play(PathBuf),
    PlayRange { path: PathBuf, start: f64, end: Option<f64> },
    /// Repeat [a, b) within a local track. Times are relative to its CUE start.
    /// Zero passes repeats indefinitely. The last pass continues into the song.
    PlaySection { path: PathBuf, start: f64, end: Option<f64>, a: f64, b: f64, passes: u32 },
    LoadPaused { path: PathBuf, position: f64 },
    /// Restore a CUE subtrack without briefly starting the output. Position is track-relative.
    LoadRangePaused { path: PathBuf, start: f64, end: Option<f64>, position: f64 },
    PlayStream { input: StreamInput, request: u64, duration_hint: f64 },
    QueueNext(PathBuf),
    QueueNextTracked { path: PathBuf, origin: u64 },
    ClearNext,
    Pause,
    Resume,
    Seek(f64),
    Stop,
    Volume(f32),
    SetDsp(DspConfig),
    SetTrackReplayGain(TrackReplayGain),
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub section_pass: Option<u64>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub spec: AudioSpec,
    pub mode: OutputMode,
    pub output_rate: u32,
    pub output_bits: u16,
    pub output_open: bool,
    pub output_reconnecting: bool,
    pub output_error: Option<Arc<str>>,
    pub route: OutputRoute,
    pub resampled: bool,
    pub bit_perfect: bool,
    pub exact_pcm: bool,
    pub buffered: f32,
    pub underruns: u64,
    pub volume: f32,
    pub track: PathBuf,
    /// Caller-supplied origin of the queued transition that loaded this track.
    pub gapless_origin: Option<u64>,
    pub ended: bool,
    pub stream_ready: Option<u64>,
    pub stream_waiting: bool,
    pub completed_seek: u64,
    pub first_output_at: Option<Instant>,
    pub dsp_active: bool,
    pub dsp_summary: String,
    pub dsd_dop: bool,
}

// Decoder read-ahead must not move the displayed playhead. Reconstruct it
// from the number of source frames actually consumed by the output thread.
#[derive(Clone, Copy)]
struct Section {
    start: u64,
    end: u64,
    passes: u32,
}

impl Section {
    fn position(self, frames: u64) -> (u64, Option<u64>) {
        let len = self.end - self.start;
        let lap = frames.saturating_sub(self.start) / len;
        if self.passes > 0 && lap >= u64::from(self.passes) {
            (frames - len * u64::from(self.passes - 1), None)
        } else {
            (frames - len * lap, Some(lap + 1))
        }
    }
}

struct State {
    section: Option<Section>,
    spec: AudioSpec,
    exact_pcm: bool,
    duration: f64,
    mode: OutputMode,
    output_rate: u32,
    output_bits: u16,
    output_open: bool,
    output_reconnecting: bool,
    output_error: Option<Arc<str>>,
    route: OutputRoute,
    resampled: bool,
    volume: f32,
    track: PathBuf,
    gapless_origin: Option<u64>,
    ended: bool,
    stream_ready: Option<u64>,
    stream_wait: Option<Arc<AtomicBool>>,
    first_output_at: Option<Instant>,
    dsp_active: bool,
    dsp_summary: String,
    dsd_dop: bool,
}

struct Shared {
    ring: Arc<SharedRing>,
    shutdown: AtomicBool,
    playing: AtomicBool,
    frames: AtomicU64,
    /// Position requested by a seek/load; only the output thread copies this
    /// into `frames`, so the two writers can never race.
    position_reset: Mutex<PositionReset>,
    generation: AtomicU64,
    output_generation: AtomicU64,
    completed_seek: AtomicU64,
    measure_output: AtomicBool,
    underruns: AtomicU64,
    state: Mutex<State>,
    tap: Mutex<Vec<f32>>,
    stereo_tap: Mutex<Vec<[f32; 2]>>,
    meter: Mutex<crate::bands::StereoMeter>,
    dsp: Mutex<(DspConfig, TrackReplayGain)>,
    dsp_dirty: AtomicBool,
    output_prefs: Mutex<OutputPreferences>,
    want_spec: Mutex<Option<AudioSpec>>,
    want_spec_gen: AtomicU64,
    output_config: Mutex<Option<OutputPreferences>>,
    output_config_dirty: AtomicBool,
    volume_bits: AtomicU32,
    dsd_dop_flag: AtomicBool,
    format_boundary_drained: AtomicBool,
    meters_active: AtomicBool,
    decode_done: AtomicBool,
    format_boundary: Mutex<Option<FormatBoundary>>,
    stream_failure: Mutex<Option<u64>>,
}

pub struct Engine {
    tx: mpsc::Sender<QueuedCommand>,
    output: std::thread::Thread,
    stream_cancel: Mutex<Option<Arc<AtomicBool>>>,
    seek_serial: AtomicU64,
    shared: Arc<Shared>,
}

#[derive(Clone, Copy, Default)]
struct PositionReset {
    frame: u64,
    seek: u64,
    flush_serial: u64,
}

struct QueuedCommand {
    command: Command,
    cancel: Option<Arc<AtomicBool>>,
    seek: u64,
}

struct FormatBoundary {
    generation: u64,
    drained: bool,
}

fn same_output_format(left: &AudioSpec, right: &AudioSpec) -> bool {
    left.sample_rate == right.sample_rate && left.channels == right.channels && left.bit_depth == right.bit_depth
}

fn begin_queued_track(shared: &Shared, path: PathBuf, decoder: &Decoder, origin: Option<u64>) {
    let spec = decoder.spec().clone();
    let mut state = shared.state.lock().unwrap();
    if !same_output_format(&state.spec, &spec) {
        state.output_open = false;
    }
    state.spec = spec.clone();
    state.exact_pcm = decoder.exact_pcm();
    state.duration = decoder.duration();
    state.track = path;
    state.gapless_origin = origin;
    state.section = None;
    state.ended = false;
    state.stream_ready = None;
    state.stream_wait = None;
    state.first_output_at = None;
    *shared.want_spec.lock().unwrap() = Some(spec);
    shared.want_spec_gen.fetch_add(1, Ordering::Release);
    reset_position(shared, 0, 0, false);
    shared.decode_done.store(false, Ordering::Relaxed);
}

fn reset_position(shared: &Shared, frame: u64, seek: u64, flush: bool) -> u64 {
    let mut reset = shared.position_reset.lock().unwrap();
    let flush_serial = reset.flush_serial.wrapping_add(u64::from(flush));
    *reset = PositionReset { frame, seek, flush_serial };
    shared.generation.fetch_add(1, Ordering::Release) + 1
}

fn report_stream_failure(shared: &Shared, stream: Option<&(u64, Arc<AtomicBool>)>) {
    if let Some((request, _)) = stream.filter(|(_, cancel)| !cancel.load(Ordering::Acquire)) {
        *shared.stream_failure.lock().unwrap() = Some(*request);
    }
}

const RING_CAP: usize = 192_000 * 2; // Up to 1.0 s @ 192 kHz stereo, 4.0 s @ 48 kHz stereo

/// Keep ~0.45 s of decoded audio buffered regardless of sample rate: large enough
/// to absorb decode/scheduler spikes at 192 kHz while keeping live EQ/DSP response
/// snappy and avoiding premature EOF on short tracks.
fn decode_watermark_samples(spec: &AudioSpec) -> usize {
    let sr = spec.sample_rate.max(8_000) as usize;
    let ch = spec.channels.max(1) as usize;
    (sr * ch * 9 / 20).clamp(16_384, RING_CAP * 3 / 4)
}
const RECONNECT_WINDOW: Duration = Duration::from_secs(10);
const RECONNECT_INTERVAL: Duration = Duration::from_millis(500);

impl Engine {
    /// The sink is constructed *on the output thread* (COM apartment affinity):
    /// pass a factory, e.g. `|| Box::new(WasapiSink::new())`.
    pub fn spawn(factory: impl FnOnce() -> Box<dyn Sink> + Send + 'static) -> Engine {
        let (tx, rx) = mpsc::channel::<QueuedCommand>();
        let ring = SharedRing::new(RING_CAP);
        let shared = Arc::new(Shared {
            ring: ring.clone(),
            shutdown: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            position_reset: Mutex::default(),
            generation: AtomicU64::new(0),
            output_generation: AtomicU64::new(0),
            completed_seek: AtomicU64::new(0),
            measure_output: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            state: Mutex::new(State {
                spec: AudioSpec { sample_rate: 44100, channels: 2, bit_depth: 16, codec: String::new() },
                exact_pcm: false,
                duration: 0.0,
                mode: OutputMode::Shared,
                output_rate: 44100,
                output_bits: 32,
                output_open: false,
                output_reconnecting: false,
                output_error: None,
                route: OutputRoute::default(),
                resampled: false,
                volume: 1.0,
                track: PathBuf::new(),
                gapless_origin: None,
                section: None,
                ended: false,
                stream_ready: None,
                stream_wait: None,
                first_output_at: None,
                dsp_active: false,
                dsp_summary: "未启用 DSP".into(),
                dsd_dop: false,
            }),
            tap: Mutex::new(Vec::new()),
            stereo_tap: Mutex::new(Vec::new()),
            meter: Mutex::new(crate::bands::StereoMeter::default()),
            dsp: Mutex::new((DspConfig::default(), TrackReplayGain::default())),
            dsp_dirty: AtomicBool::new(false),
            output_prefs: Mutex::new(OutputPreferences::default()),
            want_spec: Mutex::new(None),
            want_spec_gen: AtomicU64::new(0),
            output_config: Mutex::new(None),
            output_config_dirty: AtomicBool::new(false),
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            dsd_dop_flag: AtomicBool::new(false),
            format_boundary_drained: AtomicBool::new(false),
            meters_active: AtomicBool::new(false),
            decode_done: AtomicBool::new(false),
            format_boundary: Mutex::new(None),
            stream_failure: Mutex::new(None),
        });

        // Output thread: sole consumer, sole writer of the frame counter,
        // sole owner of the device sink.
        let output = {
            let shared = shared.clone();
            let ring = ring.clone();
            std::thread::spawn(move || {
                #[cfg(windows)]
                let _pro_audio = crate::wasapi_sink::enter_pro_audio();
                let mut sink = factory();
                let mut opened: Option<AudioSpec> = None;
                let mut opened_resampled = false;
                let mut opened_out_rate: u32 = 44_100;
                let mut seen_spec_gen: u64 = 0;
                let mut acc: u64 = 0;
                let mut seen: u64 = 0;
                let mut seen_flush = 0;
                // Source-timeline remainder when the sink resamples.
                let mut frac: f64 = 0.0;
                let mut reconnect_until: Option<Instant> = None;
                let mut next_reconnect = Instant::now();
                let mut capture_output = false;
                let mut prefill_after_flush = false;
                while !shared.shutdown.load(Ordering::Acquire) {
                    // Apply pending load/seek targets even while paused, so the
                    // progress bar follows a paused seek.
                    let g = shared.generation.load(Ordering::Acquire);
                    if g != seen {
                        let (generation, reset) = {
                            let reset = shared.position_reset.lock().unwrap();
                            (shared.generation.load(Ordering::Relaxed), *reset)
                        };
                        seen = generation;
                        if seen_flush != reset.flush_serial {
                            seen_flush = reset.flush_serial;
                            if opened.is_some() {
                                if sink.flush().is_err() {
                                    sink.close();
                                    opened = None;
                                    shared.state.lock().unwrap().output_open = false;
                                } else {
                                    prefill_after_flush = true;
                                }
                            }
                        }
                        acc = reset.frame;
                        shared.frames.store(acc, Ordering::Relaxed);
                        shared.output_generation.store(seen, Ordering::Release);
                        shared.completed_seek.fetch_max(reset.seek, Ordering::Release);
                        capture_output = shared.measure_output.load(Ordering::Relaxed);
                        frac = 0.0;
                    }
                    if shared.output_config_dirty.swap(false, Ordering::AcqRel)
                        && let Some(preferences) = shared.output_config.lock().unwrap().take()
                    {
                        sink.close();
                        sink.configure(&preferences);
                        opened = None;
                        seen_spec_gen = 0;
                        reconnect_until = None;
                        frac = 0.0;
                        let mut state = shared.state.lock().unwrap();
                        state.output_open = false;
                        state.output_reconnecting = false;
                        state.output_error = None;
                        state.route = OutputRoute::default();
                    }
                    if !shared.playing.load(Ordering::Relaxed) {
                        if opened.is_some() && let Err(error) = sink.set_paused(true) {
                            sink.close();
                            opened = None;
                            seen_spec_gen = 0;
                            let mut state = shared.state.lock().unwrap();
                            state.output_open = false;
                            state.output_error = Some(error.into());
                        }
                        if reconnect_until.take().is_some() {
                            shared.state.lock().unwrap().output_reconnecting = false;
                        }
                        // The command that changes playback state, position, or
                        // device settings wakes us even if it arrives before park.
                        std::thread::park();
                        continue;
                    }
                    if shared.format_boundary_drained.load(Ordering::Acquire) {
                        std::thread::park_timeout(Duration::from_millis(8));
                        continue;
                    }
                    if opened.is_some() && sink.take_route_change() {
                        sink.close();
                        opened = None;
                        seen_spec_gen = 0;
                        frac = 0.0;
                        let now = Instant::now();
                        reconnect_until.get_or_insert(now + RECONNECT_WINDOW);
                        next_reconnect = now;
                        let mut state = shared.state.lock().unwrap();
                        state.output_open = false;
                        state.output_reconnecting = true;
                    }
                    if opened.is_none() && reconnect_until.is_some()
                        && let Some(wait) = next_reconnect.checked_duration_since(Instant::now()) {
                        std::thread::park_timeout(wait);
                        continue;
                    }
                    let spec_gen = shared.want_spec_gen.load(Ordering::Acquire);
                    if opened.is_none() || spec_gen != seen_spec_gen {
                        seen_spec_gen = spec_gen;
                        let want = shared.want_spec.lock().unwrap().clone();
                        let output_matches = match (&want, &opened) {
                            (Some(requested), Some(open)) => same_output_format(requested, open),
                            (None, None) => true,
                            _ => false,
                        };
                        if !output_matches {
                            sink.close();
                            opened = None;
                            if let Some(spec) = want {
                                // Start the stream with some audio already decoded,
                                // so the first device period is not an underrun.
                                let need = (spec.sample_rate as usize / 10).max(256)
                                    * spec.channels.max(1) as usize;
                                let deadline = Instant::now() + Duration::from_millis(150);
                                while ring.len() < need && Instant::now() < deadline {
                                    std::thread::sleep(Duration::from_millis(1));
                                }
                                let result = sink.open(&spec);
                                let mut state = shared.state.lock().unwrap();
                                state.route = sink.route();
                                match result {
                                    Ok(()) => {
                                        let info = sink.info();
                                        state.mode = sink.mode();
                                        state.output_rate = info.out_rate;
                                        state.output_bits = info.out_bits;
                                        state.resampled = info.resampled;
                                        state.output_open = true;
                                        state.output_reconnecting = reconnect_until.is_some();
                                        state.output_error = None;
                                        opened_resampled = info.resampled;
                                        opened_out_rate = info.out_rate.max(8000);
                                        opened = Some(spec);
                                    }
                                    Err(error) => {
                                        state.output_open = false;
                                        state.output_error = Some(error.into());
                                        let now = Instant::now();
                                        if let Some(deadline) = reconnect_until.filter(|deadline| now < *deadline) {
                                            next_reconnect = (now + RECONNECT_INTERVAL).min(deadline);
                                            continue;
                                        }
                                        reconnect_until = None;
                                        state.output_reconnecting = false;
                                        shared.playing.store(false, Ordering::Relaxed);
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                    let Some(open_spec) = opened.as_ref() else {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    let rate = open_spec.sample_rate.max(8000);
                    let channels = open_spec.channels.max(1) as usize;
                    let gain = f32::from_bits(shared.volume_bits.load(Ordering::Relaxed));
                    let resampled = opened_resampled;
                    let out_rate = opened_out_rate;
                    let dsd_dop = shared.dsd_dop_flag.load(Ordering::Relaxed);
                    if prefill_after_flush {
                        prefill_after_flush = false;
                        // Give the decode thread a brief window to populate the ring
                        // after a seek or same-format track switch before restarting
                        // exclusive DMA, eliminating initial underrun clicks.
                        let need = (rate as usize / 25).max(512) * channels;
                        let deadline = Instant::now() + Duration::from_millis(120);
                        while ring.len() < need
                            && Instant::now() < deadline
                            && shared.playing.load(Ordering::Relaxed)
                            && shared.generation.load(Ordering::Acquire) == seen
                            && !shared.decode_done.load(Ordering::Relaxed)
                        {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                    sink.set_raw_passthrough(dsd_dop);
                    let frames = (rate as usize / 100).max(64);
                    let resume_error = sink.set_paused(false).err();
                    let got = if resume_error.is_none() { sink.pump(&ring, frames, gain) } else { 0 };
                    if let Some(error) = resume_error.or_else(|| sink.take_error()) {
                        let can_reconnect = sink.can_reconnect();
                        sink.close();
                        opened = None;
                        frac = 0.0;
                        let mut state = shared.state.lock().unwrap();
                        state.output_open = false;
                        state.output_error = Some(error.into());
                        let now = Instant::now();
                        let deadline = reconnect_until.unwrap_or(now + RECONNECT_WINDOW);
                        if can_reconnect && now < deadline {
                            state.output_reconnecting = true;
                            reconnect_until = Some(deadline);
                            next_reconnect = (now + RECONNECT_INTERVAL).min(deadline);
                        } else {
                            state.output_reconnecting = false;
                            reconnect_until = None;
                            shared.playing.store(false, Ordering::Relaxed);
                        }
                        continue;
                    }
                    if got > 0 && reconnect_until.take().is_some() {
                        shared.state.lock().unwrap().output_reconnecting = false;
                    }
                    if got == 0 {
                        let done = shared.decode_done.load(Ordering::Relaxed);
                        let mut boundary = shared.format_boundary.lock().unwrap();
                        if ring.len() == 0 && (done || boundary.is_some()) {
                            if sink.is_drained() && shared.generation.load(Ordering::Acquire) == seen {
                                if let Some(boundary) = boundary.as_mut().filter(|b| b.generation == seen) {
                                    boundary.drained = true;
                                    shared.format_boundary_drained.store(true, Ordering::Release);
                                } else if done {
                                    drop(boundary);
                                    let mut state = shared.state.lock().unwrap();
                                    if shared.generation.load(Ordering::Acquire) == seen {
                                        shared.playing.store(false, Ordering::Relaxed);
                                        state.ended = true;
                                    }
                                }
                            }
                        } else {
                            shared.underruns.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    // The position counter is in source frames; a resampling
                    // sink reports device frames, so map back with a carry.
                    let advance = if resampled {
                        let exact = got as f64 * rate as f64 / out_rate as f64 + frac;
                        let whole = exact.floor();
                        frac = exact - whole;
                        whole as u64
                    } else {
                        got as u64
                    };
                    // If a seek landed while the sink was writing, discard this
                    // advance; the next loop picks up the new position.
                    if shared.generation.load(Ordering::Acquire) == seen {
                        acc += advance;
                        shared.frames.store(acc, Ordering::Relaxed);
                        if capture_output && got > 0 {
                            let now = Instant::now();
                            let mut state = shared.state.lock().unwrap();
                            if shared.generation.load(Ordering::Acquire) == seen {
                                state.first_output_at.get_or_insert(now);
                                capture_output = false;
                            }
                        }
                    }
                }
                sink.close();
            }).thread().clone()
        };

        // Decode thread: sole producer.
        {
            let shared = shared.clone();
            let output = output.clone();
            std::thread::spawn(move || {
                let mut dec: Option<Decoder> = None;
                let mut next: Option<(PathBuf, Option<u64>)> = None;
                let mut next_format: Option<(PathBuf, Decoder, Option<u64>)> = None;
                let mut wait_for_output = None;
                let mut pending_seek = None;
                let mut stream_request = None;
                let mut stream_ready = false;
                let mut chunk = Vec::new();
                let mut chunk_offset = 0;
                let mut range_start_secs = 0.0f64;
                let mut range_end_secs: Option<f64> = None;
                let mut decoded_frames = 0u64;
                let mut section: Option<Section> = None;
                let mut skip_frames = 0u64;
                let mut pass = 1u32;
                let mut dsp_proc: Option<DspProcessor> = None;
                while !shared.shutdown.load(Ordering::Acquire) {
                    let watermark = dec
                        .as_ref()
                        .map_or(48_000, |d| decode_watermark_samples(d.spec()));
                    // A locally restored subtrack can have less than one buffer left.
                    // Keep the decoder seekable until resume, instead of decoding to EOF.
                    let paused_and_buffered = !shared.playing.load(Ordering::Relaxed)
                        && (stream_request.is_none() || shared.ring.len() > watermark);
                    let waiting_command = if dec.is_none() || paused_and_buffered {
                        let Ok(command) = rx.recv() else { break; };
                        Some(command)
                    } else {
                        None
                    };
                    for QueuedCommand { command: cmd, cancel, seek } in waiting_command.into_iter().chain(rx.try_iter()) {
                        match cmd {
                            Command::Play(_) | Command::PlayRange { .. } | Command::PlaySection { .. } | Command::LoadPaused { .. } | Command::LoadRangePaused { .. } | Command::PlayStream { .. } => {
                                section = None;
                                skip_frames = 0;
                                pass = 1;
                                let mut requested_section = None;
                                let (path, mut decoder, duration_hint, paused_at, req_range) = match cmd {
                                    Command::PlaySection { path, start, end, a, b, passes } => {
                                        stream_request = None;
                                        let decoder = Decoder::open(&path);
                                        requested_section = Some((a, b, passes));
                                        (path, decoder, 0.0, Some(a), Some((start.max(0.), end)))
                                    }
                                    Command::Play(path) => {
                                        stream_request = None;
                                        let decoder = Decoder::open(&path);
                                        (path, decoder, 0.0, None, None)
                                    }
                                    Command::PlayRange { path, start, end } => {
                                        stream_request = None;
                                        let decoder = Decoder::open(&path);
                                        (path, decoder, 0.0, None, Some((start.max(0.0), end)))
                                    }
                                    Command::LoadRangePaused { path, start, end, position } => {
                                        stream_request = None;
                                        let decoder = Decoder::open(&path);
                                        (path, decoder, 0.0, Some(position), Some((start.max(0.0), end)))
                                    }
                                    Command::LoadPaused { path, position } => {
                                        stream_request = None;
                                        let decoder = Decoder::open(&path);
                                        (path, decoder, 0.0, Some(position), None)
                                    }
                                    Command::PlayStream { input, request, duration_hint } => {
                                        let cancel = cancel.expect("stream commands carry a cancellation token");
                                        if cancel.load(Ordering::Acquire) {
                                            continue;
                                        }
                                        let decoder = Decoder::open_input(&input.path, input.open_source, cancel.clone());
                                        if cancel.load(Ordering::Acquire) {
                                            continue;
                                        }
                                        stream_request = Some((request, cancel));
                                        (input.path, decoder, duration_hint, None, None)
                                    }
                                    _ => unreachable!(),
                                };

                                if let Ok(ref mut opened) = decoder
                                    && let Some((dop_rate, dop_ch)) = opened.dop_candidate()
                                {
                                    let (cfg, rg) = {
                                        let guard = shared.dsp.lock().unwrap();
                                        (guard.0.clone(), guard.1)
                                    };
                                    let vol = shared.state.lock().unwrap().volume;
                                    let prefs = shared.output_prefs.lock().unwrap().clone();
                                    let want_dop = cfg.dsd_mode == DsdMode::DopPreferred
                                        && !cfg.is_active(rg)
                                        && (vol - 1.0).abs() < 1e-6;
                                    if want_dop {
                                        #[cfg(windows)]
                                        let ok = crate::wasapi_sink::probe_exclusive_24bit(&prefs, dop_rate, dop_ch);
                                        #[cfg(not(windows))]
                                        let ok = false;
                                        let _ = &prefs;
                                        if ok {
                                            opened.set_dsd_dop(true);
                                        }
                                    }
                                }

                                let mut start_frame = 0u64;
                                range_start_secs = 0.0;
                                range_end_secs = None;
                                decoded_frames = 0;
                                if let (Some((r_start, r_end)), Ok(opened)) = (req_range, &mut decoder) {
                                    range_start_secs = r_start;
                                    range_end_secs = r_end.filter(|&e| e > r_start);
                                    let end = range_end_secs.unwrap_or(opened.duration());
                                    let offset = paused_at.filter(|&t| t.is_finite() && t > 0.0
                                        && (end <= 0.0 || t + r_start < end)).unwrap_or(0.0);
                                    if r_start + offset > 0.0 {
                                        match opened.seek_position(r_start + offset) {
                                            Ok(reached) => {
                                                let rate = f64::from(opened.spec().sample_rate);
                                                start_frame = ((reached - r_start).max(0.0) * rate).round() as u64;
                                                decoded_frames = start_frame;
                                            }
                                            Err(error) => decoder = Err(error),
                                        }
                                    }
                                } else if let (Some(position), Ok(opened)) = (paused_at, &mut decoder)
                                    && position.is_finite() && position > 0.5
                                    && (opened.duration() <= 0.0 || position < opened.duration()) {
                                    match opened.seek_position(position) {
                                        Ok(reached) => start_frame = (reached * f64::from(opened.spec().sample_rate)).round() as u64,
                                        Err(_) => decoder = Decoder::open(&path),
                                    }
                                }
                                if let (Some((a, b, passes)), Ok(d)) = (requested_section, &decoder) {
                                    let rate = f64::from(d.spec().sample_rate);
                                    let end = range_end_secs.unwrap_or(d.duration()) - range_start_secs;
                                    let from = (a * rate).round() as u64;
                                    let to = (b.min(end) * rate).round() as u64;
                                    if a.is_finite() && b.is_finite() && a >= 0. && to > from && to - from >= 64 {
                                        let start = from.max(start_frame);
                                        if to > start {
                                            section = Some(Section { start, end: to, passes });
                                            skip_frames = start - start_frame;
                                            start_frame = start;
                                            decoded_frames = start;
                                        }
                                    }
                                }
                                dec = decoder.ok();
                                dsp_proc = None;
                                stream_ready = false;
                                chunk.clear();
                                chunk_offset = 0;
                                next = None;
                                next_format = None;
                                shared.format_boundary.lock().unwrap().take();
                                pending_seek = None;
                                shared.ring.clear();
                                if let Some(d) = &dec {
                                    let (cfg, rg) = {
                                        let guard = shared.dsp.lock().unwrap();
                                        (guard.0.clone(), guard.1)
                                    };
                                    let effective_active = !d.is_dop() && cfg.is_active(rg);
                                    let summary = if d.is_dop() {
                                        "DSD DoP v1.1 (绕过 DSP)".into()
                                    } else {
                                        cfg.summary(rg)
                                    };
                                    let total_dur = if d.duration() > 0.0 { d.duration() } else { duration_hint };
                                    let dur = if range_start_secs > 0.0 || range_end_secs.is_some() {
                                        let end = range_end_secs.unwrap_or(total_dur);
                                        (end - range_start_secs).max(0.0)
                                    } else {
                                        total_dur
                                    };
                                    let mut st = shared.state.lock().unwrap();
                                    st.spec = d.spec().clone();
                                    st.exact_pcm = d.exact_pcm();
                                    st.duration = dur;
                                    st.track = path;
                                    st.gapless_origin = None;
                                    st.section = section;
                                    st.ended = false;
                                    st.stream_ready = None;
                                    st.stream_wait = d.stream_wait();
                                    st.first_output_at = None;
                                    st.dsp_active = effective_active;
                                    st.dsp_summary = summary;
                                    st.dsd_dop = d.is_dop();
                                    shared.dsd_dop_flag.store(st.dsd_dop, Ordering::Relaxed);
                                    *shared.want_spec.lock().unwrap() = Some(d.spec().clone());
                                    shared.want_spec_gen.fetch_add(1, Ordering::Release);
                                    wait_for_output = Some(reset_position(&shared, start_frame, 0, true));
                                } else {
                                    wait_for_output = Some(reset_position(&shared, 0, 0, true));
                                    report_stream_failure(&shared, stream_request.as_ref());
                                }
                                shared.decode_done.store(false, Ordering::Relaxed);
                                shared.playing.store(dec.is_some() && (paused_at.is_none() || requested_section.is_some()), Ordering::Relaxed);
                                output.unpark();
                            }
                            Command::QueueNext(_) | Command::QueueNextTracked { .. } | Command::ClearNext => {
                                if next_format.take().is_some() {
                                    shared.format_boundary.lock().unwrap().take();
                                }
                                next = match cmd {
                                    Command::QueueNext(path) => Some((path, None)),
                                    Command::QueueNextTracked { path, origin } => Some((path, Some(origin))),
                                    _ => None,
                                };
                            }
                            Command::Pause => shared.playing.store(false, Ordering::Relaxed),
                            Command::Resume => {
                                let draining = shared.decode_done.load(Ordering::Relaxed) && shared.ring.len() > 0;
                                shared.playing.store(dec.is_some() || draining, Ordering::Relaxed);
                                output.unpark();
                            }
                            Command::Seek(s) => pending_seek = Some((s, seek)),
                            Command::Stop => {
                                shared.playing.store(false, Ordering::Relaxed);
                                dec = None;
                                dsp_proc = None;
                                range_start_secs = 0.0;
                                range_end_secs = None;
                                decoded_frames = 0;
                                stream_request = None;
                                stream_ready = false;
                                chunk.clear();
                                chunk_offset = 0;
                                next = None;
                                next_format = None;
                                wait_for_output = None;
                                shared.format_boundary.lock().unwrap().take();
                                shared.format_boundary_drained.store(false, Ordering::Release);
                                pending_seek = None;
                                shared.decode_done.store(false, Ordering::Relaxed);
                                let mut st = shared.state.lock().unwrap();
                                st.gapless_origin = None;
                                st.section = None;
                                section = None;
                                skip_frames = 0;
                                st.ended = false;
                                st.exact_pcm = false;
                                st.dsd_dop = false;
                                shared.dsd_dop_flag.store(false, Ordering::Relaxed);
                                st.stream_ready = None;
                                st.stream_wait = None;
                                st.first_output_at = None;
                                drop(st);
                                shared.ring.clear();
                                reset_position(&shared, 0, 0, true);
                                output.unpark();
                            }
                            Command::Volume(v) => {
                                let clamped = v.clamp(0.0, 1.0);
                                shared.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
                                shared.state.lock().unwrap().volume = clamped;
                            }
                            Command::SetDsp(cfg) => {
                                let mut guard = shared.dsp.lock().unwrap();
                                guard.0 = cfg;
                                shared.dsp_dirty.store(true, Ordering::Release);
                            }
                            Command::SetTrackReplayGain(rg) => {
                                let mut guard = shared.dsp.lock().unwrap();
                                guard.1 = rg;
                                shared.dsp_dirty.store(true, Ordering::Release);
                            }
                        }
                    }
                    if let Some((position, seek)) = pending_seek.take() {
                        let Some(decoder) = dec.as_mut() else {
                            shared.completed_seek.fetch_max(seek, Ordering::Release);
                            continue;
                        };
                        let abs_target = range_start_secs + position.max(0.0);
                        let Ok(reached) = decoder.seek_position(abs_target) else {
                            shared.completed_seek.fetch_max(seek, Ordering::Release);
                            continue;
                        };
                        if let Some((path, _, origin)) = next_format.take() {
                            next = Some((path, origin));
                            shared.format_boundary.lock().unwrap().take();
                        }
                        shared.ring.clear();
                        chunk.clear();
                        chunk_offset = 0;
                        let rate = f64::from(decoder.spec().sample_rate);
                        let rel_secs = (reached - range_start_secs).max(0.0);
                        let rel_frames = (rel_secs * rate).round() as u64;
                        decoded_frames = rel_frames;
                        skip_frames = 0;
                        section = None;
                        shared.state.lock().unwrap().section = None;
                        wait_for_output = Some(reset_position(&shared, rel_frames, seek, true));
                        output.unpark();
                    }
                    if next_format.is_some() {
                        let drained = shared.format_boundary.lock().unwrap().as_ref().is_some_and(|boundary| boundary.drained);
                        if drained && let Some((path, decoder, origin)) = next_format.take() {
                            begin_queued_track(&shared, path, &decoder, origin);
                            shared.format_boundary.lock().unwrap().take();
                            shared.format_boundary_drained.store(false, Ordering::Release);
                            stream_request = None;
                            dec = Some(decoder);
                            output.unpark();
                        } else {
                            std::thread::sleep(Duration::from_millis(4));
                        }
                        continue;
                    }
                    if let Some(generation) = wait_for_output {
                        if shared.output_generation.load(Ordering::Acquire) < generation {
                            std::thread::sleep(Duration::from_millis(2));
                            continue;
                        }
                        wait_for_output = None;
                    }
                    let Some(d) = dec.as_mut() else {
                        continue;
                    };
                    if stream_request.is_none() && !shared.playing.load(Ordering::Relaxed) {
                        continue;
                    }
                    if chunk_offset < chunk.len() {
                        let channels = d.spec().channels.max(1) as usize;
                        let written = shared.ring.push_available(&chunk[chunk_offset..], channels);
                        chunk_offset += written;
                        if written == 0 {
                            std::thread::sleep(Duration::from_millis(2));
                        } else if !stream_ready && let Some((request, _)) = &stream_request {
                            shared.state.lock().unwrap().stream_ready = Some(*request);
                            stream_ready = true;
                        }
                        continue;
                    }
                    if shared.ring.len() > decode_watermark_samples(d.spec()) {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        continue;
                    }
                    // Turn at B before reading another packet, including when B
                    // coincides with EOF. Already submitted audio stays intact.
                    if let Some(span) = section
                        && decoded_frames >= span.end && (span.passes == 0 || pass < span.passes)
                    {
                        let rate = f64::from(d.spec().sample_rate);
                        let absolute = range_start_secs + span.start as f64 / rate;
                        if let Ok(reached) = d.seek_position(absolute) {
                            skip_frames = ((absolute - reached).max(0.) * rate).round() as u64;
                            decoded_frames = span.start;
                            pass = pass.saturating_add(1);
                        } else {
                            shared.state.lock().unwrap().section = None;
                            section = None;
                        }
                    }
                    chunk.clear();
                    chunk_offset = 0;
                    let eof = match d.next_chunk(&mut chunk) {
                        Ok(false) => {
                            let ch = d.spec().channels.max(1) as usize;
                            let sr = d.spec().sample_rate.max(1);
                            if skip_frames > 0 {
                                let skip = skip_frames.min((chunk.len() / ch) as u64);
                                skip_frames -= skip;
                                chunk.drain(..skip as usize * ch);
                                if chunk.is_empty() { continue; }
                            }
                            if let Some(span) = section
                                && (span.passes == 0 || pass < span.passes)
                            {
                                let left = span.end.saturating_sub(decoded_frames);
                                chunk.truncate((left as usize).saturating_mul(ch));
                            }
                            let mut hit_end = false;
                            if let Some(end_abs) = range_end_secs {
                                let max_frames = ((end_abs - range_start_secs).max(0.0) * f64::from(sr)).round() as u64;
                                let rem = max_frames.saturating_sub(decoded_frames) as usize;
                                let max_samples = rem * ch;
                                if chunk.len() >= max_samples {
                                    chunk.truncate(max_samples);
                                    hit_end = true;
                                }
                            }
                            decoded_frames += (chunk.len() / ch) as u64;
                            if !d.is_dop() {
                                if shared.dsp_dirty.swap(false, Ordering::AcqRel)
                                    || dsp_proc.as_ref().is_none_or(|p| !p.matches_stream(sr, d.spec().channels))
                                {
                                    let (cfg, rg) = {
                                        let guard = shared.dsp.lock().unwrap();
                                        (guard.0.clone(), guard.1)
                                    };
                                    let proc = DspProcessor::new(&cfg, rg, sr, d.spec().channels);
                                    let mut st = shared.state.lock().unwrap();
                                    st.dsp_active = proc.is_active();
                                    st.dsp_summary = cfg.summary(rg);
                                    dsp_proc = Some(proc);
                                }
                                if let Some(proc) = &mut dsp_proc {
                                    proc.process_interleaved(&mut chunk);
                                }
                                if let Ok(mut tap) = shared.tap.try_lock() {
                                    tap.extend(chunk.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
                                    let excess = tap.len().saturating_sub(8192);
                                    if excess > 0 {
                                        tap.drain(..excess);
                                    }
                                }
                                if shared.meters_active.load(Ordering::Relaxed) {
                                    if let Ok(mut stap) = shared.stereo_tap.try_lock() {
                                        for frame in chunk.chunks_exact(ch) {
                                            let l = frame[0];
                                            let r = if ch >= 2 { frame[1] } else { l };
                                            stap.push([l, r]);
                                        }
                                        let excess = stap.len().saturating_sub(384);
                                        if excess > 0 {
                                            stap.drain(..excess);
                                        }
                                    }
                                    if let Ok(mut meter) = shared.meter.try_lock() {
                                        *meter = crate::bands::compute_stereo_meter(&chunk, ch);
                                    }
                                }
                            }
                            hit_end && chunk.is_empty()
                        }
                        Ok(true) => true,
                        Err(_) => {
                            report_stream_failure(&shared, stream_request.as_ref());
                            dec = None;
                            shared.playing.store(false, Ordering::Relaxed);
                            continue;
                        }
                    };
                    if eof {
                        if stream_request.is_some() && !stream_ready {
                            report_stream_failure(&shared, stream_request.as_ref());
                            dec = None;
                            shared.playing.store(false, Ordering::Relaxed);
                            continue;
                        }
                        section = None;
                        // Gapless: keep the stream and ring alive, swap decoder.
                        let queued = next.take().and_then(|(path, origin)| {
                            Decoder::open(&path).ok().map(|decoder| (path, decoder, origin))
                        });
                        if let Some((path, decoder, origin)) = queued {
                            range_start_secs = 0.0;
                            range_end_secs = None;
                            decoded_frames = 0;
                            if same_output_format(d.spec(), decoder.spec()) {
                                stream_request = None;
                                begin_queued_track(&shared, path, &decoder, origin);
                                dec = Some(decoder);
                            } else {
                                next_format = Some((path, decoder, origin));
                                *shared.format_boundary.lock().unwrap() = Some(FormatBoundary {
                                    generation: shared.generation.load(Ordering::Acquire),
                                    drained: false,
                                });
                            }
                        } else {
                            shared.decode_done.store(true, Ordering::Relaxed);
                            dec = None;
                        }
                    }
                }
            });
        }

        Engine { tx, output, shared, stream_cancel: Mutex::new(None), seek_serial: AtomicU64::new(0) }
    }

    pub fn command(&self, c: Command) {
        if let Command::Seek(position) = c {
            self.seek(position);
            return;
        }
        let mut current = self.stream_cancel.lock().unwrap();
        if matches!(&c, Command::Play(_) | Command::PlayRange { .. } | Command::PlaySection { .. } | Command::LoadPaused { .. } | Command::LoadRangePaused { .. } | Command::PlayStream { .. } | Command::Stop) {
            if let Some(previous) = current.take() {
                previous.store(true, Ordering::Release);
            }
        }
        let cancel = if matches!(&c, Command::PlayStream { .. }) {
            let cancel = Arc::new(AtomicBool::new(false));
            *current = Some(cancel.clone());
            Some(cancel)
        } else {
            None
        };
        if matches!(&c, Command::Pause | Command::LoadPaused { .. } | Command::LoadRangePaused { .. } | Command::Stop) {
            self.shared.playing.store(false, Ordering::Relaxed);
            self.output.unpark();
        } else if matches!(&c, Command::Resume) && current.is_some() {
            // Already queued samples can play even if the decoder is waiting for the network.
            let state = self.shared.state.lock().unwrap();
            if state.stream_ready.is_some()
                && state.stream_wait.as_ref().is_some_and(|waiting| waiting.load(Ordering::Acquire)) {
                self.shared.playing.store(true, Ordering::Relaxed);
                self.output.unpark();
            }
        }
        let _ = self.tx.send(QueuedCommand { command: c, cancel, seek: 0 });
    }

    /// Request a seek and return its sequence number for comparison with a snapshot.
    pub fn seek(&self, position: f64) -> u64 {
        let _submission = self.stream_cancel.lock().unwrap();
        let seek = self.seek_serial.fetch_add(1, Ordering::Relaxed) + 1;
        if self.tx.send(QueuedCommand { command: Command::Seek(position), cancel: None, seek }).is_err() {
            self.shared.completed_seek.fetch_max(seek, Ordering::Release);
        }
        seek
    }

    pub fn take_stream_failure(&self) -> Option<u64> {
        self.shared.stream_failure.lock().unwrap().take()
    }

    /// Record the first successful output write after a track is loaded.
    pub fn enable_output_timing(&self) {
        self.shared.measure_output.store(true, Ordering::Relaxed);
    }

    pub fn configure_output(&self, preferences: OutputPreferences) {
        {
            *self.shared.output_prefs.lock().unwrap() = preferences.clone();
            let mut pending = self.shared.output_config.lock().unwrap();
            *pending = Some(preferences);
            self.shared.output_config_dirty.store(true, Ordering::Release);
            let mut state = self.shared.state.lock().unwrap();
            state.output_open = false;
            state.output_reconnecting = false;
            state.output_error = None;
            state.route = OutputRoute::default();
        }
        self.output.unpark();
    }

    pub fn set_meters_active(&self, active: bool) {
        self.shared.meters_active.store(active, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_reusing(PathBuf::new(), String::new(), String::new())
    }

    /// Refresh a previously allocated snapshot without cloning path, codec, or dsp_summary each frame.
    pub fn update_snapshot(&self, snapshot: &mut Snapshot) {
        *snapshot = self.snapshot_reusing(
            std::mem::take(&mut snapshot.track),
            std::mem::take(&mut snapshot.spec.codec),
            std::mem::take(&mut snapshot.dsp_summary),
        );
    }

    fn snapshot_reusing(&self, mut track: PathBuf, mut codec: String, mut dsp_summary: String) -> Snapshot {
        let st = self.shared.state.lock().unwrap();
        let completed_seek = self.shared.completed_seek.load(Ordering::Acquire);
        let output_generation = self.shared.output_generation.load(Ordering::Acquire);
        let frames = self.shared.frames.load(Ordering::Relaxed);
        let frames = if self.shared.generation.load(Ordering::Acquire) != output_generation {
            self.shared.position_reset.lock().unwrap().frame
        } else {
            frames
        };
        if track != st.track {
            track.clone_from(&st.track);
        }
        if codec != st.spec.codec {
            codec.clone_from(&st.spec.codec);
        }
        if dsp_summary != st.dsp_summary {
            dsp_summary.clone_from(&st.dsp_summary);
        }
        let bit_perfect = st.output_open
            && !st.output_reconnecting
            && st.exact_pcm
            && !st.dsp_active
            && st.mode == OutputMode::Exclusive
            && !st.resampled
            && st.output_rate == st.spec.sample_rate
            && (st.volume - 1.0).abs() < 1e-6
            && st.output_bits >= st.spec.bit_depth;
        let (frames, section_pass) = st.section.map_or((frames, None), |span| span.position(frames));
        Snapshot {
            section_pass,
            playing: self.shared.playing.load(Ordering::Relaxed),
            position: frames as f64 / st.spec.sample_rate.max(1) as f64,
            duration: st.duration,
            spec: AudioSpec {
                sample_rate: st.spec.sample_rate,
                channels: st.spec.channels,
                bit_depth: st.spec.bit_depth,
                codec,
            },
            mode: st.mode,
            output_rate: st.output_rate,
            output_bits: st.output_bits,
            output_open: st.output_open,
            output_reconnecting: st.output_reconnecting,
            output_error: st.output_error.clone(),
            route: st.route.clone(),
            resampled: st.resampled,
            bit_perfect,
            exact_pcm: st.exact_pcm,
            buffered: self.shared.ring.len() as f32 / st.spec.channels.max(1) as f32 / st.spec.sample_rate.max(1) as f32,
            underruns: self.shared.underruns.load(Ordering::Relaxed),
            volume: st.volume,
            track,
            gapless_origin: st.gapless_origin,
            ended: st.ended,
            stream_ready: st.stream_ready,
            stream_waiting: st.stream_wait.as_ref().is_some_and(|waiting| waiting.load(Ordering::Acquire)),
            completed_seek,
            first_output_at: st.first_output_at,
            dsp_active: st.dsp_active,
            dsp_summary,
            dsd_dop: st.dsd_dop,
        }
    }

    pub fn tap_mono(&self, out: &mut Vec<f32>) {
        if let Ok(t) = self.shared.tap.try_lock() {
            out.clear();
            out.extend_from_slice(&t);
        }
    }

    pub fn tap_stereo(&self, out: &mut Vec<[f32; 2]>) {
        if let Ok(t) = self.shared.stereo_tap.try_lock() {
            out.clear();
            out.extend_from_slice(&t);
        }
    }

    /// Lightweight smoothed `(bass, vocal)` energy in `0.0..=1.0` computed from the
    /// recent output tap without blocking the audio thread.
    pub fn energy_envelope(&self) -> (f32, f32) {
        let Ok(tap) = self.shared.tap.try_lock() else {
            return (0.0, 0.0);
        };
        compute_energy_envelope(&tap)
    }

    pub fn stereo_meter(&self) -> crate::bands::StereoMeter {
        if !self.shared.playing.load(Ordering::Relaxed) {
            return crate::bands::StereoMeter::default();
        }
        self.shared
            .meter
            .try_lock()
            .map(|m| *m)
            .unwrap_or_default()
    }
}

/// Computes normalized `(bass, vocal)` RMS energy in `0.0..=1.0` from mono PCM samples.
pub fn compute_energy_envelope(samples: &[f32]) -> (f32, f32) {
    let take = samples.len().min(256);
    if take == 0 {
        return (0.0, 0.0);
    }
    let slice = &samples[samples.len() - take..];
    let mut lp = 0.0f32;
    let mut bass_sq = 0.0f32;
    let mut vocal_sq = 0.0f32;
    for &x in slice {
        lp += 0.08 * (x - lp);
        let hp = x - lp;
        bass_sq += lp * lp;
        vocal_sq += hp * hp;
    }
    let n = take as f32;
    let bass = ((bass_sq / n).sqrt() * 3.8).clamp(0.0, 1.0);
    let vocal = ((vocal_sq / n).sqrt() * 4.5).clamp(0.0, 1.0);
    (bass, vocal)
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        if let Ok(Some(cancel)) = self.stream_cancel.get_mut() {
            cancel.store(true, Ordering::Release);
        }
        self.output.unpark();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_named(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("forma_engine");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        crate::decode::tests_support::write_wav(&p, 44100, 1.2);
        p
    }

    fn fixture() -> PathBuf {
        fixture_named("t.wav")
    }

    fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
        for _ in 0..200 {
            if f() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("condition never held: {what}");
    }

    #[test]
    #[ignore = "uses the cached online audio files"]
    fn seek_cached_online_audio() {
        let dir = std::path::Path::new(r"D:\Forma_UI\target\hifi-testlib\.forma-online\audio");
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("flac" | "mp3" | "m4a")
                )
            })
            .collect();
        files.sort();
        let picks: Vec<PathBuf> = files
            .iter()
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("flac"))
            .take(1)
            .chain(
                files
                    .iter()
                    .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("mp3"))
                    .take(1),
            )
            .cloned()
            .collect();
        assert!(!picks.is_empty(), "no cached online audio");

        let sink = crate::sink::NullSink::new();
        let e = Engine::spawn(move || Box::new(sink));
        for path in picks {
            e.command(Command::Play(path.clone()));
            wait_until("duration", || {
                let snap = e.snapshot();
                snap.track == path && snap.duration > 1.0
            });
            let snap = e.snapshot();
            println!(
                "{}: spec={:?} duration={:.3}",
                path.file_name().unwrap().to_string_lossy(),
                snap.spec,
                snap.duration
            );
            wait_until("playback", || e.snapshot().position > 0.05);
            e.command(Command::Seek(30.0));
            wait_until("seek 30s", || (e.snapshot().position - 30.0).abs() < 0.5);
            println!("  seek ok: position={:.3}", e.snapshot().position);
            e.command(Command::Stop);
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }

    #[test]
    fn reconfigure_output_while_playing_reports_endpoint_without_restarting_track() {
        struct ConfigurableSink {
            inner: crate::NullSink,
            preferences: OutputPreferences,
        }
        impl Sink for ConfigurableSink {
            fn configure(&mut self, preferences: &OutputPreferences) {
                self.preferences = preferences.clone();
            }
            fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
                if self.preferences.device_id.as_deref() == Some("disconnected") {
                    return Err("device unavailable".into());
                }
                self.inner.open(spec)
            }
            fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize {
                self.inner.pump(ring, frames, gain)
            }
            fn mode(&self) -> OutputMode { self.preferences.mode }
            fn info(&self) -> crate::sink::OutputInfo { self.inner.info() }
            fn route(&self) -> OutputRoute {
                OutputRoute { endpoint: self.preferences.device_id.as_deref().map(Into::into),
                    ..Default::default() }
            }
            fn close(&mut self) { self.inner.close(); }
        }

        let engine = Engine::spawn(|| Box::new(ConfigurableSink {
            inner: crate::NullSink::new(), preferences: OutputPreferences::default(),
        }));
        let track = fixture_named("output-switch.wav");
        engine.command(Command::Play(track.clone()));
        wait_until("initial playback", || engine.snapshot().position >= 0.15);
        let previous = engine.snapshot().position;
        engine.configure_output(OutputPreferences { mode: OutputMode::Exclusive, device_id: Some("DAC".into()) });
        wait_until("reopened DAC", || engine.snapshot().route.endpoint.as_deref() == Some("DAC"));
        let snap = engine.snapshot();
        assert!(snap.output_open && snap.playing && snap.bit_perfect);
        assert_eq!(snap.track, track);
        assert!(snap.position >= previous);

        engine.configure_output(OutputPreferences { mode: OutputMode::Shared, device_id: Some("disconnected".into()) });
        wait_until("output failure", || engine.snapshot().output_error.is_some());
        let stopped = engine.snapshot();
        assert!(!stopped.playing && !stopped.output_open && !stopped.bit_perfect);
        engine.configure_output(OutputPreferences::default());
        engine.command(Command::Resume);
        wait_until("resumed on default", || {
            let snap = engine.snapshot();
            snap.output_open && snap.output_error.is_none() && snap.position > stopped.position
        });
    }

    #[test]
    fn local_section_loops_exact_frames_inside_cue_and_then_continues() {
        let sink = crate::NullSink::new();
        let written = sink.written.clone();
        let e = Engine::spawn(move || Box::new(sink));
        let path = fixture_named("repeat-section-cue.wav");
        e.command(Command::PlaySection { path, start: 0.25, end: Some(1.05),
            a: 0.1, b: 0.3, passes: 3 });
        wait_until("second pass", || e.snapshot().section_pass == Some(2));
        assert!(e.snapshot().position < 0.34);
        wait_until("end after final pass", || e.snapshot().ended);
        let s = e.snapshot();
        assert_eq!(s.section_pass, None);
        assert!((s.position - 0.8).abs() < 0.002);
        let expected = (1.10 * f64::from(s.spec.sample_rate)).round() as u64;
        assert!(written.load(Ordering::Relaxed).abs_diff(expected) <= 2);
    }

    #[test]
    fn cue_resume_is_silent_and_seeks_in_track_time() {
        let sink = crate::NullSink::new();
        let written = sink.written.clone();
        let e = Engine::spawn(move || Box::new(sink));
        let path = fixture_named("resume-cue.wav");
        e.command(Command::LoadRangePaused { path: path.clone(), start: 0.25,
            end: Some(1.05), position: 0.40 });
        wait_until("CUE restored", || e.snapshot().track == path && e.snapshot().position > 0.36);
        let s = e.snapshot();
        assert!(!s.playing && (s.duration - 0.80).abs() < 0.001);
        assert!((s.position - 0.40).abs() < 0.03);
        e.command(Command::Seek(0.60));
        wait_until("relative seek", || (e.snapshot().position - 0.60).abs() < 0.03);
        assert_eq!(written.load(Ordering::Relaxed), 0);
        e.command(Command::Resume);
        wait_until("end of CUE subtrack", || e.snapshot().ended);
        assert!(e.snapshot().position < 0.86);
    }

    #[test]
    fn play_pause_seek_and_gapless() {
        let sink = crate::sink::NullSink::new();
        let written = sink.written.clone();
        let e = Engine::spawn(move || Box::new(sink));
        e.command(Command::Play(fixture()));
        wait_until("playback start", || e.snapshot().position > 0.05);
        let s = e.snapshot();
        assert!(s.playing && s.spec.sample_rate == 44100);
        e.command(Command::Pause);
        // Give the engine thread (and any in-flight device pump) time to land;
        // parallel test load can delay both well past a frame.
        std::thread::sleep(std::time::Duration::from_millis(250));
        let p0 = e.snapshot().position;
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(
            (e.snapshot().position - p0).abs() < 1e-6,
            "pause must freeze position (p0={p0}, now={})",
            e.snapshot().position
        );
        e.command(Command::Resume);
        // Queue before the seek so the decode thread cannot reach EOF before
        // it knows about the next track (that would correctly end playback
        // instead of doing a gapless swap).
        let next = fixture_named("next.wav");
        e.command(Command::QueueNext(next.clone()));
        e.command(Command::Seek(0.15));
        wait_until("seek", || (e.snapshot().position - 0.15).abs() < 0.03);
        wait_until("gapless", || e.snapshot().track == next && e.snapshot().position < 0.1);
        assert!(written.load(Ordering::Relaxed) > 44100 / 2);
        e.command(Command::Stop);
    }

    #[test]
    fn energy_envelope_separates_silence_bass_and_vocal() {
        assert_eq!(compute_energy_envelope(&[]), (0.0, 0.0));
        assert_eq!(compute_energy_envelope(&[0.0; 256]), (0.0, 0.0));
        let bass_sine: Vec<f32> = (0..256)
            .map(|i| (2.0 * std::f32::consts::PI * 90.0 * i as f32 / 48000.0).sin() * 0.6)
            .collect();
        let (bass, vocal) = compute_energy_envelope(&bass_sine);
        assert!(bass > 0.25 && bass > vocal * 1.5, "bass={bass}, vocal={vocal}");

        let vocal_sine: Vec<f32> = (0..256)
            .map(|i| (2.0 * std::f32::consts::PI * 2200.0 * i as f32 / 48000.0).sin() * 0.6)
            .collect();
        let (bass_hi, vocal_hi) = compute_energy_envelope(&vocal_sine);
        assert!(vocal_hi > 0.4 && vocal_hi > bass_hi * 2.0, "bass_hi={bass_hi}, vocal_hi={vocal_hi}");
    }
}

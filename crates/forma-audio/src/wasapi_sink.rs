//! WASAPI output. Default is the shared 48 kHz float path (the same shape as
//! Folia: source f32 + AUTOCONVERTPCM + PollingShared), which is the known-good
//! path for Realtek onboard audio. Exclusive mode is opt-in through
//! `FORMA_EXCLUSIVE=1` and negotiates 32f → 24-in-32 → packed 24 → 16-bit at
//! the source rate, following the documented buffer-alignment recovery for
//! event-driven streams.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Async, FixedAsync, Resampler, SincInterpolationParameters, WindowFunction};
use wasapi::{
    initialize_mta, AudioClient, AudioRenderClient, Device, DeviceEnumerator, DeviceEventCallbacks,
    DeviceEventRegistration, Direction, Handle, Role, SampleType, StreamMode, WaveFormat,
};

use crate::sink::{OutputInfo, OutputMode, Sink};
use crate::{AudioSpec, SharedRing};

mod gain;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutFormat {
    F32,
    I32,
    I24In32,
    I24,
    I16,
}

impl OutFormat {
    fn carries_dop(self) -> bool {
        matches!(self, Self::I24 | Self::I24In32 | Self::I32)
    }

    fn bits(self) -> u16 {
        match self {
            OutFormat::F32 => 32,
            OutFormat::I32 => 32,
            OutFormat::I24In32 => 24,
            OutFormat::I24 => 24,
            OutFormat::I16 => 16,
        }
    }

    fn bytes_per_sample(self) -> usize {
        match self {
            OutFormat::F32 | OutFormat::I32 | OutFormat::I24In32 => 4,
            OutFormat::I24 => 3,
            OutFormat::I16 => 2,
        }
    }

    fn from_wave_format(fmt: &WaveFormat) -> Option<Self> {
        let sub = fmt.get_subformat().ok()?;
        let bits = fmt.get_bitspersample();
        let valid = fmt.get_validbitspersample();
        match (sub, bits, valid) {
            (SampleType::Float, 32, _) => Some(OutFormat::F32),
            (SampleType::Int, 32, 32) => Some(OutFormat::I32),
            (SampleType::Int, 32, 24) => Some(OutFormat::I24In32),
            (SampleType::Int, 24, 24) => Some(OutFormat::I24),
            (SampleType::Int, 16, 16) => Some(OutFormat::I16),
            _ => None,
        }
    }
}

pub struct WasapiSink {
    preferences: crate::OutputPreferences,
    route: crate::OutputRoute,
    com_initialized: bool,
    error: Option<String>,
    event_timeouts: u8,
    default_device_events: Option<DefaultDeviceEvents>,
    client: Option<AudioClient>,
    running: bool,
    render: Option<AudioRenderClient>,
    event: Option<Handle>,
    mode: OutputMode,
    channels: usize,
    src_rate: u32,
    src_bits: u16,
    out_rate: u32,
    out_fmt: OutFormat,
    period_frames: usize,
    buffer_frames: usize,
    block_align: usize,
    needs_prefill: bool,
    silent_periods: u32,
    fade_in_remaining: usize,
    fade_in_total: usize,
    volume: gain::OutputGain,
    raw_passthrough: bool,
    last_write: Option<Instant>,
    resampler: Option<StreamResampler>,
    resampled: bool,
    in_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    encode_buf: Vec<u8>,
    noise: u32,
}

fn render_default_callbacks(pending: &Arc<AtomicBool>) -> DeviceEventCallbacks {
    let changed = pending.clone();
    let mut callbacks = DeviceEventCallbacks::new();
    callbacks.set_default_device_callback(move |direction, role, _| {
        if matches!((direction, role), (Direction::Render, Role::Console)) {
            changed.store(true, Ordering::Release);
        }
    });
    callbacks
}

/// UI inventory notifications are separate from stream routing: a newly plugged
/// headset may change the list, but must not reopen a pinned output. Own this
/// on a COM-initialized thread and drop it before that apartment shuts down.
pub struct OutputDeviceWatch {
    _registration: Option<DeviceEventRegistration>,
    pending: Arc<AtomicBool>,
}

impl OutputDeviceWatch {
    pub fn subscribe() -> Self {
        let pending = Arc::new(AtomicBool::new(false));
        let mut callbacks = render_default_callbacks(&pending);
        let changed = pending.clone();
        callbacks.set_device_state_callback(move |_, _| changed.store(true, Ordering::Release));
        let changed = pending.clone();
        callbacks.set_device_added_callback(move |_| changed.store(true, Ordering::Release));
        let changed = pending.clone();
        callbacks.set_device_removed_callback(move |_| changed.store(true, Ordering::Release));
        let registration = DeviceEnumerator::new()
            .and_then(|devices| devices.register_notification_callback(callbacks)).ok();
        // Manual enumeration remains available even if registration failed.
        Self { _registration: registration, pending }
    }

    pub fn take_change(&self) -> bool {
        self.pending.swap(false, Ordering::AcqRel)
    }
}

struct DefaultDeviceEvents {
    _registration: DeviceEventRegistration,
    pending: Arc<AtomicBool>,
}

impl DefaultDeviceEvents {
    fn register(enumerator: &DeviceEnumerator) -> Option<Self> {
        let pending = Arc::new(AtomicBool::new(false));
        let callbacks = render_default_callbacks(&pending);
        let registration = enumerator.register_notification_callback(callbacks).ok()?;
        Some(Self { _registration: registration, pending })
    }
}

impl WasapiSink {
    pub fn new() -> Self {
        let exclusive = std::env::var("FORMA_EXCLUSIVE")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        Self {
            preferences: crate::OutputPreferences {
                device_id: None,
                mode: if exclusive { OutputMode::Exclusive } else { OutputMode::Shared },
                ..Default::default()
            },
            route: crate::OutputRoute::default(),
            com_initialized: false,
            error: None,
            event_timeouts: 0,
            default_device_events: None,
            client: None,
            running: false,
            render: None,
            event: None,
            mode: OutputMode::Shared,
            channels: 2,
            src_rate: 44100,
            src_bits: 16,
            out_rate: 44100,
            out_fmt: OutFormat::F32,
            period_frames: 441,
            buffer_frames: 441,
            block_align: 8,
            needs_prefill: false,
            silent_periods: 0,
            fade_in_remaining: 0,
            fade_in_total: 0,
            volume: Default::default(),
            raw_passthrough: false,
            last_write: None,
            resampler: None,
            resampled: false,
            in_scratch: Vec::new(),
            out_scratch: Vec::new(),
            encode_buf: Vec::new(),
            noise: 0x9E37_79B9,
        }
    }

    fn arm_fade_in(&mut self) {
        self.volume = Default::default();
        if self.raw_passthrough {
            self.fade_in_remaining = 0;
            self.fade_in_total = 0;
            return;
        }
        // ~3 ms smooth cosine fade-in prevents clicks after silence, seek, or resume
        // while staying bit-identical (zero scaling) once settled.
        let frames = ((self.out_rate as usize) * 3 / 1000).clamp(32, 512);
        self.fade_in_total = frames;
        self.fade_in_remaining = frames;
    }

    fn prefill_exclusive_silence(&mut self) -> Result<(), String> {
        if self.mode != OutputMode::Exclusive || !self.needs_prefill {
            return Ok(());
        }
        let Some(render) = self.render.as_ref() else {
            return Ok(());
        };
        let bytes = self.buffer_frames.saturating_mul(self.block_align);
        if bytes > 0 {
            self.encode_buf.clear();
            self.encode_buf.resize(bytes, 0);
            render
                .write_to_device(&self.encode_buf, None)
                .map_err(|e| format!("{e:?}"))?;
        }
        self.needs_prefill = false;
        Ok(())
    }
}

fn exclusive_candidates(
    rate: usize,
    channels: usize,
    src_bits: u16,
) -> Vec<(WaveFormat, OutFormat)> {
    let mut formats = vec![
        (WaveFormat::new(32, 32, SampleType::Float, rate, channels, None), OutFormat::F32),
        (WaveFormat::new(24, 24, SampleType::Int, rate, channels, None), OutFormat::I24),
        (WaveFormat::new(32, 32, SampleType::Int, rate, channels, None), OutFormat::I32),
        (WaveFormat::new(32, 24, SampleType::Int, rate, channels, None), OutFormat::I24In32),
        (WaveFormat::new(16, 16, SampleType::Int, rate, channels, None), OutFormat::I16),
    ];
    // Prefer the narrowest exact container and keep 24-in-32 behind packed 24 and
    // native 32-bit int: Realtek HDA drivers can emit intermittent electrical static
    // in 24-in-32 mode (including for lossy streams where src_bits == 32).
    formats.sort_by_key(|(_, fmt)| {
        if src_bits <= 16 {
            match fmt {
                OutFormat::I16 => 0,
                OutFormat::I24 => 1,
                OutFormat::I32 => 2,
                OutFormat::F32 => 3,
                OutFormat::I24In32 => 4,
            }
        } else {
            match fmt {
                OutFormat::F32 => 0,
                OutFormat::I24 => 1,
                OutFormat::I32 => 2,
                OutFormat::I24In32 => 3,
                OutFormat::I16 => 4,
            }
        }
    });
    if let Some(want) = requested_out_format() {
        formats.retain(|(_, format)| *format == want);
    }
    formats
}

/// Diagnostic override: FORMA_OUT_FORMAT=32f|32|24in32|24|16.
fn requested_out_format() -> Option<OutFormat> {
    let raw = std::env::var("FORMA_OUT_FORMAT").ok()?;
    match raw.to_ascii_lowercase().as_str() {
        "32f" | "f32" => Some(OutFormat::F32),
        "32" | "i32" => Some(OutFormat::I32),
        "24in32" | "24-in-32" => Some(OutFormat::I24In32),
        "24" => Some(OutFormat::I24),
        "16" => Some(OutFormat::I16),
        _ => None,
    }
}

fn exclusive_target_period_hns() -> i64 {
    let ms: i64 = std::env::var("FORMA_EXCLUSIVE_PERIOD_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20)
        .clamp(10, 50);
    ms * 10_000
}

type ExclusiveOpen = (AudioClient, Option<Handle>, AudioRenderClient, usize, usize, usize, OutFormat);

/// Exclusive is tried event driven first, then polled. Some drivers reject
/// event-driven mode at rates that are not multiples of the device period
/// (e.g. 44.1 kHz against a 48 kHz engine) while polling still works; polling
/// keeps the stream bit-perfect and avoids the system mixer.
fn try_exclusive(device: &Device, fmt: &WaveFormat) -> Result<ExclusiveOpen, String> {
    try_exclusive_events(device, fmt).or_else(|_| try_exclusive_polling(device, fmt))
}

fn fill_initial_silence(
    render: &AudioRenderClient,
    frames: usize,
    fmt: &WaveFormat,
) -> Result<(), String> {
    if frames == 0 {
        return Ok(());
    }
    let bytes = frames * fmt.get_blockalign() as usize;
    let silence = vec![0u8; bytes];
    // Write explicit zero PCM bytes rather than AUDCLNT_BUFFERFLAGS_SILENT, which
    // triggers mute-gate pops on some Realtek/USB exclusive drivers.
    render
        .write_to_device(&silence, None)
        .map_err(|e| format!("{e:?}"))
}

fn try_exclusive_events_with_period(
    device: &Device,
    accepted: &WaveFormat,
    out_fmt: OutFormat,
    desired_hns: i64,
) -> Result<ExclusiveOpen, String> {
    let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    let period = client
        .calculate_aligned_period_near(desired_hns, Some(128), accepted)
        .map_err(|e| format!("{e:?}"))?;
    if client
        .initialize_client(
            accepted,
            Direction::Render,
            StreamMode::EventsExclusive { period_hns: period },
            None,
        )
        .is_err()
    {
        // AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED recovery from the Initialize docs:
        // take the aligned frame count from GetBufferSize, recreate the client
        // and initialize again with the matching period.
        let frames = client.get_buffer_size().map_err(|e| format!("{e:?}"))?;
        let rate = accepted.get_samplespersec().max(1) as f64;
        let aligned = ((10_000_000.0 * frames as f64 / rate).round() as i64).max(1);
        drop(client);
        let mut retry = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
        retry
            .initialize_client(
                accepted,
                Direction::Render,
                StreamMode::EventsExclusive { period_hns: aligned },
                None,
            )
            .map_err(|e| format!("{e:?}"))?;
        client = retry;
    }
    let buffer_frames = client.get_buffer_size().map_err(|e| format!("{e:?}"))? as usize;
    let event = client.set_get_eventhandle().map_err(|e| format!("{e:?}"))?;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?;
    fill_initial_silence(&render, buffer_frames, accepted)?;
    client.start_stream().map_err(|e| format!("{e:?}"))?;
    let block_align = accepted.get_blockalign() as usize;
    Ok((
        client,
        Some(event),
        render,
        buffer_frames.max(1),
        buffer_frames.max(1),
        block_align,
        out_fmt,
    ))
}

fn try_exclusive_events(device: &Device, fmt: &WaveFormat) -> Result<ExclusiveOpen, String> {
    let probe = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    let accepted = probe
        .is_supported_exclusive_with_quirks(fmt)
        .map_err(|e| format!("{e:?}"))?;
    let out_fmt = OutFormat::from_wave_format(&accepted)
        .ok_or_else(|| "Unsupported exclusive wire format".to_string())?;
    let expected_align = out_fmt.bytes_per_sample() * accepted.get_nchannels() as usize;
    if accepted.get_blockalign() as usize != expected_align {
        return Err(format!(
            "Exclusive block align mismatch: got {}, expected {expected_align}",
            accepted.get_blockalign()
        ));
    }
    drop(probe);

    let target = exclusive_target_period_hns();
    try_exclusive_events_with_period(device, &accepted, out_fmt, target).or_else(|err| {
        if target != 100_000 {
            try_exclusive_events_with_period(device, &accepted, out_fmt, 100_000)
        } else {
            Err(err)
        }
    })
}

fn try_exclusive_polling(device: &Device, fmt: &WaveFormat) -> Result<ExclusiveOpen, String> {
    let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    let accepted = client
        .is_supported_exclusive_with_quirks(fmt)
        .map_err(|e| format!("{e:?}"))?;
    let out_fmt = OutFormat::from_wave_format(&accepted)
        .ok_or_else(|| "Unsupported exclusive wire format".to_string())?;
    let target = exclusive_target_period_hns();
    let period = client
        .calculate_aligned_period_near(target, Some(128), &accepted)
        .map_err(|e| format!("{e:?}"))?;
    if client
        .initialize_client(
            &accepted,
            Direction::Render,
            StreamMode::PollingExclusive {
                period_hns: period,
                buffer_duration_hns: (period * 4).max(400_000),
            },
            None,
        )
        .is_err()
    {
        let frames = client.get_buffer_size().map_err(|e| format!("{e:?}"))?;
        let rate = accepted.get_samplespersec().max(1) as f64;
        let aligned = ((10_000_000.0 * frames as f64 / rate).round() as i64).max(1);
        drop(client);
        let mut retry = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
        if retry
            .initialize_client(
                &accepted,
                Direction::Render,
                StreamMode::PollingExclusive {
                    period_hns: aligned,
                    buffer_duration_hns: (aligned * 4).max(400_000),
                },
                None,
            )
            .is_ok()
        {
            client = retry;
        } else {
            drop(retry);
            let mut retry2 = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
            retry2
                .initialize_client(
                    &accepted,
                    Direction::Render,
                    StreamMode::PollingExclusive {
                        period_hns: aligned,
                        buffer_duration_hns: aligned,
                    },
                    None,
                )
                .map_err(|e| format!("{e:?}"))?;
            client = retry2;
        }
    }
    let buffer_frames = client.get_buffer_size().map_err(|e| format!("{e:?}"))? as usize;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?;
    fill_initial_silence(&render, buffer_frames, &accepted)?;
    client.start_stream().map_err(|e| format!("{e:?}"))?;
    let block_align = accepted.get_blockalign() as usize;
    Ok((
        client,
        None,
        render,
        (buffer_frames / 4).max(1),
        buffer_frames.max(1),
        block_align,
        out_fmt,
    ))
}

/// Shared is event driven with polling as a fallback. The buffer is sized in
/// tens of milliseconds: a one-period buffer plus `sleep` pacing is what makes
/// a polling stream break up under scheduler jitter.
fn init_shared(
    client: &mut AudioClient,
    fmt: &WaveFormat,
    events: bool,
    autoconvert: bool,
    buffer_hns: i64,
) -> Result<Option<Handle>, String> {
    let stream = if events {
        StreamMode::EventsShared { autoconvert, buffer_duration_hns: buffer_hns }
    } else {
        StreamMode::PollingShared { autoconvert, buffer_duration_hns: buffer_hns }
    };
    client
        .initialize_client(fmt, Direction::Render, stream, None)
        .map_err(|e| format!("{e:?}"))?;
    if events {
        Ok(Some(client.set_get_eventhandle().map_err(|e| format!("{e:?}"))?))
    } else {
        Ok(None)
    }
}

fn try_shared_stream(
    device: &Device,
    fmt: &WaveFormat,
    events: bool,
    autoconvert: bool,
    buffer_hns: i64,
    prime_with_audio: bool,
) -> Result<(AudioClient, Option<Handle>, AudioRenderClient), String> {
    let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    let event = init_shared(&mut client, fmt, events, autoconvert, buffer_hns)?;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?;
    if !prime_with_audio {
        client.start_stream().map_err(|e| format!("{e:?}"))?;
    }
    Ok((client, event, render))
}

impl Drop for WasapiSink {
    fn drop(&mut self) {
        self.close();
        self.default_device_events.take();
        if self.com_initialized {
            // The sink is constructed and dropped on the same output thread.
            unsafe { wasapi::deinitialize() };
        }
    }
}

pub(crate) fn output_device_list() -> Result<crate::OutputDeviceList, String> {
    initialize_mta().ok().map_err(|err| err.to_string())?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { wasapi::deinitialize() }; }
    }
    let _apartment = Apartment;
    let enumerator = DeviceEnumerator::new().map_err(|err| err.to_string())?;
    let devices = enumerator.get_device_collection(Direction::Render).map_err(|err| err.to_string())?;
    let default_id = enumerator.get_default_device(Direction::Render)
        .and_then(|device| device.get_id()).ok();
    let devices = devices.into_iter().filter_map(|device| {
        let device = device.ok()?;
        let id = device.get_id().ok()?;
        let name = device.get_friendlyname().unwrap_or_else(|_| id.clone());
        Some(crate::OutputDevice { id, name })
    }).collect();
    Ok(crate::OutputDeviceList { devices, default_id })
}

pub(crate) fn probe_exclusive_24bit(
    prefs: &crate::OutputPreferences,
    rate: u32,
    channels: u16,
) -> bool {
    if prefs.mode != OutputMode::Exclusive {
        return false;
    }
    if initialize_mta().ok().is_err() {
        return false;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { wasapi::deinitialize() };
        }
    }
    let _guard = Guard;
    let Ok(enumerator) = DeviceEnumerator::new() else { return false };
    let device = match prefs.device_id.as_deref() {
        Some(id) => enumerator.get_device(id).ok(),
        None => enumerator.get_default_device(Direction::Render).ok(),
    };
    let Some(device) = device else { return false };
    let Ok(client) = device.get_iaudioclient() else { return false };
    let ch = channels.max(1) as usize;
    let r = rate as usize;
    let i24 = WaveFormat::new(24, 24, SampleType::Int, r, ch, None);
    let i32_fmt = WaveFormat::new(32, 32, SampleType::Int, r, ch, None);
    let i24_32 = WaveFormat::new(32, 24, SampleType::Int, r, ch, None);
    client.is_supported_exclusive_with_quirks(&i24).is_ok()
        || client.is_supported_exclusive_with_quirks(&i32_fmt).is_ok()
        || client.is_supported_exclusive_with_quirks(&i24_32).is_ok()
}

impl Sink for WasapiSink {
    fn configure(&mut self, preferences: &crate::OutputPreferences) {
        self.preferences = preferences.clone();
        if preferences.device_id.is_some() {
            self.default_device_events.take();
        }
    }

    fn route(&self) -> crate::OutputRoute {
        self.route.clone()
    }

    fn take_error(&mut self) -> Option<String> { self.error.take() }

    fn take_route_change(&mut self) -> bool {
        self.default_device_events.as_ref().is_some_and(|events| {
            events.pending.swap(false, Ordering::AcqRel)
        })
    }

    fn can_reconnect(&self) -> bool { self.preferences.device_id.is_none() }

    fn open(&mut self, spec: &AudioSpec) -> Result<(), String> {
        self.close();
        self.error = None;
        self.route = crate::OutputRoute::default();
        if !self.com_initialized {
            initialize_mta().ok().map_err(|err| err.to_string())?;
            self.com_initialized = true;
        }
        let enumerator = DeviceEnumerator::new().map_err(|err| err.to_string())?;
        let device = if let Some(id) = self.preferences.device_id.as_deref() {
            let selected = enumerator.get_device(id)
                .map_err(|error| format!("Selected device unavailable ({error})"))?;
            if !matches!(selected.get_state(), Ok(wasapi::DeviceState::Active)) {
                return Err("Selected device is disconnected or disabled".into());
            }
            selected
        } else {
            if self.default_device_events.is_none() {
                self.default_device_events = DefaultDeviceEvents::register(&enumerator);
            }
            // Clear earlier notifications before querying the endpoint, so
            // one arriving during a reopen still gets handled afterwards.
            if let Some(events) = &self.default_device_events {
                events.pending.swap(false, Ordering::AcqRel);
            }
            enumerator.get_default_device(Direction::Render).map_err(|err| err.to_string())?
        };
        self.route.endpoint = device.get_friendlyname().ok().map(Into::into);
        self.channels = spec.channels.max(1) as usize;
        self.src_rate = spec.sample_rate.max(8000);
        self.src_bits = if spec.bit_depth == 0 { 32 } else { spec.bit_depth.max(8) };

        if self.preferences.mode == OutputMode::Exclusive {
            let mut last_error = None;
            for (fmt, requested) in
                exclusive_candidates(self.src_rate as usize, self.channels, self.src_bits)
            {
                if (self.raw_passthrough && !requested.carries_dop())
                    || (self.preferences.requires_exclusive() && requested.bits() < spec.bit_depth) {
                    continue;
                }
                let (client, event, render, period_frames, buffer_frames, block_align, out_fmt) =
                    match try_exclusive(&device, &fmt) {
                        Ok(stream) => stream,
                        Err(error) => {
                            last_error = Some(error);
                            continue;
                        }
                    };
                if (self.raw_passthrough && !out_fmt.carries_dop())
                    || (self.preferences.requires_exclusive() && out_fmt.bits() < spec.bit_depth) {
                    let _ = client.stop_stream();
                    continue;
                }
                self.client = Some(client);
                self.running = true;
                self.event = event;
                self.render = Some(render);
                self.mode = OutputMode::Exclusive;
                self.out_fmt = out_fmt;
                self.out_rate = self.src_rate;
                self.resampled = false;
                self.resampler = None;
                self.period_frames = period_frames.max(1);
                self.buffer_frames = buffer_frames.max(1);
                self.block_align = block_align.max(self.channels * out_fmt.bytes_per_sample());
                self.needs_prefill = false;
                self.silent_periods = 0;
                // Pre-reserve scratch & encode buffers so the realtime DMA loop never allocates.
                let reserve_frames = self.buffer_frames.max(self.period_frames);
                if self.out_scratch.capacity() < reserve_frames * self.channels {
                    self.out_scratch.reserve(reserve_frames * self.channels - self.out_scratch.len());
                }
                let reserve_bytes = reserve_frames * self.block_align;
                if self.encode_buf.capacity() < reserve_bytes {
                    self.encode_buf.reserve(reserve_bytes - self.encode_buf.len());
                }
                self.arm_fade_in();
                eprintln!(
                    "[forma-audio] exclusive fmt={out_fmt:?} bits={} rate={} period_frames={} buffer_frames={} timing={}",
                    out_fmt.bits(),
                    self.src_rate,
                    self.period_frames,
                    self.buffer_frames,
                    if self.event.is_some() { "event" } else { "polling" }
                );
                return Ok(());
            }
            self.route.exclusive_error = Some(last_error.unwrap_or_else(|| "No compatible PCM format".into()).into());
        }

        if self.raw_passthrough {
            return Err(crate::sink::DOP_OUTPUT_ERROR.into());
        }
        if self.preferences.requires_exclusive() {
            return Err(crate::sink::STRICT_OUTPUT_ERROR.into());
        }
        self.open_shared(&device)
    }

    fn set_raw_passthrough(&mut self, raw: bool) {
        self.raw_passthrough = raw;
        if raw {
            self.fade_in_remaining = 0;
            self.fade_in_total = 0;
        }
    }

    fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize {
        if self.client.is_none() || self.render.is_none() {
            return 0;
        }
        // A fresh Sinc stream starts after its first real packet. A stopped
        // endpoint cannot signal an event to request that packet.
        let priming = self.resampled && !self.running && self.last_write.is_none();
        if !priming && let Some(event) = &self.event {
            if let Err(error) = event.wait_for_event(100) {
                if matches!(error, wasapi::WasapiError::EventTimeout) {
                    self.event_timeouts = self.event_timeouts.saturating_add(1);
                    if self.event_timeouts >= 4 {
                        self.error = Some("WASAPI output stopped responding".into());
                    }
                } else {
                    self.error = Some(error.to_string());
                }
                return 0;
            }
            self.event_timeouts = 0;
        }
        // In exclusive event mode the buffer is one period and the padding query is
        // unavailable, so a full period is the correct write size. Polling mode may
        // briefly see no space; wait instead of spinning the engine's underrun path.
        let want = if self.mode == OutputMode::Exclusive && self.event.is_some() {
            self.period_frames
        } else {
            let deadline = Instant::now() + Duration::from_millis(5);
            let mut available = self.available_space();
            let mut budget = self.write_budget(available, frames);
            while budget == 0 && self.error.is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
                available = self.available_space();
                budget = self.write_budget(available, frames);
            }
            budget
        };
        if want == 0 {
            return 0;
        }

        let ch = self.channels;
        let got = if let Some(rs) = self.resampler.as_mut() {
            let got = pull_resampled(rs, ring, &mut self.in_scratch, &mut self.out_scratch, want, ch);
            if let Some(error) = rs.error.take() {
                self.error = Some(error);
                return 0;
            }
            got
        } else {
            pull_direct(ring, &mut self.out_scratch, want, ch)
        };
        let exclusive_event = self.mode == OutputMode::Exclusive && self.event.is_some();
        if got == 0 {
            if priming && ring.final_frame().is_none() {
                std::thread::sleep(Duration::from_millis(1));
            }
            if exclusive_event {
                // Exclusive event-driven DMA expects one full period packet on
                // every wake; skipping the write replays stale hardware audio.
                // Write explicit zero PCM bytes (no SILENT flag) to avoid Realtek
                // mute-gate pops, and do NOT refresh `last_write` so `is_drained`
                // can still detect end-of-track cleanly.
                let bytes = want * self.block_align;
                self.encode_buf.clear();
                self.encode_buf.resize(bytes, 0);
                if let Some(render) = self.render.as_ref()
                    && let Err(error) = render.write_to_device(&self.encode_buf, None)
                {
                    self.error = Some(error.to_string());
                } else {
                    self.silent_periods = self.silent_periods.saturating_add(1);
                    self.arm_fade_in();
                }
            }
            return 0;
        }

        self.silent_periods = 0;
        let samples = &mut self.out_scratch[..got * ch];
        if !self.raw_passthrough {
            self.volume.apply(samples, ch, self.out_rate, gain);
            if self.fade_in_remaining > 0 {
                apply_fade_in(samples, ch, self.fade_in_total, &mut self.fade_in_remaining);
            }
        }
        let submitted = if exclusive_event {
            // An exclusive event-driven render packet must fill one device period.
            // On a partial underrun, taper the tail to zero smoothly instead of
            // introducing a full-scale step click, then fade back in next period.
            if got < want {
                if !self.raw_passthrough {
                    apply_fade_out_tail(&mut self.out_scratch[..got * ch], ch, 32);
                }
                self.out_scratch[got * ch..want * ch].fill(0.0);
                self.arm_fade_in();
            }
            want
        } else {
            got
        };
        encode_into(
            self.out_fmt,
            self.src_bits,
            &mut self.noise,
            &self.out_scratch[..submitted * ch],
            &mut self.encode_buf,
        );
        if let Some(render) = self.render.as_ref()
            && let Err(error) = render.write_to_device(&self.encode_buf, None)
        {
            self.error = Some(error.to_string());
            return 0;
        }
        if priming {
            if let Err(error) = self.client.as_ref().unwrap().start_stream() {
                self.error = Some(error.to_string());
                return 0;
            }
            self.running = true;
        }
        self.last_write = Some(Instant::now());
        if self.event.is_none() {
            let period_secs = self.period_frames.max(1) as f64 / self.out_rate.max(8000) as f64;
            std::thread::sleep(Duration::from_secs_f64((period_secs * 0.25).clamp(0.001, 0.005)));
        }
        got
    }

    fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        if self.client.is_none() {
            return Ok(());
        }
        if self.running == !paused {
            return Ok(());
        }
        if !paused && self.resampled && self.last_write.is_none() {
            // A new stream or seek has no queued audio. The first pump
            // primes it. Regular pause/resume retains and restarts padding.
            return Ok(());
        }
        if paused {
            if let Some(client) = &self.client {
                client.stop_stream().map_err(|error| error.to_string())?;
            }
            self.arm_fade_in();
        } else {
            // After a reset in exclusive mode, pre-fill the hardware DMA buffer
            // with explicit zero PCM BEFORE calling start_stream() so DMA never
            // reads uninitialized hardware ring memory.
            self.prefill_exclusive_silence()?;
            if let Some(client) = &self.client {
                client.start_stream().map_err(|error| error.to_string())?;
            }
            self.last_write = self.last_write.map(|_| Instant::now());
            self.silent_periods = 0;
            self.event_timeouts = 0;
            self.arm_fade_in();
        }
        self.running = !paused;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        self.set_paused(true)?;
        if let Some(client) = &self.client {
            client.reset_stream().map_err(|error| error.to_string())?;
            if let Some(resampler) = &mut self.resampler {
                resampler.reset();
            }
            self.last_write = None;
            self.silent_periods = 0;
            self.event_timeouts = 0;
            self.needs_prefill = self.mode == OutputMode::Exclusive;
            self.arm_fade_in();
        }
        // Leave `self.running = false` so the engine can wait for decoded audio to
        // refill the ring before `set_paused(false)` prefills silence and restarts DMA.
        Ok(())
    }

    fn queued_frames(&self) -> Option<u32> {
        if self.mode == OutputMode::Exclusive && self.event.is_some() {
            return None;
        }
        self.client.as_ref()?.get_current_padding().ok()
    }

    fn is_drained(&self) -> bool {
        if self.resampler.as_ref().is_some_and(|r| !r.drained()) {
            return false;
        }
        let Some(client) = &self.client else { return true };
        let exclusive_event = self.mode == OutputMode::Exclusive && self.event.is_some();
        if exclusive_event && self.silent_periods >= 2 {
            return true;
        }
        let Some(last_write) = self.last_write else { return true };
        if !exclusive_event && let Ok(padding) = client.get_current_padding() {
            return padding == 0;
        }
        let periods = if exclusive_event { 2 } else { 4 };
        last_write.elapsed() >= Duration::from_secs_f64(
            self.period_frames as f64 * f64::from(periods) / f64::from(self.out_rate.max(1)),
        )
    }

    fn mode(&self) -> OutputMode {
        self.mode
    }

    fn info(&self) -> OutputInfo {
        OutputInfo {
            out_rate: self.out_rate,
            out_bits: self.out_fmt.bits(),
            resampled: self.resampled,
        }
    }

    fn close(&mut self) {
        self.volume = Default::default();
        self.event_timeouts = 0;
        self.last_write = None;
        self.silent_periods = 0;
        self.needs_prefill = false;
        self.fade_in_remaining = 0;
        self.running = false;
        if let Some(client) = self.client.take() {
            let _ = client.stop_stream();
        }
        self.render = None;
        self.event = None;
        self.resampler = None;
        self.resampled = false;
    }
}

impl WasapiSink {
    fn sinc_lead(&self) -> usize {
        // Keep two periods of margin after the next device tick without
        // adding the entire shared endpoint buffer to control latency.
        self.period_frames.saturating_mul(3).min(self.buffer_frames)
    }

    fn write_budget(&self, available: usize, hint: usize) -> usize {
        if !self.resampled {
            return available.min(hint.max(64));
        }
        // Both counts are in the negotiated output format. A delayed or
        // coalesced event must be able to replenish more than one period.
        let queued = self.buffer_frames.saturating_sub(available);
        self.sinc_lead().saturating_sub(queued).min(available)
    }

    fn available_space(&mut self) -> usize {
        let Some(client) = &self.client else { return 0; };
        match client.get_available_space_in_frames() {
            Ok(frames) => frames as usize,
            Err(error) => {
                self.error = Some(error.to_string());
                0
            }
        }
    }

    fn open_shared(&mut self, device: &Device) -> Result<(), String> {
        let client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
        let mix = client.get_mixformat().ok();
        self.route.mix_format = mix.as_ref().map(|format| (format.get_samplespersec(), format.get_validbitspersample()));
        // App-side resampling is opt-in; the default lets WASAPI convert, which
        // is the path that has been reliable on this machine.
        let app_resample = self.preferences.app_resample || std::env::var("FORMA_APP_RESAMPLE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let mix_ok = app_resample
            && mix.as_ref().is_some_and(|m| {
                m.get_subformat().ok() == Some(SampleType::Float)
                    && m.get_bitspersample() == 32
                    && m.get_nchannels() as usize == self.channels
            });
        let (mut fmt, mut out_rate, mut resample) = if let Some(m) = mix.as_ref().filter(|_| mix_ok) {
            (m.clone(), m.get_samplespersec(), m.get_samplespersec() != self.src_rate)
        } else {
            // Let WASAPI convert; the sink still writes source-rate frames, so
            // it must not be treated as an app-side resampler.
            (
                WaveFormat::new(
                    32,
                    32,
                    SampleType::Float,
                    self.src_rate as usize,
                    self.channels,
                    None,
                ),
                self.src_rate,
                false,
            )
        };
        // Default: source f32 + AUTOCONVERTPCM. With FORMA_APP_RESAMPLE=1 and a
        // usable mix format, the sink fills the mix rate itself instead.
        let mut autoconvert = !mix_ok;
        let events = std::env::var("FORMA_SHARED_EVENTS")
            .map(|v| v != "0")
            .unwrap_or(true);
        let buffer_ms: i64 = std::env::var("FORMA_SHARED_BUFFER_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100)
            .max(10);
        let buffer_hns = buffer_ms * 10_000;
        let mut resampler = None;
        if resample {
            match StreamResampler::new(self.src_rate, out_rate, self.channels) {
                Ok(rs) => resampler = Some(rs),
                Err(_) => {
                    // Keep audio flowing through the OS converter if rubato
                    // cannot be built for this device format.
                    resample = false;
                    out_rate = self.src_rate;
                    fmt = WaveFormat::new(
                        32,
                        32,
                        SampleType::Float,
                        self.src_rate as usize,
                        self.channels,
                        None,
                    );
                    autoconvert = true;
                }
            }
        }

        drop(client);
        let opened = if events {
            try_shared_stream(device, &fmt, true, autoconvert, buffer_hns, resample).ok()
        } else {
            None
        };
        let (client, event, render) = match opened {
            Some(open) => open,
            None => try_shared_stream(device, &fmt, false, autoconvert, buffer_hns, resample)?,
        };
        if resample {
            self.buffer_frames = client.get_buffer_size().map_err(|e| e.to_string())? as usize;
            if self.buffer_frames == 0 {
                return Err("WASAPI reported an empty Sinc buffer".into());
            }
            let period_hns = client.get_device_period().ok().map(|(default, _)| default);
            self.period_frames = shared_period(out_rate, period_hns).min(self.buffer_frames);
        } else {
            self.period_frames = (out_rate as usize / 100).max(64);
            self.buffer_frames = self.period_frames;
        }
        self.client = Some(client);
        self.running = !resample;
        self.render = Some(render);
        self.event = event;
        self.mode = OutputMode::Shared;
        self.out_fmt = OutFormat::F32;
        self.out_rate = out_rate;
        self.resampled = resample;
        self.resampler = resampler;
        self.block_align = self.channels * 4;
        let reserve = if resample { self.sinc_lead() } else { self.period_frames };
        if let Some(filter) = &mut self.resampler {
            self.in_scratch.resize(filter.input_chunk() * self.channels, 0.);
            filter.reserve_output(reserve);
        }
        self.out_scratch.resize(reserve * self.channels, 0.);
        self.encode_buf.clear();
        self.encode_buf.reserve(reserve * self.block_align);
        self.needs_prefill = false;
        self.silent_periods = 0;
        self.arm_fade_in();
        eprintln!(
            "[forma-audio] shared out_rate={out_rate} src_rate={} resampled={resample} autoconvert={autoconvert} timing={} buffer_ms={buffer_ms}",
            self.src_rate,
            if self.event.is_some() { "event" } else { "polling" }
        );
        Ok(())
    }
}

fn shared_period(out_rate: u32, period_hns: Option<i64>) -> usize {
    let hns = period_hns.filter(|&value| value > 0).unwrap_or(100_000) as u64;
    hns.saturating_mul(u64::from(out_rate)).div_ceil(10_000_000).max(1) as usize
}

fn pull_direct(ring: &SharedRing, buf: &mut Vec<f32>, frames: usize, channels: usize) -> usize {
    let need = frames * channels;
    if buf.len() < need {
        buf.resize(need, 0.0);
    }
    ring.pop_try(&mut buf[..need]) / channels
}

fn pull_resampled(
    resampler: &mut StreamResampler,
    ring: &SharedRing,
    in_scratch: &mut Vec<f32>,
    out_scratch: &mut Vec<f32>,
    frames: usize,
    channels: usize,
) -> usize {
    let need = frames * channels;
    if out_scratch.len() < need {
        out_scratch.resize(need, 0.0);
    }
    while resampler.output_frames() < frames && resampler.error.is_none() {
        let want_in = resampler.input_chunk() * channels;
        if in_scratch.len() < want_in {
            in_scratch.resize(want_in, 0.0);
        }
        let n = ring.pop_try(&mut in_scratch[..want_in]);
        if n >= channels {
            let usable = n - n % channels;
            resampler.push(&in_scratch[..usable]);
        } else {
            // A network stall or lock contention must not inject zeroes
            // into the filter history. Never sleep through a device period.
            if ring.final_frame().is_some() && ring.len() == 0 {
                resampler.finish();
            }
            break;
        }
    }
    resampler.take_into(frames, out_scratch)
}

struct StreamResampler {
    inner: Async<f32>,
    channels: usize,
    chunk: usize,
    pending: Vec<f32>,
    out_fifo: VecDeque<f32>,
    out_buf: Vec<f32>,
    out_max: usize,
    discard: usize,
    input_frames: u64,
    delivered: u64,
    finished: bool,
    error: Option<String>,
}

impl StreamResampler {
    fn new(src_rate: u32, dst_rate: u32, channels: usize) -> Result<Self, String> {
        let ratio = dst_rate as f64 / src_rate as f64;
        // The transition band is defined in Hz at the lower of the two
        // rates. A fixed tap count aliases high-rate recordings into the
        // music band when the endpoint runs at 44.1 or 48 kHz.
        const BASE: usize = 320;
        let taps = (((BASE as f64 / ratio.min(1.)).ceil() as usize).min(2048) + 7) & !7;
        let chunk = taps;
        let window = WindowFunction::BlackmanHarris2;
        let params = SincInterpolationParameters::new(taps, window)
            .f_cutoff(rubato::calculate_cutoff(BASE, window));
        let inner = Async::<f32>::new_sinc(
            ratio,
            1.0,
            &params,
            chunk,
            channels,
            FixedAsync::Input,
        )
        .map_err(|e| format!("{e:?}"))?;
        let out_max = inner.output_frames_max();
        let discard = inner.output_delay();
        Ok(Self {
            inner,
            channels,
            chunk,
            pending: Vec::with_capacity(chunk * channels),
            out_fifo: VecDeque::new(),
            out_buf: vec![0.0; out_max * channels],
            out_max,
            discard,
            input_frames: 0,
            delivered: 0,
            finished: false,
            error: None,
        })
    }

    fn input_chunk(&self) -> usize {
        self.chunk
    }

    fn reserve_output(&mut self, packet_frames: usize) {
        // The last input chunk can leave a partial packet and the filter
        // needs room for up to three extra blocks while flushing its tail.
        self.out_fifo.reserve((packet_frames + 3 * self.out_max) * self.channels);
    }

    fn output_frames(&self) -> usize {
        self.out_fifo.len() / self.channels
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.pending.clear();
        self.out_fifo.clear();
        self.discard = self.inner.output_delay();
        self.input_frames = 0;
        self.delivered = 0;
        self.finished = false;
        self.error = None;
    }

    fn drained(&self) -> bool {
        (self.input_frames == 0 || self.finished) && self.out_fifo.is_empty()
    }

    fn push(&mut self, mut frames: &[f32]) {
        debug_assert_eq!(frames.len() % self.channels, 0);
        if self.finished {
            self.reset();
        }
        self.input_frames += (frames.len() / self.channels) as u64;
        let chunk_samples = self.chunk * self.channels;
        while !frames.is_empty() {
            let count = (chunk_samples - self.pending.len()).min(frames.len());
            self.pending.extend_from_slice(&frames[..count]);
            frames = &frames[count..];
            if self.pending.len() == chunk_samples {
                self.process_block();
            }
        }
    }

    fn process_block(&mut self) {
        let input = InterleavedSlice::new(&self.pending, self.channels, self.chunk)
            .expect("fixed input block");
        let mut output = InterleavedSlice::new_mut(&mut self.out_buf, self.channels, self.out_max)
            .expect("preallocated output block");
        let written = match self.inner.process_into_buffer(&input, &mut output, None) {
            Ok((_, produced)) => produced,
            Err(error) => {
                self.error = Some(format!("Sinc resampling failed: {error}"));
                self.pending.clear();
                return;
            }
        };
        let skip = written.min(self.discard);
        self.discard -= skip;
        self.out_fifo.extend(self.out_buf[skip * self.channels..written * self.channels].iter().copied());
        self.pending.clear();
    }

    fn finish(&mut self) {
        if self.finished { return; }
        self.finished = true;
        // Account for the filter's group delay once per continuous stream,
        // including partial final blocks. Never round individual packets.
        let target = (self.input_frames as f64 * self.inner.resample_ratio()).round() as u64;
        let remaining = target.saturating_sub(self.delivered) as usize;
        // The filter fits within one input block. Bound padding
        // even if the backend unexpectedly produces nothing.
        for _ in 0..3 {
            if self.output_frames() >= remaining || self.error.is_some() { break; }
            self.pending.resize(self.chunk * self.channels, 0.);
            self.process_block();
        }
        self.pending.clear();
        if self.output_frames() < remaining && self.error.is_none() {
            self.error = Some("Sinc filter failed to flush the final frames".into());
        }
        self.out_fifo.truncate(remaining * self.channels);
    }

    fn take_into(&mut self, frames: usize, out: &mut [f32]) -> usize {
        let n = frames.min(self.output_frames());
        self.delivered += n as u64;
        let samples = n * self.channels;
        for (dst, src) in out[..samples].iter_mut().zip(self.out_fifo.drain(..samples)) {
            *dst = src;
        }
        n
    }
}

fn apply_fade_in(samples: &mut [f32], channels: usize, total_frames: usize, remaining: &mut usize) {
    let ch = channels.max(1);
    let total = total_frames.max(1);
    let avail = samples.len() / ch;
    let count = (*remaining).min(avail);
    let already_done = total.saturating_sub(*remaining);
    for frame in 0..count {
        let t = (already_done + frame + 1) as f32 / total as f32;
        // Raised-cosine ramp avoids harmonic clicks at ramp endpoints.
        let gain = 0.5 - 0.5 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).cos();
        let base = frame * ch;
        for c in 0..ch {
            samples[base + c] *= gain;
        }
    }
    *remaining = remaining.saturating_sub(count);
}

fn apply_fade_out_tail(samples: &mut [f32], channels: usize, max_frames: usize) {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let count = frames.min(max_frames.max(1));
    let start = frames - count;
    for i in 0..count {
        let t = (count - 1 - i) as f32 / count as f32;
        let gain = 0.5 - 0.5 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).cos();
        let base = (start + i) * ch;
        for c in 0..ch {
            samples[base + c] *= gain;
        }
    }
}

#[inline]
fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn encode_into(
    fmt: OutFormat,
    src_bits: u16,
    noise: &mut u32,
    samples: &[f32],
    out: &mut Vec<u8>,
) {
    out.clear();
    let need = samples.len() * fmt.bytes_per_sample();
    if out.capacity() < need {
        out.reserve(need);
    }
    match fmt {
        OutFormat::F32 => {
            for &sample in samples {
                out.extend_from_slice(&sanitize_sample(sample).to_le_bytes());
            }
        }
        OutFormat::I16 => {
            for &sample in samples {
                let q = quantize(sample, 32768.0, 32767, 16, src_bits, noise);
                out.extend_from_slice(&(q as i16).to_le_bytes());
            }
        }
        OutFormat::I32 => {
            for &sample in samples {
                let q = quantize_i32(sample, src_bits);
                out.extend_from_slice(&q.to_le_bytes());
            }
        }
        OutFormat::I24In32 => {
            // WAVEFORMATEXTENSIBLE puts the 24 valid bits in the high bits.
            for &sample in samples {
                let q = quantize(sample, 8388608.0, 8388607, 24, src_bits, noise);
                out.extend_from_slice(&q.wrapping_shl(8).to_le_bytes());
            }
        }
        OutFormat::I24 => {
            for &sample in samples {
                let q = quantize(sample, 8388608.0, 8388607, 24, src_bits, noise);
                out.extend_from_slice(&q.to_le_bytes()[..3]);
            }
        }
    }
}

#[cfg(test)]
fn encode(fmt: OutFormat, src_bits: u16, noise: &mut u32, samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * fmt.bytes_per_sample());
    encode_into(fmt, src_bits, noise, samples, &mut out);
    out
}

/// 32-bit signed integer quantization: preserves exact 24-bit sources (including
/// DoP markers in bits 31..24) and maps full-precision f32 sources cleanly.
fn quantize_i32(sample: f32, src_bits: u16) -> i32 {
    let clean = sanitize_sample(sample);
    if src_bits <= 24 {
        let q = (f64::from(clean) * 8_388_608.0).round() as i64;
        (q.clamp(-8_388_608, 8_388_607) as i32).wrapping_shl(8)
    } else {
        let q = (f64::from(clean) * 2_147_483_648.0).round() as i64;
        q.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}

/// Shrinking the depth is the only case that gets TPDF dither; an equal or
/// wider output must stay exactly reconstructible for the bit-perfect path.
fn quantize(
    sample: f32,
    scale: f32,
    max: i32,
    out_bits: u16,
    src_bits: u16,
    noise: &mut u32,
) -> i32 {
    let mut x = sanitize_sample(sample) * scale;
    if src_bits > out_bits {
        let a = next_noise(noise) as f32 / u32::MAX as f32;
        let b = next_noise(noise) as f32 / u32::MAX as f32;
        x += a - b;
    }
    (x.round() as i32).clamp(-max - 1, max)
}

fn next_noise(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

#[link(name = "avrt")]
unsafe extern "system" {
    fn AvSetMmThreadCharacteristicsW(task_name: *const u16, task_index: *mut u32) -> *mut c_void;
    fn AvRevertMmThreadCharacteristics(handle: *mut c_void) -> i32;
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}

/// MMCSS "Pro Audio" plus 1 ms timer resolution; both are reverted on drop.
/// The timer period matters for the polling-exclusive fallback, where output
/// pacing is a `sleep` rather than an event wait.
pub struct ProAudio {
    handle: *mut c_void,
    timer: bool,
}

pub fn enter_pro_audio() -> ProAudio {
    let timer = unsafe { timeBeginPeriod(1) } == 0;
    let name: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
    let mut index = 0u32;
    let handle = unsafe { AvSetMmThreadCharacteristicsW(name.as_ptr(), &mut index) };
    ProAudio { handle, timer }
}

impl Drop for ProAudio {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                AvRevertMmThreadCharacteristics(self.handle);
            }
        }
        if self.timer {
            unsafe {
                timeEndPeriod(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    mod resampled_playback;

    #[test]
    fn pcm16_roundtrips_exactly() {
        let mut noise = 0x1234_5678;
        for v in [-32768i32, -20000, -1, 0, 1, 20000, 32767] {
            let f = v as f32 / 32768.0;
            assert_eq!(quantize(f, 32768.0, 32767, 16, 16, &mut noise), v);
        }
    }

    #[test]
    fn pcm24_roundtrips_exactly() {
        let mut noise = 0x1234_5678;
        for v in [-8388608i32, -1, 0, 1, 8388607] {
            let f = v as f32 / 8388608.0;
            assert_eq!(quantize(f, 8388608.0, 8388607, 24, 24, &mut noise), v);
        }
    }

    #[test]
    fn dop_containers_preserve_both_marker_bytes_and_the_dsd_payload() {
        let samples = [crate::dsd::pack_dop_sample(0xb13f, 0x05), crate::dsd::pack_dop_sample(0x62ae, 0xfa)];
        assert!(!OutFormat::I16.carries_dop() && !OutFormat::F32.carries_dop());
        for fmt in [OutFormat::I24, OutFormat::I24In32, OutFormat::I32] {
            assert!(fmt.carries_dop());
            let bytes = encode(fmt, 24, &mut 1, &samples);
            let words: Vec<_> = bytes.chunks_exact(fmt.bytes_per_sample())
                .map(|word| &word[word.len() - 3..]).collect();
            assert_eq!(words, [[0x3f, 0xb1, 0x05], [0xae, 0x62, 0xfa]]);
        }
    }

    #[test]
    fn pcm24_in_32_is_left_justified() {
        let mut noise = 1u32;
        let samples = [-0.5f32, 0.0, 0.25];
        let bytes = encode(OutFormat::I24In32, 24, &mut noise, &samples);
        for (i, chunk) in bytes.chunks_exact(4).enumerate() {
            let stored = i32::from_le_bytes(chunk.try_into().unwrap());
            let exact = quantize(samples[i], 8388608.0, 8388607, 24, 24, &mut noise);
            assert_eq!(stored, exact << 8);
        }
    }

    #[test]
    fn non_finite_samples_are_sanitized_across_all_formats() {
        let mut noise = 0x55AA_1234;
        let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 3.5, -3.5];
        for fmt in [OutFormat::F32, OutFormat::I32, OutFormat::I24In32, OutFormat::I24, OutFormat::I16] {
            let bytes = encode(fmt, 24, &mut noise, &bad);
            assert_eq!(bytes.len(), bad.len() * fmt.bytes_per_sample());
            if fmt == OutFormat::F32 {
                let decoded: Vec<f32> = bytes
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                assert_eq!(decoded, vec![0.0, 0.0, 0.0, 1.0, -1.0]);
            }
        }
    }

    #[test]
    fn exclusive_candidates_avoid_realtek_24in32_before_i24_and_i32() {
        for bits in [16u16, 24, 32] {
            let order: Vec<OutFormat> = exclusive_candidates(44100, 2, bits)
                .into_iter()
                .map(|(_, f)| f)
                .collect();
            let pos = |target| order.iter().position(|&f| f == target).unwrap();
            assert!(pos(OutFormat::I24) < pos(OutFormat::I24In32), "bits={bits}: {order:?}");
            assert!(pos(OutFormat::I32) < pos(OutFormat::I24In32), "bits={bits}: {order:?}");
            if bits <= 16 {
                assert_eq!(order[0], OutFormat::I16);
            }
        }
    }

    #[test]
    fn fade_ramps_smooth_edges_without_overshoot() {
        let mut buf = vec![1.0f32; 20 * 2];
        let mut rem = 8usize;
        apply_fade_in(&mut buf, 2, 8, &mut rem);
        assert_eq!(rem, 0);
        assert!(buf[0] > 0.0 && buf[0] < 0.15);
        assert!((buf[14] - 1.0).abs() < 1e-5);
        assert_eq!(buf[20], 1.0);

        apply_fade_out_tail(&mut buf, 2, 8);
        assert!((buf[buf.len() - 1]).abs() < 1e-5);
        assert!((buf[buf.len() - 2]).abs() < 1e-5);
    }

    #[test]
    fn wave_format_wire_validation_roundtrips() {
        for (wf, expected) in [
            (WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None), OutFormat::F32),
            (WaveFormat::new(32, 32, SampleType::Int, 48000, 2, None), OutFormat::I32),
            (WaveFormat::new(32, 24, SampleType::Int, 48000, 2, None), OutFormat::I24In32),
            (WaveFormat::new(24, 24, SampleType::Int, 48000, 2, None), OutFormat::I24),
            (WaveFormat::new(16, 16, SampleType::Int, 48000, 2, None), OutFormat::I16),
        ] {
            assert_eq!(OutFormat::from_wave_format(&wf), Some(expected));
        }
    }

    #[test]
    #[ignore = "opens the default audio device briefly"]
    fn exclusive_open_and_close() {
        for rate in [44100, 48000, 96000, 192000] {
            let mut sink = WasapiSink::new();
            let spec = AudioSpec {
                sample_rate: rate,
                channels: 2,
                bit_depth: 24,
                codec: "test".into(),
            };
            sink.open(&spec).unwrap();
            println!(
                "{rate}: mode={:?} events={} info={:?}",
                sink.mode(),
                sink.event.is_some(),
                sink.info()
            );
            assert_eq!(sink.mode(), OutputMode::Exclusive);
            assert_eq!(sink.info().out_rate, rate);
            assert!(!sink.info().resampled);
            sink.close();
        }
    }

    fn write_tone(path: &std::path::Path, rate: u32, secs: f32, freq: f32, amp: f32) {
    use std::io::Write;
    let n = (rate as f32 * secs) as usize;
    let mut data = Vec::with_capacity(n * 4);
    for i in 0..n {
        let v = ((2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * amp
            * 32767.0) as i16;
        data.extend_from_slice(&v.to_le_bytes());
        data.extend_from_slice(&v.to_le_bytes());
    }
    let mut f = std::fs::File::create(path).unwrap();
    let byte_rate = rate * 4;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data.len() as u32).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&rate.to_le_bytes()).unwrap();
    f.write_all(&byte_rate.to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
    f.write_all(&data).unwrap();
}

fn tone_mag(samples: &[f32], rate: f32, freq: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * freq / rate;
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &x in samples {
        let s0 = x + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    ((s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0)).sqrt() / samples.len() as f32
}

#[test]
#[ignore = "plays a 1 kHz tone and records it through application loopback"]
fn engine_loopback_quality() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};

    let path = std::env::temp_dir().join("forma_engine_loopback.wav");
    write_tone(&path, 48000, 2.0, 1000.0, 0.08);

    let started = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let cap_started = started.clone();
    let cap_stop = stop.clone();
    let capture = std::thread::spawn(move || {
        initialize_mta().ok().unwrap();
        let mut client =
            match AudioClient::new_application_loopback_client(std::process::id(), true) {
                Ok(client) => client,
                Err(e) => {
                    eprintln!("loopback client: {e:?}");
                    return;
                }
            };
        let fmt = WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None);
        if let Err(e) = client.initialize_client(
            &fmt,
            Direction::Capture,
            StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 0 },
            None,
        ) {
            eprintln!("loopback init: {e:?}");
            return;
        }
        let event = match client.set_get_eventhandle() {
            Ok(event) => event,
            Err(e) => {
                eprintln!("loopback event: {e:?}");
                return;
            }
        };
        let capture = match client.get_audiocaptureclient() {
            Ok(capture) => capture,
            Err(e) => {
                eprintln!("loopback capture client: {e:?}");
                return;
            }
        };
        if let Err(e) = client.start_stream() {
            eprintln!("loopback start: {e:?}");
            return;
        }
        cap_started.store(true, Ordering::Release);
        let mut queue = VecDeque::<u8>::new();
        let deadline = Instant::now() + Duration::from_millis(2600);
        while Instant::now() < deadline && !cap_stop.load(Ordering::Relaxed) {
            let frames = capture.get_next_packet_size().ok().flatten().unwrap_or(0);
            if frames > 0 {
                queue.reserve(frames as usize * 8);
                let _ = capture.read_from_device_to_deque(&mut queue);
                let take = queue.len() / 4 * 4;
                if take > 0 {
                    let bytes: Vec<u8> = queue.drain(..take).collect();
                    let samples = bytes
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect::<Vec<f32>>();
                    let _ = tx.send(samples);
                }
            }
            let _ = event.wait_for_event(50);
        }
        let _ = client.stop_stream();
    });

    let wait = Instant::now() + Duration::from_secs(2);
    while !started.load(Ordering::Acquire) && Instant::now() < wait {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started.load(Ordering::Acquire), "loopback did not start");

    let engine = crate::Engine::spawn(|| Box::new(WasapiSink::new()));
    engine.command(crate::Command::Play(path));
    std::thread::sleep(Duration::from_millis(2000));
    engine.command(crate::Command::Stop);
    stop.store(true, Ordering::Relaxed);
    let _ = capture.join();

    let raw: Vec<f32> = rx.try_iter().flatten().collect();
    let mono: Vec<f32> = raw.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
    assert!(mono.len() > 48000, "capture too short: {} samples", mono.len());
    let win = 1024;
    let first = mono.iter().position(|s| s.abs() > 0.01).unwrap_or(0);
    let last = mono.iter().rposition(|s| s.abs() > 0.01).unwrap_or(mono.len() - 1);
    let start = (first + win).min(mono.len());
    let end = last.saturating_sub(win).max(start);
    let active = &mono[start..end];
    assert!(
        active.len() > 48000,
        "active too short: {} (first {first}, last {last}, raw {})",
        active.len(),
        mono.len()
    );

    let peak = active.iter().fold(0f32, |peak, &s| peak.max(s.abs()));
    let rms = (active.iter().map(|s| s * s).sum::<f32>() / active.len() as f32).sqrt();
    let mut mags = Vec::new();
    let mut i = 0;
    while i + win <= active.len() {
        mags.push(tone_mag(&active[i..i + win], 48000.0, 1000.0));
        i += 512;
    }
    let mut sorted = mags.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = sorted[sorted.len() / 2];
    let dropouts = mags.iter().filter(|&&m| m < median * 0.4).count();
    let mut run = 0;
    let mut gaps = 0;
    for &s in active {
        if s.abs() < 1e-4 {
            run += 1;
            if run == 48 {
                gaps += 1;
            }
        } else {
            run = 0;
        }
    }
    let clicks = active.windows(2).filter(|w| (w[1] - w[0]).abs() > 0.05).count();
    println!(
        "loopback: peak={peak:.4} rms={rms:.4} tone_median={median:.5} windows={} dropouts={dropouts} gaps={gaps} clicks={clicks}",
        mags.len()
    );
    assert!(peak > 0.02, "captured tone too quiet: {peak}");
    assert!(dropouts == 0, "tone dropouts {dropouts}/{}", mags.len());
    assert!(gaps == 0, "zero gaps {gaps}");
    assert!(clicks <= 2, "clicks {clicks}");
}

#[test]
    #[ignore = "opens the default audio device briefly"]
    fn shared_event_pump() {
        let mut sink = WasapiSink::new();
        let spec = AudioSpec {
            sample_rate: 48000,
            channels: 2,
            bit_depth: 16,
            codec: "test".into(),
        };
        sink.open(&spec).unwrap();
        assert!(sink.event.is_some(), "shared should be event driven");
        let ring = SharedRing::new(48000 * 2);
        ring.push_blocking(&vec![0.0f32; 48000 * 2]);
        let mut total = 0usize;
        for _ in 0..20 {
            total += sink.pump(&ring, 480, 1.0);
        }
        println!("shared event pumped {total} frames");
        assert!(total > 5000, "pumped {total}");
        sink.close();
    }

    #[test]
    #[ignore = "requires an audio device"]
    fn event_alignment_recovery() {
        initialize_mta().ok().unwrap();
        let device = DeviceEnumerator::new()
            .unwrap()
            .get_default_device(Direction::Render)
            .unwrap();
        for (fmt, out) in exclusive_candidates(44100, 2, 24) {
            if !matches!(out, OutFormat::I24In32 | OutFormat::I24 | OutFormat::I16) {
                continue;
            }
            let mut client = device.get_iaudioclient().unwrap();
            if client.is_supported_exclusive_with_quirks(&fmt).is_err() {
                continue;
            }
            let period = client
                .calculate_aligned_period_near(100_000, None, &fmt)
                .unwrap();
            let first = client.initialize_client(
                &fmt,
                Direction::Render,
                StreamMode::EventsExclusive { period_hns: period },
                None,
            );
            println!("{out:?} first={first:?}");
            if first.is_ok() {
                continue;
            }
            match client.get_buffer_size() {
                Ok(n) => {
                    let aligned = ((10_000_000.0 * n as f64 / 44100.0).round() as i64).max(1);
                    println!("{out:?} aligned_frames={n} aligned_hns={aligned}");
                    drop(client);
                    let mut retry = device.get_iaudioclient().unwrap();
                    let second = retry.initialize_client(
                        &fmt,
                        Direction::Render,
                        StreamMode::EventsExclusive { period_hns: aligned },
                        None,
                    );
                    println!("{out:?} second={second:?}");
                }
                Err(e) => println!("{out:?} get_buffer_size err={e:?}"),
            }
        }
    }

    #[test]
    #[ignore = "requires an audio device"]
    fn inventory_matches_the_windows_render_default_without_opening_a_stream() {
        let list = output_device_list().unwrap();
        initialize_mta().ok().unwrap();
        {
            let watcher = OutputDeviceWatch::subscribe();
            assert!(watcher._registration.is_some());
            let devices = DeviceEnumerator::new().unwrap();
            let default = devices.get_default_device(Direction::Render).unwrap();
            let target = list.target(None).expect("render default missing from active list");
            assert_eq!(target.id, default.get_id().unwrap());
            assert_eq!(target.name, default.get_friendlyname().unwrap());
            println!("{} active outputs, Windows default: {}", list.devices.len(), target.name);
        }
        unsafe { wasapi::deinitialize() };
    }

    #[test]
    #[ignore = "requires an audio device"]
    fn device_probe() {
        initialize_mta().ok().unwrap();
        let device = DeviceEnumerator::new()
            .unwrap()
            .get_default_device(Direction::Render)
            .unwrap();
        println!(
            "default: {:?} / {:?}",
            device.get_friendlyname(),
            device.get_interface_friendlyname()
        );
        let client = device.get_iaudioclient().unwrap();
        if let Ok(mix) = client.get_mixformat() {
            println!(
                "mix: {} Hz / {} ch / {} bit / {:?}",
                mix.get_samplespersec(),
                mix.get_nchannels(),
                mix.get_bitspersample(),
                mix.get_subformat().ok()
            );
        }
        for rate in [44100usize, 48000, 96000, 192000] {
            for (fmt, out) in exclusive_candidates(rate, 2, 24) {
                let client = device.get_iaudioclient().unwrap();
                let ok = client.is_supported_exclusive_with_quirks(&fmt).is_ok();
                println!("exclusive {rate} Hz {out:?}: {ok}");
            }
        }
    }

    #[test]
    fn stereo_resampler_reports_written_frames_once() {
        let mut rs = StreamResampler::new(44100, 48000, 2).unwrap();
        let ring = SharedRing::new(8192);
        let input = [0.25, -0.5].repeat(4096);
        ring.push_blocking(&input);
        let (mut scratch, mut out) = (Vec::new(), Vec::new());
        for _ in 0..5 {
            let got = pull_resampled(&mut rs, &ring, &mut scratch, &mut out, 480, 2);
            assert_eq!(got, 480);
            assert!((out[958] - 0.25).abs() < 0.001);
            assert!((out[959] + 0.50).abs() < 0.001);
        }
    }

    #[test]
    fn resampler_flushes_short_last_blocks_only_at_the_end_of_input() {
        for (src, dst) in [(44100, 48000), (48000, 44100), (192000, 44100), (48000, 96000)] {
            let mut rs = StreamResampler::new(src, dst, 2).unwrap();
            for frames in [1, 97, 255, 256, 257, 1103, 48_123] {
                let ring = SharedRing::new(2 * frames);
                let mut input = vec![0.; 2 * frames];
                if frames > 64 {
                    input[(frames - 17) * 2] = 0.75;
                }
                ring.push_blocking(&input);
                let (mut scratch, mut out) = (Vec::new(), Vec::new());
                let mut rendered = Vec::new();
                for _ in 0..1024 {
                    let got = pull_resampled(&mut rs, &ring, &mut scratch, &mut out, 233, 2);
                    rendered.extend_from_slice(&out[..got * 2]);
                    if got == 0 { break; }
                }
                assert_eq!(ring.len(), 0);
                let expected = (frames as f64 * dst as f64 / src as f64).round() as usize;
                assert!(rendered.len() / 2 < expected || expected == 0);
                ring.set_final_frame(Some(frames as u64));
                for _ in 0..8 {
                    let got = pull_resampled(&mut rs, &ring, &mut scratch, &mut out, 233, 2);
                    rendered.extend_from_slice(&out[..got * 2]);
                    if got == 0 { break; }
                }
                assert_eq!(rendered.len(), expected * 2, "{src} -> {dst}, n = {frames}");
                assert!(rs.drained());
                assert_eq!(pull_resampled(&mut rs, &ring, &mut scratch, &mut out, 233, 2), 0);
                assert!(rendered.iter().skip(1).step_by(2).all(|&v| v == 0.));
                if frames > 64 {
                    let peak = rendered.iter().step_by(2).enumerate()
                        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap();
                    let reference = (frames - 17) as f64 * dst as f64 / src as f64;
                    assert!(peak.1.abs() > 0.085 && (peak.0 as f64 - reference).abs() <= 2.,
                        "{src} -> {dst}, n = {frames}, peak = {peak:?}, reference = {reference}");
                }
                rs.reset();
            }
        }
    }

    #[test]
    fn discarding_resampler_history_after_a_seek_leaves_no_audio_from_the_old_position() {
        let mut rs = StreamResampler::new(44100, 48000, 1).unwrap();
        rs.push(&[1.; 737]);
        assert!(rs.output_frames() > 0);
        rs.reset();
        rs.push(&[0.; 441]);
        rs.finish();
        let mut out = [1.; 480];
        assert_eq!(rs.take_into(480, &mut out), 480);
        assert_eq!(out, [0.; 480]);
        assert!(rs.drained());
    }

    #[test]
    fn resampler_keeps_duration() {
        let mut rs = StreamResampler::new(44100, 48000, 2).unwrap();
        let frames = 44100;
        let mut input = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = (i as f32 * 0.01).sin() * 0.25;
            input.push(v);
            input.push(v);
        }
        rs.push(&input);
        let available = rs.output_frames();
        let mut out = vec![0.0f32; available * 2];
        let produced = rs.take_into(available, &mut out);
        assert!(produced > 46000 && produced < 49000, "produced {produced}");
    }
}

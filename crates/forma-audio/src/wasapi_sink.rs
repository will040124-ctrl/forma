//! WASAPI output. Default is the shared 48 kHz float path (the same shape as
//! Folia: source f32 + AUTOCONVERTPCM + PollingShared), which is the known-good
//! path for Realtek onboard audio. Exclusive mode is opt-in through
//! `FORMA_EXCLUSIVE=1` and negotiates 32f → 24-in-32 → packed 24 → 16-bit at
//! the source rate, following the documented buffer-alignment recovery for
//! event-driven streams.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Async, FixedAsync, Resampler, SincInterpolationParameters, WindowFunction};
use wasapi::{
    initialize_mta, AudioClient, AudioRenderClient, Device, DeviceEnumerator, Direction, Handle,
    SampleType, StreamMode, WaveFormat,
};

use crate::sink::{OutputInfo, OutputMode, Sink};
use crate::{AudioSpec, SharedRing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutFormat {
    F32,
    I24In32,
    I24,
    I16,
}

impl OutFormat {
    fn bits(self) -> u16 {
        match self {
            OutFormat::F32 => 32,
            OutFormat::I24In32 => 24,
            OutFormat::I24 => 24,
            OutFormat::I16 => 16,
        }
    }
}

pub struct WasapiSink {
    preferences: crate::OutputPreferences,
    route: crate::OutputRoute,
    com_initialized: bool,
    error: Option<String>,
    client: Option<AudioClient>,
    render: Option<AudioRenderClient>,
    event: Option<Handle>,
    mode: OutputMode,
    channels: usize,
    src_rate: u32,
    src_bits: u16,
    out_rate: u32,
    out_fmt: OutFormat,
    period_frames: usize,
    resampler: Option<StreamResampler>,
    resampled: bool,
    in_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    noise: u32,
}

impl WasapiSink {
    pub fn new() -> Self {
        let exclusive = std::env::var("FORMA_EXCLUSIVE")
            .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        Self {
            preferences: crate::OutputPreferences {
                device_id: None,
                mode: if exclusive { OutputMode::Exclusive } else { OutputMode::Shared },
            },
            route: crate::OutputRoute::default(),
            com_initialized: false,
            error: None,
            client: None,
            render: None,
            event: None,
            mode: OutputMode::Shared,
            channels: 2,
            src_rate: 44100,
            src_bits: 16,
            out_rate: 44100,
            out_fmt: OutFormat::F32,
            period_frames: 441,
            resampler: None,
            resampled: false,
            in_scratch: Vec::new(),
            out_scratch: Vec::new(),
            noise: 0x9E37_79B9,
        }
    }
}

fn exclusive_candidates(
    rate: usize,
    channels: usize,
    src_bits: u16,
) -> Vec<(WaveFormat, OutFormat)> {
    let mut formats = vec![
        (WaveFormat::new(32, 32, SampleType::Float, rate, channels, None), OutFormat::F32),
        (WaveFormat::new(32, 24, SampleType::Int, rate, channels, None), OutFormat::I24In32),
        (WaveFormat::new(24, 24, SampleType::Int, rate, channels, None), OutFormat::I24),
        (WaveFormat::new(16, 16, SampleType::Int, rate, channels, None), OutFormat::I16),
    ];
    // Prefer the narrowest exact container: never up-convert 16-bit PCM into
    // a 24-bit container (Realtek's 24-in-32 path is a known noise source),
    // and prefer packed 24 over 24-in-32 for 24-bit sources.
    formats.sort_by_key(|(_, fmt)| match fmt {
        OutFormat::I16 => {
            if src_bits <= 16 {
                0
            } else {
                3
            }
        }
        OutFormat::F32 => {
            if src_bits > 16 {
                0
            } else {
                1
            }
        }
        OutFormat::I24 => {
            if src_bits <= 24 {
                1
            } else {
                2
            }
        }
        OutFormat::I24In32 => {
            if src_bits <= 24 {
                2
            } else {
                1
            }
        }
    });
    if let Some(want) = requested_out_format() {
        formats.retain(|(_, format)| *format == want);
    }
    formats
}

/// Diagnostic override: FORMA_OUT_FORMAT=32f|24in32|24|16.
fn requested_out_format() -> Option<OutFormat> {
    let raw = std::env::var("FORMA_OUT_FORMAT").ok()?;
    match raw.to_ascii_lowercase().as_str() {
        "32f" | "f32" => Some(OutFormat::F32),
        "24in32" | "24-in-32" => Some(OutFormat::I24In32),
        "24" => Some(OutFormat::I24),
        "16" => Some(OutFormat::I16),
        _ => None,
    }
}

type ExclusiveOpen = (AudioClient, Option<Handle>, AudioRenderClient, i64);

/// Exclusive is tried event driven first, then polled. Some drivers reject
/// event-driven mode at rates that are not multiples of the device period
/// (e.g. 44.1 kHz against a 48 kHz engine) while polling still works; polling
/// keeps the stream bit-perfect and avoids the system mixer.
fn try_exclusive(device: &Device, fmt: &WaveFormat) -> Result<ExclusiveOpen, String> {
    try_exclusive_events(device, fmt).or_else(|_| try_exclusive_polling(device, fmt))
}

fn try_exclusive_events(device: &Device, fmt: &WaveFormat) -> Result<ExclusiveOpen, String> {
    let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    client
        .is_supported_exclusive_with_quirks(fmt)
        .map_err(|e| format!("{e:?}"))?;
    let period = client
        .calculate_aligned_period_near(100_000, None, fmt)
        .map_err(|e| format!("{e:?}"))?;
    let mut period = period;
    if client
        .initialize_client(
            fmt,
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
        let rate = fmt.get_samplespersec().max(1) as f64;
        let aligned = ((10_000_000.0 * frames as f64 / rate).round() as i64).max(1);
        drop(client);
        let mut retry = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
        retry
            .initialize_client(
                fmt,
                Direction::Render,
                StreamMode::EventsExclusive { period_hns: aligned },
                None,
            )
            .map_err(|e| format!("{e:?}"))?;
        client = retry;
        period = aligned;
    }
    let event = client.set_get_eventhandle().map_err(|e| format!("{e:?}"))?;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?;
    client.start_stream().map_err(|e| format!("{e:?}"))?;
    Ok((client, Some(event), render, period))
}

fn try_exclusive_polling(device: &Device, fmt: &WaveFormat) -> Result<ExclusiveOpen, String> {
    let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    client
        .is_supported_exclusive_with_quirks(fmt)
        .map_err(|e| format!("{e:?}"))?;
    let period = client
        .calculate_aligned_period_near(100_000, None, fmt)
        .map_err(|e| format!("{e:?}"))?;
    client
        .initialize_client(
            fmt,
            Direction::Render,
            StreamMode::PollingExclusive {
                period_hns: period,
                buffer_duration_hns: period * 4,
            },
            None,
        )
        .map_err(|e| format!("{e:?}"))?;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?;
    client.start_stream().map_err(|e| format!("{e:?}"))?;
    Ok((client, None, render, period))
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
) -> Result<(AudioClient, Option<Handle>, AudioRenderClient), String> {
    let mut client = device.get_iaudioclient().map_err(|e| format!("{e:?}"))?;
    let event = init_shared(&mut client, fmt, events, autoconvert, buffer_hns)?;
    let render = client.get_audiorenderclient().map_err(|e| format!("{e:?}"))?;
    client.start_stream().map_err(|e| format!("{e:?}"))?;
    Ok((client, event, render))
}

impl Drop for WasapiSink {
    fn drop(&mut self) {
        self.close();
        if self.com_initialized {
            // The sink is constructed and dropped on the same output thread.
            unsafe { wasapi::deinitialize() };
        }
    }
}

pub(crate) fn output_devices() -> Result<Vec<crate::OutputDevice>, String> {
    initialize_mta().ok().map_err(|err| err.to_string())?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { wasapi::deinitialize() }; }
    }
    let _apartment = Apartment;
    let enumerator = DeviceEnumerator::new().map_err(|err| err.to_string())?;
    let devices = enumerator.get_device_collection(Direction::Render).map_err(|err| err.to_string())?;
    Ok(devices.into_iter().filter_map(|device| {
        let device = device.ok()?;
        Some(crate::OutputDevice { id: device.get_id().ok()?, name: device.get_friendlyname().ok()? })
    }).collect())
}

impl Sink for WasapiSink {
    fn configure(&mut self, preferences: &crate::OutputPreferences) {
        self.preferences = preferences.clone();
    }

    fn route(&self) -> crate::OutputRoute {
        self.route.clone()
    }

    fn take_error(&mut self) -> Option<String> { self.error.take() }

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
            enumerator.get_default_device(Direction::Render).map_err(|err| err.to_string())?
        };
        self.route.endpoint = device.get_friendlyname().ok().map(Into::into);
        self.channels = spec.channels.max(1) as usize;
        self.src_rate = spec.sample_rate.max(8000);
        self.src_bits = spec.bit_depth.max(8);

        if self.preferences.mode == OutputMode::Exclusive {
            let mut last_error = None;
            for (fmt, out_fmt) in
                exclusive_candidates(self.src_rate as usize, self.channels, self.src_bits)
            {
                let (client, event, render, period) = match try_exclusive(&device, &fmt) {
                    Ok(stream) => stream,
                    Err(error) => {
                        last_error = Some(error);
                        continue;
                    }
                };
                self.client = Some(client);
                self.event = event;
                self.render = Some(render);
                self.mode = OutputMode::Exclusive;
                self.out_fmt = out_fmt;
                self.out_rate = self.src_rate;
                self.resampled = false;
                self.resampler = None;
                self.period_frames = ((period as f64 * self.src_rate as f64) / 10_000_000.0)
                    .round()
                    .max(1.0) as usize;
                eprintln!(
                    "[forma-audio] exclusive fmt={out_fmt:?} bits={} rate={} timing={}",
                    out_fmt.bits(),
                    self.src_rate,
                    if self.event.is_some() { "event" } else { "polling" }
                );
                return Ok(());
            }
            self.route.exclusive_error = Some(last_error.unwrap_or_else(|| "No compatible PCM format".into()).into());
        }

        self.open_shared(&device)
    }

    fn pump(&mut self, ring: &SharedRing, frames: usize, gain: f32) -> usize {
        if self.client.is_none() || self.render.is_none() {
            return 0;
        }
        if let Some(event) = &self.event {
            if let Err(error) = event.wait_for_event(100) {
                if !matches!(error, wasapi::WasapiError::EventTimeout) {
                    self.error = Some(error.to_string());
                }
                return 0;
            }
        }
        // In exclusive event mode the buffer is one period and the padding query is
// unavailable, so a full period is the correct write size. Polling mode may
// briefly see no space; wait instead of spinning the engine's underrun path.
        let want = if self.mode == OutputMode::Exclusive && self.event.is_some() {
            self.period_frames
        } else {
            let deadline = Instant::now() + Duration::from_millis(5);
            let mut avail = self.available_space();
            while avail == 0 && self.error.is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
                avail = self.available_space();
            }
            avail.min(frames.max(64))
        };
        if want == 0 {
            return 0;
        }

        let ch = self.channels;
        let got = if let Some(rs) = self.resampler.as_mut() {
            pull_resampled(rs, ring, &mut self.in_scratch, &mut self.out_scratch, want, ch)
        } else {
            pull_direct(ring, &mut self.out_scratch, want, ch)
        };
        if got == 0 {
            return 0;
        }

        let samples = &mut self.out_scratch[..got * ch];
        if (gain - 1.0).abs() > 1e-6 {
            let gain = gain.clamp(0.0, 1.0);
            for sample in samples.iter_mut() {
                *sample *= gain;
            }
        }
        let bytes = encode(self.out_fmt, self.src_bits, &mut self.noise, samples);
        if let Some(render) = self.render.as_ref()
            && let Err(error) = render.write_to_device(&bytes, None)
        {
            self.error = Some(error.to_string());
            return 0;
        }
        if self.event.is_none() {
            std::thread::sleep(Duration::from_secs_f64(
                got as f64 / self.out_rate.max(8000) as f64,
            ));
        }
        got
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
        let app_resample = std::env::var("FORMA_APP_RESAMPLE")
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
            try_shared_stream(device, &fmt, true, autoconvert, buffer_hns).ok()
        } else {
            None
        };
        let (client, event, render) = match opened {
            Some(open) => open,
            None => try_shared_stream(device, &fmt, false, autoconvert, buffer_hns)?,
        };
        self.client = Some(client);
        self.render = Some(render);
        self.event = event;
        self.mode = OutputMode::Shared;
        self.out_fmt = OutFormat::F32;
        self.out_rate = out_rate;
        self.resampled = resample;
        self.resampler = resampler;
        self.period_frames = (self.src_rate as usize / 100).max(64);
        eprintln!(
            "[forma-audio] shared out_rate={out_rate} src_rate={} resampled={resample} autoconvert={autoconvert} timing={} buffer_ms={buffer_ms}",
            self.src_rate,
            if self.event.is_some() { "event" } else { "polling" }
        );
        Ok(())
    }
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
    let deadline = Instant::now() + Duration::from_millis(30);
    while resampler.output_frames() < frames {
        let want_in = resampler.input_chunk() * channels;
        if in_scratch.len() < want_in {
            in_scratch.resize(want_in, 0.0);
        }
        let n = ring.pop_try(&mut in_scratch[..want_in]);
        if n >= channels {
            let usable = n - n % channels;
            resampler.push(&in_scratch[..usable]);
        } else if Instant::now() >= deadline {
            break;
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    resampler.take_into(frames, out_scratch) / channels
}

struct StreamResampler {
    inner: Async<f32>,
    channels: usize,
    chunk: usize,
    pending: Vec<f32>,
    out_fifo: VecDeque<f32>,
    out_buf: Vec<f32>,
    out_max: usize,
}

impl StreamResampler {
    fn new(src_rate: u32, dst_rate: u32, channels: usize) -> Result<Self, String> {
        let ratio = dst_rate as f64 / src_rate as f64;
        let chunk = 256usize;
        let params = SincInterpolationParameters::new(128, WindowFunction::BlackmanHarris2);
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
        Ok(Self {
            inner,
            channels,
            chunk,
            pending: Vec::with_capacity(chunk * channels),
            out_fifo: VecDeque::with_capacity(out_max * channels * 2),
            out_buf: vec![0.0; out_max * channels],
            out_max,
        })
    }

    fn input_chunk(&self) -> usize {
        self.chunk
    }

    fn output_frames(&self) -> usize {
        self.out_fifo.len() / self.channels
    }

    fn push(&mut self, frames: &[f32]) {
        self.pending.extend_from_slice(frames);
        let chunk_samples = self.chunk * self.channels;
        while self.pending.len() >= chunk_samples {
            let written = {
                let input = &self.pending[..chunk_samples];
                let Ok(input) = InterleavedSlice::new(input, self.channels, self.chunk) else {
                    self.pending.drain(..chunk_samples);
                    continue;
                };
                self.out_buf.fill(0.0);
                let Ok(mut output) =
                    InterleavedSlice::new_mut(&mut self.out_buf, self.channels, self.out_max)
                else {
                    self.pending.drain(..chunk_samples);
                    continue;
                };
                self.inner
                    .process_into_buffer(&input, &mut output, None)
                    .map(|(_, written)| written)
                    .unwrap_or(0)
            };
            self.out_fifo
                .extend(self.out_buf[..written * self.channels].iter().copied());
            self.pending.drain(..chunk_samples);
        }
    }

    fn take_into(&mut self, frames: usize, out: &mut [f32]) -> usize {
        let n = frames.min(self.output_frames());
        let samples = n * self.channels;
        for (dst, src) in out[..samples].iter_mut().zip(self.out_fifo.drain(..samples)) {
            *dst = src;
        }
        n
    }
}

fn encode(fmt: OutFormat, src_bits: u16, noise: &mut u32, samples: &[f32]) -> Vec<u8> {
    match fmt {
        OutFormat::F32 => {
            let mut out = Vec::with_capacity(samples.len() * 4);
            for sample in samples {
                out.extend_from_slice(&sample.to_le_bytes());
            }
            out
        }
        OutFormat::I16 => {
            let mut out = Vec::with_capacity(samples.len() * 2);
            for &sample in samples {
                let q = quantize(sample, 32768.0, 32767, 16, src_bits, noise);
                out.extend_from_slice(&(q as i16).to_le_bytes());
            }
            out
        }
        OutFormat::I24In32 => {
            // WAVEFORMATEXTENSIBLE puts the 24 valid bits in the high bits.
            let mut out = Vec::with_capacity(samples.len() * 4);
            for &sample in samples {
                let q = quantize(sample, 8388608.0, 8388607, 24, src_bits, noise);
                out.extend_from_slice(&(q << 8).to_le_bytes());
            }
            out
        }
        OutFormat::I24 => {
            let mut out = Vec::with_capacity(samples.len() * 3);
            for &sample in samples {
                let q = quantize(sample, 8388608.0, 8388607, 24, src_bits, noise);
                out.extend_from_slice(&q.to_le_bytes()[..3]);
            }
            out
        }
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
    let mut x = sample.clamp(-1.0, 1.0) * scale;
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